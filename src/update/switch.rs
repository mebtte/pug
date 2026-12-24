//! The CLI owns the maintenance lock. Keep the previous executable alive through each restart.

use std::{
    fs::{self, File},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{process::Command, time::timeout};

pub(super) enum Candidate<'a> {
    Upgrade(&'a Path),
    Backup,
}

#[derive(Serialize, Deserialize)]
struct Backup {
    version: String,
    sha256: String,
}

fn checksum(path: &Path) -> Result<String> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected an executable file"
    );
    let mut digest = Sha256::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(hex::encode(digest.finalize()))
}

pub(super) fn ensure_installed(root: &Path) -> Result<()> {
    // Compare versions against the executable that will actually be replaced.
    let binary = root.join("pug");
    ensure!(
        std::env::current_exe()?.canonicalize()? == binary.canonicalize()?,
        "Run the installed {} executable",
        binary.display()
    );
    for path in [root, &root.join("backup")] {
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_dir() && meta.uid() == 0 && meta.mode() & 0o022 == 0,
            "Unsafe installation directory: {}",
            path.display()
        );
    }
    Ok(())
}

pub(super) fn previous(backup: &Path) -> Result<String> {
    let record: Backup = serde_json::from_slice(
        &fs::read(backup.join("previous.json")).context("No previous installation found")?,
    )?;
    ensure!(
        record.sha256 == checksum(&backup.join("pug"))?,
        "Backup checksum mismatch"
    );
    super::stable(&record.version)?;
    Ok(record.version)
}

// Run the staged copy on the installation mount before switching. The
// download cache may be mounted noexec.
async fn verify_candidate(path: &Path, target: &str) -> Result<()> {
    let output = timeout(
        Duration::from_secs(10),
        Command::new(path)
            .arg("--version")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("Candidate version check timed out")??;
    ensure!(
        output.status.success() && output.stdout == format!("pug {target}\n").as_bytes(),
        "Candidate failed the version check for Pug {target}"
    );
    Ok(())
}

pub(super) async fn activate(
    root: &Path,
    candidate: Candidate<'_>,
    current: &str,
    target: &str,
    restart: impl AsyncFn(&str) -> Result<()>,
) -> Result<()> {
    let binary = root.join("pug");
    let backup = root.join("backup");
    let stage = tempfile::tempdir_in(&backup)?;
    let next = stage.path().join("next");
    let old = stage.path().join("old");
    let metadata = stage.path().join("previous.json");
    let record = Backup {
        version: current.to_owned(),
        sha256: checksum(&binary)?,
    };

    // Stage a private copy on the program filesystem. /var/cache may be on
    // another mount and the final rename must stay atomic.
    match candidate {
        Candidate::Upgrade(path) => {
            fs::copy(path, &next)?;
            verify_candidate(&next, target).await?;
        }
        Candidate::Backup => {
            fs::copy(backup.join("pug"), &next)?;
        }
    }
    File::open(&next)?.sync_all()?;
    fs::hard_link(&binary, &old)?;
    fs::write(&metadata, serde_json::to_vec(&record)?)?;
    File::open(&metadata)?.sync_all()?;
    File::open(stage.path())?.sync_all()?;

    fs::rename(&next, &binary)?;
    if let Err(failure) = restart(target).await {
        fs::rename(old, binary)?;
        restart(current).await.with_context(|| {
            format!("Update failed ({failure:#}). Restored Pug {current} but startup failed")
        })?;
        bail!("Update failed ({failure:#}). Restored Pug {current}");
    }
    // Promote the rollback point only after the new service has proved healthy.
    // A failed trial leaves any earlier working backup intact.
    fs::rename(old, backup.join("pug"))?;
    fs::rename(metadata, backup.join("previous.json"))?;
    File::open(&backup)?.sync_all()?;
    File::open(root)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests;
