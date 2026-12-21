use std::{fs::File, os::unix::fs::OpenOptionsExt, path::Path};

use anyhow::{Context, Result};

/// Keep a stable inode across purge and reinstall. Dropping the file releases
/// the OS lock, including when a CLI process is interrupted.
pub fn maintenance() -> Result<File> {
    exclusive(Path::new("/run/pug-maintenance.lock"))
        .context("Another Pug maintenance command is running or the lock is unavailable")
}

// Service startup runs during a locked install or upgrade, so it has its own lock.
pub fn service() -> Result<File> {
    exclusive(Path::new("/run/pug-service.lock"))
        .context("A Pug server is already running or the service lock is unavailable")
}

fn exclusive(path: &Path) -> Result<File> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    file.try_lock()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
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
