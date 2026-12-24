use std::{
    fs::{File, TryLockError},
    os::unix::fs::{FileExt, OpenOptionsExt},
    path::Path,
};

use anyhow::{Context, Result};

const LAUNCH: &str = "/run/pug-task-launch.lock";

#[derive(Debug, thiserror::Error)]
#[error("Another Pug operation is in progress or a reboot is pending")]
pub(crate) struct Busy;

/// Keep a stable inode across purge and reinstall. Dropping the file releases
/// the OS lock, including when a CLI process is interrupted.
pub fn maintenance() -> Result<File> {
    acquire(Path::new("/run/pug-maintenance.lock"), || {
        Ok(sysinfo::System::uptime()?)
    })
}

fn acquire(path: &Path, uptime: impl FnOnce() -> Result<u64>) -> Result<File> {
    let file = open(path)?;
    match file.try_lock() {
        Ok(()) => (),
        Err(TryLockError::WouldBlock) => return Err(Busy.into()),
        Err(error) => return Err(error.into()),
    }
    // systemctl can return before shutdown starts. /run is cleared on boot,
    // and a cancelled shutdown expires after 30 seconds of kernel uptime.
    let mut bytes = [0; 8];
    if file.read_at(&mut bytes, 0)? == bytes.len() {
        let start = u64::from_le_bytes(bytes);
        if uptime()?.checked_sub(start).is_some_and(|age| age < 30) {
            return Err(Busy.into());
        }
        file.set_len(0)?;
    }
    Ok(file)
}

pub(crate) async fn request_reboot(
    lock: File,
    uptime: u64,
    run: impl AsyncFnOnce() -> Result<()>,
) -> Result<()> {
    lock.write_all_at(&uptime.to_le_bytes(), 0)?;
    if let Err(error) = run().await {
        lock.set_len(0)?;
        return Err(error);
    }
    Ok(())
}

// Service startup runs during a locked install or upgrade, so it has its own lock.
pub fn service() -> Result<File> {
    exclusive(Path::new("/run/pug-service.lock"))
        .context("A Pug server is already running or the service lock is unavailable")
}

// Protect the short handoff to systemd across CLI and panel processes.
// Existing workers run independently after their unit has started.
pub(crate) fn pause_launches() -> Result<File> {
    exclusive(Path::new(LAUNCH)).context("A task is starting, retry after startup")
}

pub(crate) async fn launch() -> Result<File> {
    let file = open(Path::new(LAUNCH))?;
    loop {
        match file.try_lock_shared() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn open(path: &Path) -> Result<File> {
    Ok(File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?)
}

fn exclusive(path: &Path) -> Result<File> {
    let file = open(path)?;
    file.try_lock()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn reboot_excludes_maintenance_until_failure_or_expiry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("maintenance");
        let at = |second| acquire(&path, || Ok(second));
        let lock = at(0)?;
        assert!(at(0).unwrap_err().is::<Busy>());
        assert!(
            request_reboot(lock, 100, async || anyhow::bail!("systemd unavailable"))
                .await
                .is_err()
        );
        let start = 101;
        request_reboot(at(start)?, start, async || Ok(())).await?;
        assert!(at(start + 29).unwrap_err().is::<Busy>());
        assert_eq!(at(start + 30)?.metadata()?.len(), 0);
        Ok(())
    }
    #[test]
    fn restore_pauses_handoffs_until_installation_commits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("launch.lock");
        let worker = open(&path)?;
        let install = exclusive(&path)?;
        assert!(worker.try_lock_shared().is_err());
        drop(install);
        worker.try_lock_shared()?;
        open(&path)?.try_lock_shared()?;
        assert!(exclusive(&path).is_err());
        Ok(())
    }

    #[test]
    fn maintenance_excludes_concurrent_writers_across_reinstall() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("pug.lock");
        let guard = exclusive(&file)?;
        assert!(exclusive(&file).is_err());
        drop(guard);
        let _next = exclusive(&file)?;
        Ok(())
    }
}
