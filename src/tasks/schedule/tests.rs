use super::*;

fn plan(cron: &str) -> Plan {
    Plan {
        enabled: true,
        kind: "cron".into(),
        cron: cron.into(),
    }
}

fn unix(iso: &str) -> i64 {
    iso.parse::<Timestamp>().unwrap().as_second()
}

#[test]
fn manual_and_paused_plans() -> Result<()> {
    let start = unix("2026-01-01T00:00:00Z");
    let paused = Plan {
        enabled: false,
        ..plan("* * * * *")
    };
    for plans in [vec![], vec![paused.clone(); 32]] {
        assert!(validate(&plans).is_ok());
        assert!(!due(&plans, "UTC", start)?);
        assert!(next(&plans, "UTC", start)?.is_empty());
    }
    assert!(validate(&vec![paused.clone(); 33]).is_err());
    assert!(
        validate(&[Plan {
            cron: String::new(),
            ..paused
        }])
        .is_err()
    );
    Ok(())
}

#[test]
fn typed_plans_match_their_editor() {
    for (kind, cron) in [
        ("daily", "0 12 * * *"),
        ("week", "0 4 * * 6,0"),
        ("month", "15 7 31 * *"),
        ("hour", "30 * * * *"),
        ("step", "*/5 * * * *"),
    ] {
        assert!(
            validate(&[Plan {
                kind: kind.into(),
                ..plan(cron)
            }])
            .is_ok()
        );
        assert!(
            validate(&[Plan {
                kind: kind.into(),
                ..plan("0 1 2 3 4")
            }])
            .is_err()
        );
    }
    assert!(
        validate(&[Plan {
            kind: "other".into(),
            ..plan("* * * * *")
        }])
        .is_err()
    );
    assert!(
        validate(&[Plan {
            kind: "week".into(),
            ..plan("0 2 * * 1,1")
        }])
        .is_err()
    );
}

#[test]
fn reject_malformed_or_impossible_cron() {
    for cron in [
        "* * * *",
        "* * * * * *",
        "60 * * * *",
        "0 24 * * *",
        "0 0 0 * *",
        "0 0 32 * *",
        "0 0 31 4,6 *",
        "0 0 30 2 *",
        "0 0 1 0 *",
        "0 0 1 13 *",
        "0 0 1 * 8",
        "*/0 * * * *",
        "1/2 * * * *",
        "5-4 * * * *",
        "1, * * * *",
        "1,,2 * * * *",
        "6-8/2/2 * * * *",
        "-1 * * * *",
        "+2 * * * *",
        "* * * * MON",
        "* * * * *\n",
        "1\n2 3 4 5",
    ] {
        assert!(validate(&[plan(cron)]).is_err(), "{cron}");
    }
    assert!(validate(&[plan(&format!("{} * * * *", "3".repeat(249)))]).is_err());
}

#[test]
fn preview_merges_overlaps_and_matches_dispatch_in_host_zone() -> Result<()> {
    let plans = [plan("0,10-40/10 8 * * 1-5"), plan("*/15 8 * * 1-5")];
    let start = unix("2026-12-21T00:00:00Z");
    let zone = "Asia/Shanghai";
    for when in [start, start + 59] {
        assert!(due(&plans, zone, when)?);
        assert!(!due(&plans, "UTC", when)?);
        let times = next(&plans, zone, when)?;
        assert_eq!(times, [start + 600, start + 900, start + 1200]);
        for ts in times {
            assert!(due(&plans, zone, ts + 59)?);
            assert!(!due(&plans, zone, ts - 1)?);
        }
    }
    assert_eq!(next(&plans, zone, start - 1)?[0], start);
    assert!(next(&plans, "Invalid/Zone", start).is_err());
    Ok(())
}

#[test]
fn sunday_alias_and_day_union() -> Result<()> {
    let start = unix("2026-02-01T00:00:00Z");
    for sunday in [0, 7] {
        let plans = [plan(&format!("0 0 2 2 {sunday}"))];
        assert!(due(&plans, "UTC", start)?);
        assert!(due(&plans, "UTC", start + 86400)?);
        assert!(!due(&plans, "UTC", start + 172800)?);
    }
    assert!(due(&[plan("0 0 31 2 0")], "UTC", start)?);
    assert!(!due(&[plan("0 0 */2 * 1")], "UTC", start)?);
    Ok(())
}

#[test]
fn leap_days_through_a_non_leap_century() -> Result<()> {
    let times = next(&[plan("59 23 29 2 *")], "UTC", unix("2095-01-01T00:00:00Z"))?;
    assert_eq!(
        times,
        [
            unix("2096-02-29T23:59:00Z"),
            unix("2104-02-29T23:59:00Z"),
            unix("2108-02-29T23:59:00Z"),
        ]
    );
    Ok(())
}

#[test]
fn daylight_saving_gaps_and_folds() -> Result<()> {
    let zone = "America/New_York";
    let spring = [plan("30 2 * * *")];
    assert_eq!(
        next(&spring, zone, unix("2026-03-08T06:30:00Z"))?[0],
        unix("2026-03-09T06:30:00Z")
    );
    let autumn = [plan("0,30 1 * * *")];
    let repeated = unix("2026-11-01T06:00:00Z");
    let times = next(&autumn, zone, repeated - 3600)?;
    assert_eq!(times, [repeated - 1800, repeated, repeated + 1800]);
    for ts in times {
        assert!(due(&autumn, zone, ts)?);
    }
    Ok(())
}

#[test]
fn a_permanent_dst_gap_gives_an_empty_preview() -> Result<()> {
    let start = unix("2026-01-01T00:00:00Z");
    // October 1, only if it is a Sunday, at the first skipped minute.
    let rules = [plan("0 2 */31 10 0")];
    assert!(next(&rules, "Australia/Sydney", start)?.is_empty());
    assert_eq!(next(&rules, "UTC", start)?.len(), 3);
    Ok(())
}
