use super::{
    paths::{self, LINK, MARKER, UNIT},
    program::Program,
};
use crate::cli::{
    Accounts, BIN, CACHE, CONFIG, DATABASE, PROGRAM, ROOT, lock, manage::systemctl, prompt,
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
    if installed {
        systemctl(&["stop", "pug.service"])?;
    }
    let _service = lock::service()?;
    if purge {
        // Keep a mounted data volume or nested filesystem intact during purge.
        let data = Path::new(ROOT).join("data");
        let mounts = fs::read_to_string("/proc/self/mountinfo")?;
        for mount in mounts
            .lines()
            .filter_map(|line| line.split_ascii_whitespace().nth(4))
        {
            ensure!(
                !Path::new(mount).starts_with(&data),
                "Unmount {mount} before purge"
            );
        }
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
        for dir in [Path::new(PROGRAM).join("backup"), CACHE.into()] {
            if paths::exists(&dir)? {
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
