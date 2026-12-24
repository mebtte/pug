use super::*;
use crate::auth::Accounts;
use jiff::Timestamp;
use serde_json::{json, to_value};

fn unix(iso: &str) -> i64 {
    iso.parse::<Timestamp>().unwrap().as_second()
}

fn counters(n: u64) -> Counters {
    Counters {
        boot: "boot-a".into(),
        cards: BTreeMap::from([(5, Bytes { rx: n * 2, tx: n })]),
    }
}

fn sample(at: i64, n: u64) -> Observation {
    Observation::new(at, "UTC", counters(n)).unwrap()
}

#[test]
fn restore_live_rates_and_read_only_totals_share_physical_counters() {
    let time = unix("2026-01-01T12:00:00Z");
    let mut initial = sample(time, 1000);
    initial.counters.cards.insert(7, Bytes { rx: 30, tx: 20 });
    let origin = Instant::now();
    let (_, rx) = watch::channel(Some(History::start(initial.clone())));
    let mut sampler = Sampler {
        recorder: Recorder(rx),
        last: Some((origin, initial.counters)),
    };
    for seconds in [2, 4] {
        let mut live = counters(1000 + 10 * seconds);
        live.cards.insert(
            7,
            Bytes {
                rx: 30 + seconds,
                tx: 20 + 2 * seconds,
            },
        );
        let data = sampler.update(
            time + seconds as i64,
            "UTC",
            Some(live),
            origin + Duration::from_secs(seconds),
        );
        assert_eq!((data.rx_rate, data.tx_rate), (21, 12));
        assert_eq!((data.rx, data.tx), (Some(21 * seconds), Some(12 * seconds)));
        assert_eq!(data.since, Some(time));
        assert!(data.periods.iter().all(|p| !p.incomplete));
    }
    assert_eq!(sampler.recorder.0.borrow().as_ref().unwrap().last.at, time);
}

#[test]
fn restore_card_changes_and_reboots_keep_confirmed_bytes() -> Result<()> {
    let at = unix("2026-12-31T18:00:00Z");
    let mut history = History::start(sample(at, 500));
    history.advance(sample(at + 60, 510));
    let mut reset = sample(at + 120, 511);
    reset.counters.cards.get_mut(&5).unwrap().rx = 7;
    history.advance(reset);
    let mut changed = sample(at + 180, 20_000);
    changed.counters.cards = BTreeMap::from([(
        6,
        Bytes {
            rx: 9_000,
            tx: 8_000,
        },
    )]);
    history.advance(changed);
    let mut reboot = sample(at + 240, 3);
    reboot.counters.boot = "boot-b".into();
    history.advance(reboot);
    let (_, totals) = history.preview(at + 300, "UTC", None)?;
    assert!(
        totals
            .iter()
            .all(|p| (p.rx, p.tx, p.incomplete) == (33, 14, true))
    );
    Ok(())
}

#[test]
fn restore_local_midnight_dst_clock_rollback_and_missing_boundaries() -> Result<()> {
    let zone = "America/New_York";
    let observe = |iso: &str, n| Observation::new(unix(iso), zone, counters(n)).unwrap();
    let mut history = History::start(observe("2026-03-08T04:59:00Z", 10));
    history.advance(observe("2026-03-08T05:00:01Z", 12));
    history.advance(observe("2026-03-09T04:00:00Z", 19));
    let now = unix("2026-03-09T04:01:00Z");
    let (_, periods) = history.clone().preview(now, zone, Some(counters(20)))?;
    assert_eq!((periods[0].tx, periods[1].tx), (1, 10));
    assert!(periods.iter().all(|p| !p.incomplete));
    assert!(!history.advance(observe("2026-03-07T02:00:00Z", 0)));
    history.advance(observe("2026-03-11T06:00:00Z", 80));
    let (_, periods) = history.preview(unix("2026-03-11T07:00:00Z"), zone, Some(counters(81)))?;
    assert_eq!((periods[0].tx, periods[2].tx), (1, 10));
    assert!(periods.iter().all(|p| p.incomplete));
    Ok(())
}

#[tokio::test]
async fn restore_traffic_retains_exactly_ninety_calendar_days() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let start = unix("2026-12-01T00:00:00Z");
    for i in 0..=95 {
        storage::capture(db.pool(), sample(start + i * 86_400, 1000 + i as u64)).await?;
    }
    let at = start + 95 * 86_400 + 60;
    let history = storage::capture(db.pool(), sample(at, 1096)).await?;
    let chart = to_value(DailyTraffic::at(
        Some(history.clone()),
        at,
        "UTC",
        Some(counters(1096)),
    )?)?;
    assert_eq!(chart["today"], "2027-03-06");
    let days = chart["daily"].as_array().unwrap();
    assert_eq!(days.len(), 90);
    assert_eq!(days[0]["date"], "2026-12-07");
    assert_eq!(days[89]["date"], chart["today"]);
    let (since, periods) = history.preview(at, "UTC", Some(counters(1096)))?;
    assert!(since.is_none());
    assert_eq!(periods.len(), 5);
    for (period, days) in periods.iter().zip([1, 3, 7, 30, 90]) {
        assert_eq!(period.days, days);
        assert_eq!(
            (period.rx, period.tx, period.incomplete),
            (2 * days as u64, days as u64, false)
        );
    }
    let rows: (i64, i64) = sqlx::query_as("SELECT COUNT(*), SUM(tx) FROM history.traffic_daily")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(rows, (90, 90));
    Ok(())
}

#[tokio::test]
async fn restore_daily_traffic_projects_local_midnight_and_preserves_gaps() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let zone = "Asia/Shanghai";
    let prior = unix("2026-12-01T15:59:00Z");
    let midnight = prior + 60;
    storage::capture(db.pool(), Observation::new(prior, zone, counters(40))?).await?;
    let saved = storage::latest(db.pool()).await?.unwrap();
    let (_, stream) = saved.clone().preview(midnight, zone, Some(counters(45)))?;
    let chart = to_value(DailyTraffic::at(
        Some(saved),
        midnight,
        zone,
        Some(counters(45)),
    )?)?;
    assert_eq!(
        chart,
        json!({"today": "2026-12-02", "daily": [
            {"date": "2026-12-01", "rx": 10, "tx": 5, "incomplete": false},
            {"date": "2026-12-02", "rx": 0, "tx": 0, "incomplete": false}
        ]})
    );
    assert_eq!(chart["daily"][0]["rx"], stream[1].rx - stream[0].rx);
    let saved = storage::latest(db.pool()).await?.unwrap();
    assert_eq!(saved.last.at, prior);
    let chart = to_value(DailyTraffic::at(
        Some(saved),
        midnight + 86_400,
        zone,
        Some(counters(50)),
    )?)?;
    assert_eq!(
        chart["daily"],
        json!([
            {"date": "2026-12-01", "rx": 0, "tx": 0, "incomplete": true},
            {"date": "2026-12-03", "rx": 0, "tx": 0, "incomplete": true}
        ])
    );
    Ok(())
}

#[tokio::test]
async fn restore_traffic_checkpoint_is_atomic_and_local_to_the_host() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let backup = dir.path().join("backup.db");
    let at = unix("2026-12-01T03:00:00Z");
    let db = Accounts::open(&path, true).await?;
    db.initialize().await?;
    storage::capture(db.pool(), sample(at, 100)).await?;
    sqlx::query(
        "CREATE TRIGGER history.fail_day BEFORE INSERT ON traffic_daily
                 BEGIN SELECT RAISE(ABORT, 'full'); END",
    )
    .execute(db.pool())
    .await?;
    assert!(
        storage::capture(db.pool(), sample(at + 60, 110))
            .await
            .is_err()
    );
    let saved = storage::latest(db.pool()).await?.unwrap();
    assert_eq!(saved.last.at, at);
    let (_, partial) = saved.preview(at + 61, "UTC", None)?;
    assert!(
        partial
            .iter()
            .all(|p| p.incomplete && p.rx == 0 && p.tx == 0)
    );
    sqlx::query("DROP TRIGGER history.fail_day")
        .execute(db.pool())
        .await?;
    storage::capture(db.pool(), sample(at + 120, 115)).await?;
    db.close().await;
    Accounts::prepare_backup(&path).await?;
    std::fs::copy(&path, &backup)?;
    for _ in 0..2 {
        Accounts::restore(&path).await?;
        let local = Accounts::open(&path, true).await?;
        let same = storage::capture(local.pool(), sample(at + 180, 121)).await?;
        assert_eq!(same.since, at);
        assert_eq!(same.daily[&same.last.date].bytes, Bytes { rx: 42, tx: 21 });
        let chart = DailyTraffic::at(storage::latest(local.pool()).await?, at + 180, "UTC", None)?;
        assert_eq!(to_value(chart)?["daily"][0]["rx"], 42);
        local.close().await;
    }
    Accounts::restore(&backup).await?;
    let target = Accounts::open(&backup, true).await?;
    let empty = DailyTraffic::at(storage::latest(target.pool()).await?, at + 200, "UTC", None)?;
    assert_eq!(to_value(empty)?, json!({"today":"2026-12-01","daily":[]}));
    let fresh = storage::capture(target.pool(), sample(at + 200, 4000)).await?;
    assert_eq!(fresh.since, at + 200);
    assert_eq!(fresh.daily[&fresh.last.date].bytes, Bytes::default());
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM main.sqlite_master WHERE name LIKE 'traffic_%'")
            .fetch_one(target.pool())
            .await?;
    assert_eq!(count, 0);
    Ok(())
}
