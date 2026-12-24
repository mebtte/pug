//! Host-local databases belong to root, separate from the dynamic script user.
use super::{legacy, paths};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub(super) const DIR: &str = "/opt/pug/local";
const HISTORY: &str = "task-runs.db";
const DATABASES: [&str; 2] = [HISTORY, "sessions.db"];

fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    DATABASES.into_iter().flat_map(move |name| {
        ["-shm", "-wal", "-journal", ""]
            .into_iter()
            .map(move |suffix| dir.join(format!("{name}{suffix}")))
    })
}

fn managed(dir: &Path) -> Result<bool> {
    if !paths::exists(dir)? {
        return Ok(false);
    }
    paths::check_dir(dir)?;
    if !paths::marked(dir)? {
        ensure!(
            fs::read_dir(dir)?.next().is_none(),
            "Unmanaged directory: {}",
            dir.display()
        );
        return Ok(false);
    }
    // Validate both databases and their sidecars before changing any file.
    for file in files(dir) {
        if paths::exists(&file)? {
            paths::check_file(&file)?;
            ensure!(
                file.symlink_metadata()?.nlink() == 1,
                "Linked local database file: {}",
                file.display()
            );
        }
    }
    Ok(true)
}

pub(crate) fn prepare() -> Result<(PathBuf, PathBuf)> {
    prepare_in(active_dir()?)
}

// During an update from the split layout the old updater restarts its unit
// before the operator can run 'pug install'. Keep all writers on the same DB.
fn active_dir() -> Result<&'static Path> {
    if legacy::active()? {
        return Ok(Path::new(legacy::LOCAL));
    }
    paths::check_dir(Path::new(crate::cli::ROOT))?;
    Ok(Path::new(DIR))
}

// Workers outlive the panel. Only open the existing, protected history.
pub(crate) fn worker_history() -> Result<PathBuf> {
    worker_history_in(active_dir()?)
}

fn worker_history_in(dir: &Path) -> Result<PathBuf> {
    paths::check_dir(dir)?;
    ensure!(paths::marked(dir)?, "Missing local installation marker");
    let file = dir.join(HISTORY);
    paths::check_file(&file)?;
    let meta = file.symlink_metadata()?;
    ensure!(
        dir.metadata()?.mode() & 0o077 == 0 && meta.mode() & 0o077 == 0 && meta.nlink() == 1,
        "Unsafe task history permissions"
    );
    Ok(file)
}

fn prepare_in(dir: &Path) -> Result<(PathBuf, PathBuf)> {
    let owned = managed(dir)?;
    paths::private_dir(dir)?;
    if !owned {
        paths::create(&dir.join(paths::MARKER), b"Pug\n", 0o600)?;
    }
    let [history, sessions] = DATABASES.map(|name| dir.join(name));
    for file in files(dir) {
        if paths::exists(&file)? {
            fs::set_permissions(file, fs::Permissions::from_mode(0o600))?;
        } else if file == history || file == sessions {
            paths::create(&file, &[], 0o600)?;
        }
    }
    Ok((history, sessions))
}

pub(super) fn purge() -> Result<()> {
    clear(Path::new(DIR))
}

// All workers and the panel are stopped. Copy SQLite's complete file set
// across filesystems, retaining the originals until installation commits.
pub(super) fn stage(source: &Path, target: &Path) -> Result<()> {
    ensure!(
        !paths::exists(target)?,
        "Local database directory already exists: {}",
        target.display()
    );
    if managed(source)? {
        let stage = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in(target.parent().context("Missing local parent")?)?;
        paths::create(&stage.path().join(paths::MARKER), b"Pug\n", 0o600)?;
        for file in files(source) {
            if paths::exists(&file)? {
                let name = file.file_name().context("Invalid database filename")?;
                paths::copy(&file, &stage.path().join(name), 0o600)?;
            }
        }
        fs::rename(stage.path(), target)?;
    }
    Ok(())
}

pub(super) fn clear(dir: &Path) -> Result<()> {
    if managed(dir)? {
        // Remove only Pug's SQLite files, including any sidecars left by a crash.
        for path in files(dir) {
            if paths::exists(&path)? {
                fs::remove_file(path)?;
            }
        }
        fs::remove_file(dir.join(paths::MARKER))?;
        paths::remove_empty(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn workers_require_existing_private_history() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("pug");
        assert!(worker_history_in(&dir).is_err());
        assert!(!dir.exists());
        let (history, _) = prepare_in(&dir)?;
        assert_eq!(worker_history_in(&dir)?, history);
        fs::set_permissions(&history, fs::Permissions::from_mode(0o644))?;
        assert!(worker_history_in(&dir).is_err());
        fs::set_permissions(&history, fs::Permissions::from_mode(0o600))?;
        fs::hard_link(&history, root.path().join("linked"))?;
        assert!(worker_history_in(&dir).is_err());
        Ok(())
    }

    #[test]
    fn prepare_keeps_existing_data_and_protects_both_databases() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("pug");
        let (history, sessions) = prepare_in(&dir)?;
        assert_eq!(history, dir.join("task-runs.db"));
        assert_eq!(sessions, dir.join("sessions.db"));
        assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
        assert_eq!(sessions.metadata()?.mode() & 0o777, 0o600);
        assert_eq!(history.metadata()?.mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(&dir)?.count(), 3); // marker and two databases
        // Repair a missing session file while preserving this host's runs.
        fs::write(&history, b"runs")?;
        fs::remove_file(&sessions)?;
        prepare_in(&dir)?;
        assert_eq!(fs::read(&history)?, b"runs");
        assert_eq!(fs::read(&sessions)?, b"");
        for file in files(&dir) {
            fs::write(&file, b"keep")?;
            fs::set_permissions(file, fs::Permissions::from_mode(0o644))?;
        }
        prepare_in(&dir)?;
        for file in files(&dir) {
            assert_eq!(file.metadata()?.mode() & 0o777, 0o600);
            assert_eq!(fs::read(file)?, b"keep");
        }
        clear(&dir)?;
        assert!(!dir.exists());
        prepare_in(&dir)?;
        assert_eq!(fs::read(history)?, b"");
        assert_eq!(fs::read(sessions)?, b"");
        Ok(())
    }

    #[test]
    fn prepare_and_purge_reject_unmanaged_or_linked_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("pug");
        fs::create_dir(&dir)?;
        fs::write(dir.join("task-runs.db"), b"unrelated")?;
        assert!(clear(&dir).is_err());
        fs::write(dir.join(paths::MARKER), b"Pug\n")?;
        for name in ["task-runs.db-wal", "sessions.db", "sessions.db-journal"] {
            let link = dir.join(name);
            symlink(root.path().join("missing"), &link)?;
            assert!(prepare_in(&dir).is_err());
            assert!(clear(&dir).is_err());
            fs::remove_file(link)?;
        }
        let outside = root.path().join("outside");
        fs::write(&outside, b"private")?;
        fs::hard_link(&outside, dir.join("sessions.db-shm"))?;
        assert!(prepare_in(&dir).is_err());
        assert!(clear(&dir).is_err());
        assert_eq!(fs::read(dir.join("task-runs.db"))?, b"unrelated");
        assert_eq!(fs::read(outside)?, b"private");
        Ok(())
    }

    #[test]
    fn restore_staged_upgrade_keeps_both_databases_until_commit() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().join("old");
        let target = root.path().join("local");
        let (history, sessions) = prepare_in(&source)?;
        fs::write(&history, "runs")?;
        fs::write(&sessions, "tokens")?;
        fs::write(source.join("sessions.db-wal"), "wal")?;
        fs::write(source.join("other"), "keep")?;
        stage(&source, &target)?;
        assert!(stage(&source, &target).is_err());
        clear(&target)?;
        assert_eq!(fs::read(&sessions)?, b"tokens");
        assert_eq!(fs::read(&history)?, b"runs");
        stage(&source, &target)?;
        clear(&source)?;
        assert_eq!(fs::read(source.join("other"))?, b"keep");
        assert!(!target.join("other").exists());
        assert_eq!(fs::read(target.join("sessions.db-wal"))?, b"wal");
        assert_eq!(fs::read(target.join("sessions.db"))?, b"tokens");
        assert_eq!(fs::read(worker_history_in(&target)?)?, b"runs");
        Ok(())
    }
}
