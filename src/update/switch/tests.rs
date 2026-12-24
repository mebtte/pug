use super::*;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

fn download<'a>(path: &'a Path, version: &str) -> Result<Candidate<'a>> {
    let script = format!(
        r#"#!/bin/sh
[ "$#" = 1 ] && [ "$1" = --version ] || exit 1
echo 'pug {version}'
"#
    );
    fs::write(path, script)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(Candidate::Upgrade(path))
}

#[tokio::test]
async fn installed_program_is_independent_of_the_download_cache() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let paths = Layout::test(dir.path())?;
    let binary = paths.program.join("pug");
    let file = cache.path().join("release");
    download(&binary, "1.0.0")?;
    let candidate = download(&file, "2.0.0")?;
    let verified = fs::read(&file)?;
    activate(&paths, candidate, "1.0.0", "2.0.0", async |_| Ok(())).await?;
    fs::write(&file, "other")?;
    assert_eq!(fs::read(&binary)?, verified);
    assert_eq!(binary.metadata()?.mode() & 0o777, 0o755);
    Ok(())
}

#[tokio::test]
async fn backup_is_verified_and_can_be_reactivated() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let current = Layout::test(root)?;
    let legacy = Layout::legacy(&root.join("old"));
    crate::cli::private_dir(&legacy.program)?;
    crate::cli::private_dir(&legacy.backup)?;
    for paths in [current, legacy] {
        download(&paths.program.join("pug"), "1.0.0")?;
        let original = fs::read(paths.program.join("pug"))?;
        let file = root.join("release");
        let candidate = download(&file, "2.0.0")?;
        activate(&paths, candidate, "1.0.0", "2.0.0", async |_| Ok(())).await?;
        let metadata = paths.backup.join("previous.json").metadata()?;
        assert_eq!(metadata.mode() & 0o777, 0o600);
        assert_eq!(previous(&paths.backup)?, "1.0.0");
        assert_eq!(fs::read(paths.program.join("pug"))?, fs::read(&file)?);

        // A checksum alone cannot establish that a backup matches its version.
        let error = activate(&paths, Candidate::Backup, "2.0.0", "1.0.1", async |_| {
            panic!("Unexpected service restart")
        })
        .await
        .unwrap_err();
        assert!(error.to_string().contains("version check"));
        assert_eq!(fs::read(paths.program.join("pug"))?, fs::read(&file)?);
        assert_eq!(previous(&paths.backup)?, "1.0.0");

        activate(
            &paths,
            Candidate::Backup,
            "2.0.0",
            "1.0.0",
            async |_| Ok(()),
        )
        .await?;
        assert_eq!(fs::read(paths.program.join("pug"))?, original);
        assert_eq!(previous(&paths.backup)?, "2.0.0");
        fs::write(paths.backup.join("pug"), "damaged")?;
        assert!(previous(&paths.backup).is_err());
    }
    Ok(())
}

#[tokio::test]
async fn restore_rejected_candidate_preserves_installed_program_and_rollback_point() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let paths = Layout::test(root)?;
    download(&paths.program.join("pug"), "1.0.0")?;
    let original = fs::read(paths.program.join("pug"))?;
    let file = root.join("release");
    let first = download(&file, "1.0.1")?;
    activate(&paths, first, "1.0.0", "1.0.1", async |_| Ok(())).await?;
    let installed = fs::read(paths.program.join("pug"))?;
    // A different version and a failed probe must both leave the prior
    // rollback point intact, even if the failing probe prints the right version.
    for (version, fail) in [("2.0.1", false), ("2.0.0", true)] {
        let candidate = download(&file, version)?;
        if fail {
            use std::io::Write;
            fs::OpenOptions::new()
                .append(true)
                .open(&file)?
                .write_all(b"exit 1\n")?;
        }
        let error = activate(&paths, candidate, "1.0.1", "2.0.0", async |_| {
            panic!("Unexpected service restart")
        })
        .await
        .unwrap_err();
        assert!(error.to_string().contains("version check"));
        assert_eq!(fs::read(paths.program.join("pug"))?, installed);
        assert_eq!(previous(&paths.backup)?, "1.0.0");
        assert_eq!(fs::read(paths.backup.join("pug"))?, original);
        assert_eq!(fs::read_dir(&paths.backup)?.count(), 2);
    }
    let candidate = download(&file, "2.0.0")?;
    activate(&paths, candidate, "1.0.1", "2.0.0", async |_| Ok(())).await?;
    assert_eq!(previous(&paths.backup)?, "1.0.1");
    assert_eq!(fs::read(paths.backup.join("pug"))?, installed);
    Ok(())
}

#[tokio::test]
async fn failed_trial_restarts_previous_binary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let paths = Layout::test(root)?;
    download(&paths.program.join("pug"), "0.9.0")?;
    let original = fs::read(paths.program.join("pug"))?;
    let file = root.join("installed");
    let installed = download(&file, "1.0.0")?;
    activate(&paths, installed, "0.9.0", "1.0.0", async |_| Ok(())).await?;
    let next = root.join("candidate");
    let restarts = std::cell::Cell::new(0);
    for _attempt in 0..2 {
        let candidate = download(&next, "2.0.0")?;
        let result = activate(&paths, candidate, "1.0.0", "2.0.0", async |version| {
            restarts.set(restarts.get() + 1);
            let expected = if version == "1.0.0" { &file } else { &next };
            assert_eq!(fs::read(paths.program.join("pug"))?, fs::read(expected)?);
            ensure!(version == "1.0.0", "Health check failed");
            Ok(())
        })
        .await;
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Restored Pug 1.0.0")
        );
    }
    assert_eq!(restarts.get(), 4);
    assert_eq!(previous(&paths.backup)?, "0.9.0");
    assert_eq!(fs::read(paths.backup.join("pug"))?, original);
    Ok(())
}
