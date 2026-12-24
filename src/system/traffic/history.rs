use super::{Bytes, Counters};
use anyhow::Result;
use jiff::{Timestamp, ToSpan, civil::Date, tz::TimeZone};
use serde::Serialize;
use std::collections::BTreeMap;

const RETENTION: i32 = 90;
const WINDOWS: [i32; 5] = [1, 3, 7, 30, RETENTION];

pub(super) fn oldest(today: Date) -> Date {
    today.saturating_sub((RETENTION - 1).days())
}

#[derive(Clone, Debug)]
pub(super) struct Observation {
    pub at: i64,
    pub date: Date,
    pub midnight: bool,
    pub counters: Counters,
}

pub(super) fn local(at: i64, zone: &str) -> Result<jiff::civil::DateTime> {
    let zone = match zone {
        "UTC" | "Etc/UTC" => TimeZone::UTC,
        _ => TimeZone::get(zone)?,
    };
    Ok(zone.to_datetime(Timestamp::from_second(at)?))
}

impl Observation {
    pub fn new(at: i64, zone: &str, counters: Counters) -> Result<Self> {
        let time = local(at, zone)?;
        Ok(Self {
            at,
            date: time.date(),
            midnight: time.hour() == 0 && time.minute() == 0,
            counters,
        })
    }
}

impl Bytes {
    fn add(&mut self, extra: Self) {
        self.rx = self.rx.saturating_add(extra.rx);
        self.tx = self.tx.saturating_add(extra.tx);
    }
}

impl Counters {
    // Interface indexes survive renames but are scoped to one boot. A new card
    // starts at its first reading. A reset can affect either direction alone.
    pub(super) fn increment(&self, before: &Self) -> (Bytes, bool) {
        let mut total = Bytes::default();
        let reboot = self.boot != before.boot;
        let mut incomplete = reboot || self.cards.keys().ne(before.cards.keys());
        for (index, bytes) in &self.cards {
            if reboot {
                total.add(*bytes);
            } else if let Some(last) = before.cards.get(index) {
                incomplete |= bytes.rx < last.rx || bytes.tx < last.tx;
                total.add(Bytes {
                    rx: bytes.rx.checked_sub(last.rx).unwrap_or(bytes.rx),
                    tx: bytes.tx.checked_sub(last.tx).unwrap_or(bytes.tx),
                });
            }
        }
        (total, incomplete)
    }
}

#[derive(Clone, Default, Debug)]
pub(super) struct Day {
    pub bytes: Bytes,
    pub incomplete: bool,
}

#[derive(Clone, Debug)]
pub(super) struct History {
    pub since: i64,
    pub last: Observation,
    pub daily: BTreeMap<Date, Day>,
}

#[derive(Debug, Serialize)]
pub(super) struct Period {
    pub days: i32,
    pub rx: u64,
    pub tx: u64,
    pub incomplete: bool,
}

impl History {
    pub fn start(first: Observation) -> Self {
        Self {
            since: first.at,
            daily: BTreeMap::from([(first.date, Day::default())]),
            last: first,
        }
    }

    pub fn advance(&mut self, now: Observation) -> bool {
        let (previous, today) = (self.last.date, now.date);
        // Preserve the last good checkpoint when the clock moves backwards.
        if now.at <= self.last.at || today < previous {
            return false;
        }
        let (delta, partial) = now.counters.increment(&self.last.counters);
        let current = self.daily.entry(today).or_default();
        if today == previous {
            current.bytes.add(delta);
            current.incomplete |= partial;
        } else if now.midnight && today.yesterday().ok() == Some(previous) {
            let closing = self.daily.entry(previous).or_default();
            closing.bytes.add(delta);
            closing.incomplete |= partial;
        } else {
            // A missed midnight leaves no reliable split for cross-day bytes.
            current.incomplete = true;
            self.daily.entry(previous).or_default().incomplete = true;
        }
        self.last = now;
        let cutoff = oldest(today);
        self.daily.retain(|date, _| *date >= cutoff);
        true
    }

    // Both the stream and daily chart project onto a private copy so they
    // close yesterday identically while the midnight checkpoint is pending.
    pub(super) fn project(
        &mut self,
        at: i64,
        zone: &str,
        counters: Option<Counters>,
    ) -> Result<(Date, bool)> {
        let today = local(at, zone)?.date();
        let partial = counters.is_none() || at < self.last.at || today < self.last.date;
        if let Some(counters) = counters {
            self.advance(Observation::new(at, zone, counters)?);
        }
        Ok((today, partial))
    }

    pub fn preview(
        mut self,
        at: i64,
        zone: &str,
        counters: Option<Counters>,
    ) -> Result<(Option<i64>, Vec<Period>)> {
        let (today, partial) = self.project(at, zone, counters)?;
        let start = local(self.since, zone)?.date();
        let mut sum = Bytes::default();
        let mut incomplete = partial;
        let mut periods = Vec::with_capacity(WINDOWS.len());
        for (i, date) in today
            .series((-1).day())
            .take(RETENTION as usize)
            .enumerate()
        {
            if let Some(day) = self.daily.get(&date) {
                sum.add(day.bytes);
                incomplete |= day.incomplete;
            } else if date >= start {
                incomplete = true;
            }
            let days = i as i32 + 1;
            if WINDOWS.contains(&days) {
                periods.push(Period {
                    days,
                    rx: sum.rx,
                    tx: sum.tx,
                    incomplete,
                });
            }
        }
        let since = (start >= oldest(today) && self.since <= at).then_some(self.since);
        Ok((since, periods))
    }
}
