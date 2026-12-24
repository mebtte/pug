use super::{Counters, History, history, source, storage};
use crate::system::{local_timezone, unix_time};
use anyhow::Result;
use serde::Serialize;
use sqlx::SqlitePool;

#[derive(Serialize)]
pub(crate) struct DailyTraffic {
    today: String,
    daily: Vec<Entry>,
}

#[derive(Serialize)]
struct Entry {
    date: String,
    rx: u64,
    tx: u64,
    incomplete: bool,
}

impl DailyTraffic {
    pub(crate) async fn read(pool: &SqlitePool) -> Result<Self> {
        let saved = storage::latest(pool).await?;
        tokio::task::spawn_blocking(move || {
            let counters = source::read().ok();
            Self::at(saved, unix_time() as i64, &local_timezone(), counters)
        })
        .await?
    }

    pub(super) fn at(
        saved: Option<History>,
        at: i64,
        zone: &str,
        counters: Option<Counters>,
    ) -> Result<Self> {
        let Some(mut saved) = saved else {
            return Ok(Self {
                today: history::local(at, zone)?.date().to_string(),
                daily: Vec::new(),
            });
        };
        let (today, partial) = saved.project(at, zone, counters)?;
        // Preserve missing days as gaps, distinct from observed days with zero traffic.
        let daily = saved
            .daily
            .range(history::oldest(today)..=today)
            .map(|(date, day)| Entry {
                date: date.to_string(),
                rx: day.bytes.rx,
                tx: day.bytes.tx,
                incomplete: day.incomplete || (*date == today && partial),
            })
            .collect();
        Ok(Self {
            today: today.to_string(),
            daily,
        })
    }
}
