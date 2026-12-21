use std::{cmp::Reverse, collections::HashSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::Record;

pub(super) const LIMIT: usize = 30;
// systemd SD_MESSAGE_STARTUP_FINISHED and SD_MESSAGE_UNIT_STARTED.
pub(super) const STARTUP: &str = "b07a249cd024414a82dd00cd181378ff";
pub(super) const UNIT_STARTED: &str = "39f53479d3a045ac8e11786248231fbf";

pub(super) fn latest(mut events: Vec<Record>) -> Vec<Record> {
    events.sort_unstable_by_key(|event| (Reverse(event.time), event.kind));
    events.dedup();
    events.truncate(LIMIT);
    events
}

pub(super) fn last(text: &str) -> Vec<Record> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let kind = match (fields.next()?, fields.next()?, fields.next()?) {
                ("reboot", "system", "boot") => "boot",
                ("shutdown", "system", "down") => "shutdown",
                _ => return None,
            };
            // Only the start of an explicit event is evidence. The second timestamp
            // may represent the next boot or a process still running.
            let mut stamp = fields.next()?.to_owned();
            if stamp.len() == 24 && stamp.is_ascii() && matches!(stamp.as_bytes()[19], b'+' | b'-')
            {
                // wtmpdb uses +0000 while util-linux uses +00:00.
                stamp.insert(22, ':');
            }
            let date = OffsetDateTime::parse(&stamp, &Rfc3339).ok()?;
            Some(Record {
                kind,
                time: date.unix_timestamp().try_into().ok()?,
            })
        })
        .collect()
}

pub(super) fn journal(text: &str) -> Vec<Record> {
    let mut seen = HashSet::new();
    text.lines()
        .filter_map(|line| {
            let event: serde_json::Value = serde_json::from_str(line).ok()?;
            let id = event["_BOOT_ID"].as_str()?;
            let realtime: u64 = event["__REALTIME_TIMESTAMP"].as_str()?.parse().ok()?;
            let (kind, micros) = match event["MESSAGE_ID"].as_str()? {
                STARTUP => {
                    // The journal stamps completion. Subtract elapsed boot time in microseconds.
                    let elapsed = event["__MONOTONIC_TIMESTAMP"].as_str()?.parse().ok()?;
                    ("boot", realtime.checked_sub(elapsed)?)
                }
                UNIT_STARTED if event["UNIT"] == "shutdown.target" => ("shutdown", realtime),
                _ => return None,
            };
            seen.insert((id.to_owned(), kind)).then_some(Record {
                kind,
                time: micros / 1_000_000,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_uses_explicit_events_only_and_respects_iso_offsets() {
        let records = last(
            "reboot  system boot  2024-01-01T08:00:00+0800  still running\n\
             shutdown system down 2023-12-31T23:59:59+00:00 - 2024-01-01T00:00:00+00:00\n\
             reboot system boot 2023-12-31T20:00:00+00:00 - crash\n\
             reboot pts/1 2023-12-31T20:00:00Z\n\
             shutdown system down bad-time - 2024-01-01T00:00:00Z\n\
             wtmp begins Mon Jan 1 00:00:00 2024",
        );
        assert_eq!(records.len(), 3);
        assert_eq!(
            records[0],
            Record {
                kind: "boot",
                time: 1704067200
            }
        );
        assert_eq!(
            records[1],
            Record {
                kind: "shutdown",
                time: 1704067199
            }
        );
        assert_eq!(records[2].kind, "boot");
    }

    #[test]
    fn journal_preserves_each_boot_once_and_requires_explicit_shutdown() {
        let line = |message, unit| {
            serde_json::json!({
                "_BOOT_ID": "a", "MESSAGE_ID": message, "UNIT": unit,
                "__REALTIME_TIMESTAMP": "1704067200999999", "__MONOTONIC_TIMESTAMP": "1250000"
            })
            .to_string()
        };
        let events = journal(
            &[
                line(STARTUP, ""),
                line(STARTUP, ""),
                line(UNIT_STARTED, "network.target"),
                line(UNIT_STARTED, "shutdown.target"),
                line("unrelated", "shutdown.target"),
            ]
            .join("\n"),
        );
        assert_eq!(
            events,
            [
                Record {
                    kind: "boot",
                    time: 1704067199
                },
                Record {
                    kind: "shutdown",
                    time: 1704067200
                },
            ]
        );
    }

    #[test]
    fn latest_deduplicates_rotated_logs_and_limits_history() {
        let inputs = (1..=40)
            .cycle()
            .take(80)
            .map(|time| Record { kind: "boot", time });
        let records = latest(inputs.collect());
        assert_eq!(records.len(), 30);
        assert_eq!(records[0].time, 40);
        assert_eq!(records[29].time, 11);
    }
}
