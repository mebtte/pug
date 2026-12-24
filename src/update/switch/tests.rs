use super::*;
use std::os::unix::fs::PermissionsExt;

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
    let program = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let root = program.path();
    let binary = root.join("pug");
    let file = cache.path().join("release");
    fs::create_dir(root.join("backup"))?;
    fs::write(&binary, "original")?;
    let candidate = download(&file, "2.0.0")?;
    let verified = fs::read(&file)?;
    activate(root, candidate, "1.0.0", "2.0.0", async |_| Ok(())).await?;
    fs::write(&file, "other")?;
    assert_eq!(fs::read(&binary)?, verified);
    assert_eq!(binary.metadata()?.mode() & 0o777, 0o755);
    Ok(())
}

#[tokio::test]
async fn backup_is_verified_and_can_be_reactivated() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let backup = root.join("backup");
    fs::create_dir(&backup)?;
    fs::write(root.join("pug"), "original")?;
    let file = root.join("release");
    let candidate = download(&file, "2.0.0")?;
    activate(root, candidate, "1.0.0", "2.0.0", async |_| Ok(())).await?;
    assert_eq!(previous(&backup)?, "1.0.0");
    assert_eq!(fs::read(root.join("pug"))?, fs::read(&file)?);

    activate(root, Candidate::Backup, "2.0.0", "1.0.0", async |_| Ok(())).await?;
    assert_eq!(fs::read(root.join("pug"))?, b"original");
    assert_eq!(previous(&backup)?, "2.0.0");
    fs::write(backup.join("pug"), "damaged")?;
    assert!(previous(&backup).is_err());
    Ok(())
}

#[tokio::test]
async fn restore_rejected_candidate_preserves_installed_program_and_rollback_point() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let backup = root.join("backup");
    fs::create_dir(&backup)?;
    fs::write(root.join("pug"), "original")?;
    let file = root.join("release");
    let first = download(&file, "1.0.1")?;
    activate(root, first, "1.0.0", "1.0.1", async |_| Ok(())).await?;
    let installed = fs::read(root.join("pug"))?;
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
        let error = activate(root, candidate, "1.0.1", "2.0.0", async |_| {
            panic!("Unexpected service restart")
        })
        .await
        .unwrap_err();
        assert!(error.to_string().contains("version check"));
        assert_eq!(fs::read(root.join("pug"))?, installed);
        assert_eq!(previous(&backup)?, "1.0.0");
        assert_eq!(fs::read(backup.join("pug"))?, b"original");
        assert_eq!(fs::read_dir(&backup)?.count(), 2);
    }
    let candidate = download(&file, "2.0.0")?;
    activate(root, candidate, "1.0.1", "2.0.0", async |_| Ok(())).await?;
    assert_eq!(previous(&backup)?, "1.0.1");
    assert_eq!(fs::read(backup.join("pug"))?, installed);
    Ok(())
}

#[tokio::test]
async fn failed_trial_restarts_previous_binary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("backup"))?;
    fs::write(root.join("pug"), "0.9.0")?;
    let file = root.join("installed");
    let installed = download(&file, "1.0.0")?;
    activate(root, installed, "0.9.0", "1.0.0", async |_| Ok(())).await?;
    let next = root.join("candidate");
    let restarts = std::cell::Cell::new(0);
    for _attempt in 0..2 {
        let candidate = download(&next, "2.0.0")?;
        let result = activate(root, candidate, "1.0.0", "2.0.0", async |version| {
            restarts.set(restarts.get() + 1);
            let expected = if version == "1.0.0" { &file } else { &next };
            assert_eq!(fs::read(root.join("pug"))?, fs::read(expected)?);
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
    assert_eq!(previous(&root.join("backup"))?, "0.9.0");
    assert_eq!(fs::read(root.join("backup/pug"))?, b"0.9.0");
    Ok(())
}
