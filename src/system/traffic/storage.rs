use super::{
    Bytes, Counters,
    history::{Day, History, Observation, oldest},
};
use anyhow::Result;
use sqlx::{SqliteConnection, SqlitePool, types::Json};
use std::collections::BTreeMap;

pub(crate) async fn initialize(pool: &SqlitePool) -> Result<()> {
    // Both tables belong to the host, alongside the Wi-Fi connection history.
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS history.traffic_baseline (
            id INTEGER PRIMARY KEY CHECK(id=1), since INTEGER NOT NULL,
            at INTEGER NOT NULL, day TEXT NOT NULL, counters TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS history.traffic_daily (
            day TEXT PRIMARY KEY, rx INTEGER NOT NULL, tx INTEGER NOT NULL, incomplete INTEGER NOT NULL
        );",
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn latest(pool: &SqlitePool) -> Result<Option<History>> {
    let mut tx = pool.begin().await?;
    let history = load(&mut tx).await?;
    tx.commit().await?;
    Ok(history)
}

async fn load(db: &mut SqliteConnection) -> Result<Option<History>> {
    let Some((since, at, day, Json(counters))) =
        sqlx::query_as::<_, (i64, i64, String, Json<Counters>)>(
            "SELECT since,at,day,counters FROM history.traffic_baseline WHERE id=1",
        )
        .fetch_optional(&mut *db)
        .await?
    else {
        return Ok(None);
    };
    let mut daily = BTreeMap::new();
    for (date, rx, tx, incomplete) in sqlx::query_as::<_, (String, u64, u64, bool)>(
        "SELECT day,rx,tx,incomplete FROM history.traffic_daily",
    )
    .fetch_all(db)
    .await?
    {
        daily.insert(
            date.parse()?,
            Day {
                bytes: Bytes { rx, tx },
                incomplete,
            },
        );
    }
    Ok(Some(History {
        since,
        last: Observation {
            at,
            date: day.parse()?,
            midnight: false,
            counters,
        },
        daily,
    }))
}

pub(super) async fn capture(pool: &SqlitePool, now: Observation) -> Result<History> {
    // Commit the daily increments and checkpoint together. A retry after a
    // failed write recomputes from the last fully committed counters.
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    let today = now.date;
    let (history, previous) = match load(&mut tx).await? {
        Some(mut history) => {
            let previous = history.last.date;
            if !history.advance(now) {
                tx.rollback().await?;
                return Ok(history);
            }
            (history, previous)
        }
        None => (History::start(now), today),
    };
    sqlx::query(
        "INSERT OR REPLACE INTO history.traffic_baseline(id,since,at,day,counters) VALUES(1,?,?,?,?)",
    )
    .bind(history.since)
    .bind(history.last.at)
    .bind(today.to_string())
    .bind(Json(&history.last.counters))
    .execute(&mut *tx)
    .await?;
    for (date, day) in history.daily.range(previous..=today) {
        sqlx::query(
            "INSERT OR REPLACE INTO history.traffic_daily(day,rx,tx,incomplete) VALUES(?,?,?,?)",
        )
        .bind(date.to_string())
        .bind(i64::try_from(day.bytes.rx)?)
        .bind(i64::try_from(day.bytes.tx)?)
        .bind(day.incomplete)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("DELETE FROM history.traffic_daily WHERE day < ?")
        .bind(oldest(today).to_string())
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(history)
}
