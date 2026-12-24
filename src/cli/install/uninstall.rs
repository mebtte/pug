use super::{
    paths::{self, LINK, MARKER, UNIT},
    program::Program,
};
use crate::cli::{
    Accounts, BACKUP, BIN, CACHE, CONFIG, DATABASE, PROGRAM, ROOT, lock, manage::systemctl, prompt,
};
use anyhow::{Result, ensure};
use std::{fs, path::Path};

pub async fn uninstall(purge: bool) -> Result<()> {
    let program = Program::inspect()?;
    let installed = program.complete();
    ensure!(
        installed || program.absent(),
        "Run pug install to repair the installation first"
    );
    if purge {
        println!(
            "Delete Pug configuration, accounts, sessions, tasks, history and schedules?\n{CONFIG}\n{ROOT}/data\nLocal databases in {}",
            super::local::DIR
        );
        if !matches!(
            prompt::line("Continue? [y/N] ")?
                .to_ascii_lowercase()
                .as_str(),
            "y" | "yes"
        ) {
            return Ok(());
        }
    }
    let _pause = lock::pause_launches()?;
    crate::tasks::ensure_idle().await?;
    // A nested mount can expose unrelated files under a managed directory.
    // Check before stopping the service or changing any saved task.
    check_mounts(&fs::read_to_string("/proc/self/mountinfo")?, purge)?;
    if installed {
        systemctl(&["stop", "pug.service"])?;
    }
    let _service = lock::service()?;
    if purge {
        super::local::purge()?;
    } else {
        let db = Accounts::portable(Path::new(DATABASE), false).await?;
        crate::tasks::disarm(db.pool()).await?;
        db.close().await;
    }
    if installed {
        systemctl(&["disable", "pug.service"])?;
        fs::remove_file(UNIT)?;
        systemctl(&["daemon-reload"])?;
        fs::remove_file(LINK)?;
        fs::remove_file(BIN)?;
        for dir in [Path::new(BACKUP), Path::new(CACHE)] {
            if paths::exists(dir)? {
                fs::remove_dir_all(dir)?;
            }
        }
        let dir = Path::new(PROGRAM);
        fs::remove_file(dir.join(MARKER))?;
        paths::remove_empty(dir)?;
    }
    if purge {
        fs::remove_file(CONFIG)?;
        fs::remove_dir_all(Path::new(ROOT).join("data"))?;
        paths::remove_empty(Path::new(ROOT))?;
        println!("Pug and its data have been removed.");
    } else {
        println!("Pug uninstalled. Configuration and data remain in {ROOT}.");
    }
    Ok(())
}

fn check_mounts(mounts: &str, purge: bool) -> Result<()> {
    for mount in mounts
        .lines()
        .filter_map(|line| line.split_ascii_whitespace().nth(4))
    {
        let path = Path::new(mount);
        let program = [PROGRAM, BACKUP, CACHE]
            .iter()
            .any(|dir| path.starts_with(dir));
        let data = purge && path.starts_with(ROOT) && path != Path::new(ROOT);
        ensure!(!program && !data, "Unmount {mount} before uninstalling");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_protects_nested_mounts_before_removing_files() {
        let check = |path, purge| {
            check_mounts(
                &format!("5 1 8:1 / {path} rw - ext4 /dev/example rw"),
                purge,
            )
        };
        for path in [PROGRAM, CACHE, "/opt/pug/backup/nested"] {
            assert!(check(path, false).is_err());
        }
        for path in [super::super::local::DIR, "/opt/pug/data"] {
            assert!(check(path, false).is_ok());
            assert!(check(path, true).is_err());
        }
        assert!(check(ROOT, true).is_ok());
        assert!(check("/opt/pug-backups", true).is_ok());
    }
}
