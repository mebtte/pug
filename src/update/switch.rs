//! The CLI owns the maintenance lock. Keep the previous executable alive through each restart.

use std::{
    fs::{self, File},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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
    // An old download invoked by accident could select the wrong version or signing key.
    ensure!(
        std::env::current_exe()?.canonicalize()? == root.join("pug"),
        "Run the installed /opt/pug/pug executable"
    );
    for name in ["cache", "backup"] {
        let meta = root.join(name).symlink_metadata()?;
        ensure!(
            meta.is_dir() && meta.uid() == 0 && meta.mode() & 0o022 == 0,
            "Unsafe installation directory: {name}"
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

pub(super) async fn activate(
    root: &Path,
    candidate: &Path,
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

    // Pin both inodes first. During rollback the candidate is itself backup/pug.
    fs::hard_link(candidate, &next)?;
    fs::hard_link(&binary, &old)?;
    fs::write(&metadata, serde_json::to_vec(&record)?)?;
    File::open(&metadata)?.sync_all()?;
    File::open(stage.path())?.sync_all()?;

    // Both paths must be on the same filesystem. Switching never truncates the running binary.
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
mod tests {
    use super::*;

    #[tokio::test]
    async fn backup_is_verified_and_can_be_reactivated() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let backup = root.join("backup");
        fs::create_dir(&backup).unwrap();
        fs::write(root.join("pug"), "original").unwrap();
        fs::write(root.join("release"), "new").unwrap();
        activate(root, &root.join("release"), "1.0.0", "2.0.0", async |_| {
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(previous(&backup).unwrap(), "1.0.0");
        assert_eq!(fs::read(root.join("pug")).unwrap(), b"new");

        activate(
            root,
            &backup.join("pug"),
            "2.0.0",
            "1.0.0",
            async |_| Ok(()),
        )
        .await
        .unwrap();
        assert_eq!(fs::read(root.join("pug")).unwrap(), b"original");
        assert_eq!(previous(&backup).unwrap(), "2.0.0");
        fs::write(backup.join("pug"), "damaged").unwrap();
        assert!(previous(&backup).is_err());
    }

    #[tokio::test]
    async fn failed_trial_restarts_previous_binary() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("backup")).unwrap();
        fs::write(root.join("pug"), "0.9.0").unwrap();
        fs::write(root.join("installed"), "1.0.0").unwrap();
        activate(
            root,
            &root.join("installed"),
            "0.9.0",
            "1.0.0",
            async |_| Ok(()),
        )
        .await
        .unwrap();
        fs::write(root.join("candidate"), "2.0.0").unwrap();
        let restarts = std::cell::Cell::new(0);
        for _attempt in 0..2 {
            let result = activate(
                root,
                &root.join("candidate"),
                "1.0.0",
                "2.0.0",
                async |version| {
                    restarts.set(restarts.get() + 1);
                    assert_eq!(fs::read_to_string(root.join("pug"))?, version);
                    ensure!(version == "1.0.0", "Health check failed");
                    Ok(())
                },
            )
            .await;
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("Restored Pug 1.0.0")
            );
        }
        assert_eq!(restarts.get(), 4);
        assert_eq!(previous(&root.join("backup")).unwrap(), "0.9.0");
        assert_eq!(fs::read(root.join("backup/pug")).unwrap(), b"0.9.0");
    }
}
