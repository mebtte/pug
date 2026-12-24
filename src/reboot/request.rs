//! The system page and the task scheduler use the same protected operation.
use std::{fs::File, time::Duration};

use anyhow::{Context, Result, ensure};
use tokio::{process::Command, time::timeout};

use crate::cli::lock;

pub(crate) type Handler = fn() -> Result<Request>;

pub(crate) enum Request {
    System(File),
    #[cfg(test)]
    Mock(fn() -> Result<()>),
}

// Reserve the system before waiting for the task transaction. A busy minute
// stays skipped even when maintenance finishes while the claim is pending.
pub(crate) fn now() -> Result<Request> {
    Ok(Request::System(lock::maintenance()?))
}

pub(crate) async fn execute(prepared: Result<Request>) -> Result<()> {
    match prepared? {
        Request::System(guard) => {
            lock::request_reboot(guard, sysinfo::System::uptime()?, reboot).await
        }
        #[cfg(test)]
        Request::Mock(run) => run(),
    }
}

async fn reboot() -> Result<()> {
    // Wait only for systemd to accept the job. Bound an unresponsive system
    // bus so the panel can finish the history entry and release the lock.
    let status = timeout(
        Duration::from_secs(10),
        Command::new("/usr/bin/systemctl")
            .args(["--no-block", "reboot"])
            .kill_on_drop(true)
            .status(),
    )
    .await
    .context("systemctl reboot timed out")??;
    ensure!(status.success(), "systemctl reboot failed with {status}");
    Ok(())
}
