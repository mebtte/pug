use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::RwLock;

use super::unix_time;

#[cfg(target_os = "linux")]
mod dbus;
#[cfg(target_os = "linux")]
use dbus::Machine;
#[cfg(not(target_os = "linux"))]
mod local;
#[cfg(not(target_os = "linux"))]
use local::Machine;
#[cfg(test)]
mod tests;

// Serialize each read/compare/write/readback sequence across all HTTP clients.
pub(crate) static ACCESS: RwLock<()> = RwLock::const_new(());

trait Backend: Send + 'static {
    fn lock_changes(&self) -> Result<Option<std::fs::File>> {
        Ok(None)
    }
    fn settings(&mut self) -> impl Future<Output = Result<Settings>> + Send;
    fn set_host(&mut self, name: &str) -> impl Future<Output = Result<()>> + Send;
    fn set_zone(&mut self, zone: &str) -> impl Future<Output = Result<()>> + Send;
}

#[derive(Debug, thiserror::Error)]
#[error("System settings changed while editing")]
pub struct Conflict(pub Settings);

#[derive(Debug, Serialize)]
pub struct Settings {
    hostname: String,
    timezone: String,
    timezones: Vec<String>,
    time: u64,
    pub revision: String,
}

impl Settings {
    fn new(hostname: String, timezone: String, mut timezones: Vec<String>) -> Self {
        // Include only editable values. Length prefixes keep field boundaries unambiguous.
        let mut hash = Sha256::new();
        for field in [&hostname, &timezone] {
            hash.update((field.len() as u64).to_be_bytes());
            hash.update(field.as_bytes());
        }

        // Keep the current value selectable, including a legacy timezone alias.
        timezones.push(timezone.clone());
        timezones.sort_unstable();
        timezones.dedup();
        Self {
            hostname,
            timezone,
            timezones,
            time: unix_time(),
            revision: hex::encode(hash.finalize()),
        }
    }
}

pub async fn read() -> Result<Settings> {
    fetch(Machine::connect().await?).await
}

async fn fetch(mut machine: impl Backend) -> Result<Settings> {
    let _guard = ACCESS.read().await;
    machine.settings().await
}

// Called only by the dedicated blocking monitor thread.
pub(super) fn identity() -> (String, String) {
    let _guard = ACCESS.blocking_read();
    (
        sysinfo::System::host_name().unwrap_or_default(),
        super::local_timezone(),
    )
}

pub async fn apply(hostname: &str, timezone: &str, revision: &str) -> Result<Settings> {
    update(Machine::connect().await?, hostname, timezone, revision).await
}

async fn update(
    mut machine: impl Backend,
    hostname: &str,
    timezone: &str,
    revision: &str,
) -> Result<Settings> {
    let guard = ACCESS.write().await;
    let current = machine.settings().await?;
    if current.revision != revision {
        return Err(Conflict(current).into());
    }
    ensure!(valid_hostname(hostname), "Invalid hostname");
    ensure!(
        !timezone.is_empty() && current.timezones.iter().any(|zone| zone == timezone),
        "Unknown timezone"
    );
    if current.hostname == hostname && current.timezone == timezone {
        return Ok(current);
    }

    // Once writes start, keep the lock and finish even if the HTTP client disconnects.
    let (hostname, timezone) = (hostname.to_owned(), timezone.to_owned());
    tokio::spawn(async move {
        let _guard = guard;
        // Keep timer invocations and CLI maintenance outside the entire write,
        // including the interval between a timezone change and its rollback.
        let _maintenance = machine.lock_changes()?;
        let change_zone = current.timezone != timezone;
        if change_zone {
            machine
                .set_zone(&timezone)
                .await
                .context("Failed to set timezone")?;
        }
        if current.hostname != hostname
            && let Err(error) = machine.set_host(&hostname).await
        {
            // hostnamed and timedated act independently. Restore the first write on failure.
            if change_zone {
                machine
                    .set_zone(&current.timezone)
                    .await
                    .context("Failed to set hostname and restore previous timezone")?;
            }
            return Err(error).context("Failed to set hostname");
        }
        // External tools also manage these properties. Verify the effective values.
        let actual = machine.settings().await?;
        if actual.hostname != hostname || actual.timezone != timezone {
            return Err(Conflict(actual).into());
        }
        Ok(actual)
    })
    .await?
}

fn valid_hostname(value: &str) -> bool {
    value.len() <= 64
        && value.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
