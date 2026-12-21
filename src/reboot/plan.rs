use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub days: Vec<u8>,
    pub time: String,
    pub enabled: bool,
}

const WEEK: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Accept only explicit local hours and minutes. No user-supplied calendar expressions
/// or systemd directives are passed through to the unit.
fn clock(value: &str) -> bool {
    let [h1, h2, b':', m1, m2] = *value.as_bytes() else {
        return false;
    };
    [h1, h2, m1, m2].iter().all(u8::is_ascii_digit)
        && (h1 < b'2' || h1 == b'2' && h2 <= b'3')
        && m1 <= b'5'
}

pub fn validate(plans: &[Plan]) -> Result<()> {
    ensure!(plans.len() <= 32, "Too many schedules");
    let mut occupied = HashSet::new();
    for plan in plans {
        ensure!(clock(&plan.time), "Expected a 24-hour HH:mm time");
        ensure!(
            (1..=7).contains(&plan.days.len()),
            "Select at least one weekday"
        );
        let mut days = HashSet::new();
        for day in &plan.days {
            ensure!(
                (1..=7).contains(day) && days.insert(*day),
                "Invalid weekday"
            );
            if plan.enabled {
                ensure!(occupied.insert((*day, &plan.time)), "Duplicate reboot time");
            }
        }
    }
    Ok(())
}

pub fn calendar(plans: &[Plan]) -> Result<Vec<String>> {
    validate(plans)?;
    Ok(plans
        .iter()
        .filter(|p| p.enabled)
        .map(|plan| {
            let days = plan
                .days
                .iter()
                .map(|n| WEEK[usize::from(*n - 1)])
                .collect::<Vec<_>>()
                .join(",");
            format!("OnCalendar={days} *-*-* {}:00", plan.time)
        })
        .collect())
}

pub fn due(plans: &[Plan], day: u8, clock: &str) -> bool {
    plans
        .iter()
        .any(|p| p.enabled && p.days.contains(&day) && p.time == clock)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample() -> Plan {
        Plan {
            days: vec![1, 3, 7],
            time: "04:15".into(),
            enabled: true,
        }
    }

    #[test]
    fn schedule_only_matches_selected_minutes() {
        let mut item = sample();
        assert_eq!(
            calendar(&[item.clone()]).unwrap(),
            ["OnCalendar=Mon,Wed,Sun *-*-* 04:15:00"]
        );
        assert!(due(&[item.clone()], 7, "04:15"));
        assert!(!due(&[item.clone()], 2, "04:15"));
        assert!(!due(&[item.clone()], 3, "04:16"));
        item.enabled = false;
        assert!(!due(&[item.clone()], 3, "04:15"));
        assert!(calendar(&[item]).unwrap().is_empty());
    }

    #[test]
    fn validate_all_user_fields_and_overlaps() {
        for value in ["24:00", "2:30", "00:60", "00:00\nX", "aa:bb", "00100"] {
            assert!(
                validate(&[Plan {
                    time: value.into(),
                    ..sample()
                }])
                .is_err()
            );
        }
        for days in [vec![], vec![0], vec![1, 1], vec![8]] {
            assert!(calendar(&[Plan { days, ..sample() }]).is_err());
        }
        let second = Plan {
            days: vec![2, 7],
            ..sample()
        };
        assert!(validate(&[sample(), second]).is_err());
        assert!(
            validate(&[
                sample(),
                Plan {
                    enabled: false,
                    ..sample()
                }
            ])
            .is_ok()
        );
        assert!(
            validate(&vec![
                Plan {
                    enabled: false,
                    ..sample()
                };
                33
            ])
            .is_err()
        );
    }
}
