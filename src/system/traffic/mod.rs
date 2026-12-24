//! A host-local, minute-by-minute checkpoint and a read-only live preview.
mod daily;
mod history;
mod source;
mod storage;
#[cfg(test)]
mod tests;

use anyhow::Result;
use history::{History, Observation, Period};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use tokio::sync::watch;

pub(crate) use daily::DailyTraffic;
pub(crate) use storage::initialize;

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Bytes {
    rx: u64,
    tx: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Counters {
    boot: String,
    cards: BTreeMap<u32, Bytes>,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Network {
    rx_rate: u64,
    tx_rate: u64,
    rx: Option<u64>,
    tx: Option<u64>,
    since: Option<i64>,
    periods: Vec<Period>,
}

#[derive(Clone)]
pub(super) struct Recorder(watch::Receiver<Option<History>>);

impl Recorder {
    pub fn start(pool: &SqlitePool) -> Self {
        let (tx, rx) = watch::channel(None);
        let pool = pool.clone();
        tokio::spawn(async move {
            // Publish saved days even if the first counter read or write fails at startup.
            if let Ok(Some(saved)) = storage::latest(&pool).await {
                tx.send_replace(Some(saved));
            }
            // One writer runs for the service lifetime, even with no status subscribers.
            loop {
                match Self::record(&pool).await {
                    Ok(history) => {
                        tx.send_replace(Some(history));
                    }
                    Err(error) => {
                        tracing::warn!(%error, "Cannot record physical network traffic");
                    }
                }
                // Anchor to wall-clock minutes so the midnight sample closes yesterday.
                let wait = Duration::from_secs(60 - super::unix_time() % 60);
                tokio::select! {
                    _ = tx.closed() => break,
                    _ = tokio::time::sleep(wait) => (),
                }
            }
        });
        Self(rx)
    }

    async fn record(pool: &SqlitePool) -> Result<History> {
        let sample = tokio::task::spawn_blocking(|| {
            let counters = source::read()?;
            Observation::new(
                super::unix_time() as i64,
                &super::local_timezone(),
                counters,
            )
        })
        .await??;
        storage::capture(pool, sample).await
    }
}

pub(super) struct Sampler {
    recorder: Recorder,
    last: Option<(Instant, Counters)>,
}

impl Sampler {
    pub fn new(recorder: Recorder) -> Self {
        Self {
            recorder,
            last: source::read().ok().map(|c| (Instant::now(), c)),
        }
    }

    pub fn sample(&mut self, time: u64, zone: &str) -> Network {
        self.update(time as i64, zone, source::read().ok(), Instant::now())
    }

    fn update(
        &mut self,
        time: i64,
        zone: &str,
        current: Option<Counters>,
        now: Instant,
    ) -> Network {
        let mut network = Network::default();
        let history = self.recorder.0.borrow().clone();
        if let Some(counters) = &current {
            if let Some((last, previous)) = &self.last {
                let seconds = now.duration_since(*last).as_secs_f64();
                let (delta, _) = counters.increment(previous);
                network.rx_rate = (delta.rx as f64 / seconds).round() as u64;
                network.tx_rate = (delta.tx as f64 / seconds).round() as u64;
            }
            self.last = Some((now, counters.clone()));
        }
        if let Some(history) = history
            && let Ok((since, periods)) = history.preview(time, zone, current)
        {
            network.since = since;
            network.rx = periods.last().map(|p| p.rx);
            network.tx = periods.last().map(|p| p.tx);
            network.periods = periods;
        }
        network
    }
}
