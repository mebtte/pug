use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tokio::sync::watch;

use super::{Snapshot, snapshot::Sampler};

type Sample = Option<Arc<Snapshot>>;
const PERIOD: Duration = Duration::from_secs(2);

// Keep one receiver so a new subscriber can immediately borrow the latest sample.
static SHARED: Mutex<Option<watch::Receiver<Sample>>> = Mutex::new(None);

pub fn subscribe() -> watch::Receiver<Sample> {
    let mut current = SHARED.lock().unwrap();
    if let Some(receiver) = current.as_ref()
        && receiver.has_changed().is_ok()
    {
        return receiver.clone();
    }

    let (tx, rx) = watch::channel(None);
    // Disk and OS statistics use blocking system calls. One worker serves every tab.
    if let Err(error) = thread::Builder::new()
        .name("pug-monitor".into())
        .spawn(move || {
            if let Err(error) = run(tx) {
                tracing::error!(%error, "Cannot initialize system monitor");
            }
        })
    {
        tracing::error!(%error, "Cannot start system monitor");
    }
    *current = Some(rx.clone());
    rx
}

fn run(tx: watch::Sender<Sample>) -> anyhow::Result<()> {
    let mut sampler = Sampler::new()?;
    // Both network rates and CPU usage require a baseline and a second reading.
    thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL.max(Duration::from_millis(300)));
    loop {
        {
            // Check and detach atomically with respect to subscribe().
            let mut current = SHARED.lock().unwrap();
            if tx.receiver_count() == 1 {
                *current = None;
                return Ok(());
            }
        }
        tx.send_replace(Some(Arc::new(sampler.snapshot())));
        thread::sleep(PERIOD);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn subscribers_share_a_real_sample() {
        let mut first = subscribe();
        let second = subscribe();
        assert!(first.same_channel(&second));
        tokio::time::timeout(Duration::from_secs(10), first.changed())
            .await
            .unwrap()
            .unwrap();
        let sample = first.borrow();
        let sample = sample.as_deref().unwrap();
        let data = serde_json::to_value(sample).unwrap();
        assert!(data["time"].is_u64());
        assert!(data["cpu"]["usage"].is_number());
        assert!(data["memory"]["available"].is_u64());
        assert!(data["network"]["rxRate"].is_u64());
        assert!(data["network"]["txRate"].is_u64());
    }
}
