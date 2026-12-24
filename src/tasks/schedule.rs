mod cron;
#[cfg(test)]
mod tests;

use anyhow::Result;
use cron::Rule;
use jiff::{Timestamp, ToSpan, civil::DateTime, tz::TimeZone};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Plan {
    pub enabled: bool,
    pub cron: String,
    pub kind: String,
}

fn compile(plans: &[Plan]) -> Result<Vec<Rule>, &'static str> {
    if plans.len() > 32 {
        return Err("每个任务最多添加 32 条运行计划");
    }
    let mut active = Vec::new();
    for plan in plans {
        // Validate paused plans too, so they can be enabled without rewriting them.
        let rule = Rule::parse(plan)?;
        if plan.enabled {
            active.push(rule);
        }
    }
    Ok(active)
}

pub(crate) fn validate(plans: &[Plan]) -> Result<(), &'static str> {
    compile(plans).map(drop)
}

// Minimal Linux images can run on UTC without any zoneinfo files installed.
fn host_zone(name: &str) -> Result<TimeZone> {
    match name {
        "UTC" | "Etc/UTC" => Ok(TimeZone::UTC),
        _ => Ok(TimeZone::get(name)?),
    }
}

// Select a single minute across all plans, including when multiple rules match.
fn first_today(rules: &[Rule], from: DateTime) -> Option<(i8, i8)> {
    let weekday = from.weekday().to_sunday_zero_offset();
    rules
        .iter()
        .filter(|rule| rule.matches_date(from.month(), from.day(), weekday))
        .filter_map(|rule| rule.at_or_after(from.hour(), from.minute()))
        .min()
}

pub(crate) fn due(plans: &[Plan], timezone: &str, now: i64) -> Result<bool> {
    let rules = compile(plans).map_err(anyhow::Error::msg)?;
    let local = host_zone(timezone)?.to_datetime(Timestamp::from_second(now)?);
    Ok(first_today(&rules, local) == Some((local.hour(), local.minute())))
}

pub(crate) fn next(plans: &[Plan], timezone: &str, after: i64) -> Result<Vec<i64>> {
    let rules = compile(plans).map_err(anyhow::Error::msg)?;
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let zone = host_zone(timezone)?;
    let start = Timestamp::from_second(after)?;
    let mut changes = zone.following(start).peekable();
    let mut offset = zone.to_offset(start);
    let now = offset.to_datetime(start);
    let mut from = now.checked_add((60 - now.second()).seconds())?;
    let mut result = Vec::with_capacity(3);
    // A rule can always land in a DST gap in the current zone. Return any
    // occurrences found in a Gregorian cycle, even if fewer than three exist.
    while result.len() < 3 && from.year() - now.year() <= 400 {
        let time = first_today(&rules, from);
        let candidate = match time {
            Some((h, m)) => from.date().at(h, m, 0, 0),
            None => {
                let mut date = from.date();
                if !rules
                    .iter()
                    .any(|rule| rule.later_in_month(date.month(), date.day()))
                {
                    date = date.last_of_month();
                }
                date.tomorrow()?.at(0, 0, 0, 0)
            }
        };
        let instant = offset.to_timestamp(candidate)?;
        // Search one constant-offset interval at a time. Restarting at the exact
        // transition skips nonexistent local minutes and includes both folds.
        if let Some(change) = changes.next_if(|change| change.timestamp() <= instant) {
            offset = change.offset();
            from = offset.to_datetime(change.timestamp());
            if from.second() != 0 {
                from = from.checked_add((60 - from.second()).seconds())?;
            }
        } else if time.is_some() {
            result.push(instant.as_second());
            from = candidate.checked_add(1.minute())?;
        } else {
            from = candidate;
        }
    }
    Ok(result)
}
