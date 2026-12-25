use super::*;
use std::{fs, os::unix::fs::MetadataExt};
use tempfile::tempdir;

const ID: &str = "1234567890abcdef1234567890abcdef";
const NEXT: &str = "18446744073709551615.0.0";

#[test]
fn worker_accepts_only_a_fixed_command_and_a_newer_stable_version() -> Result<()> {
    for id in ["", "x", &"a".repeat(33), &"A".repeat(32), &"/".repeat(32)] {
        assert!(Job::new(id, NEXT).is_err());
    }
    for version in [VERSION, "0.0.0", "v2.0.0", "2.0.0-rc", "--help", "../2.0.0"] {
        assert!(Job::new(ID, version).is_err());
    }
    let command = Job::new(ID, NEXT)?.command();
    let command = command.as_std();
    assert_eq!(command.get_program(), "/usr/bin/systemd-run");
    let args: Vec<_> = command.get_args().map(|a| a.to_str().unwrap()).collect();
    assert!(args.contains(&"--unit=pug-update.service"));
    assert!(args.contains(&"--service-type=notify"));
    assert!(args.ends_with(&["--", BIN, "update-worker", ID, NEXT]));
    Ok(())
}

#[tokio::test]
async fn restore_update_status_survives_service_restart_and_stays_on_this_host() -> Result<()> {
    let cache = tempdir()?;
    let root = cache.path();
    let second = "00000000000000000000000000000000";
    let read = || Job::read(root).unwrap().unwrap();
    assert!(Job::read(root)?.is_none());
    Job::new(ID, NEXT)?
        .track(root, async || {
            let job = read();
            assert_eq!(job.state, State::Running);
            assert_eq!(job.id, ID);
            assert_eq!(job.version, NEXT);
            assert!(
                Job::new(second, NEXT)?
                    .ensure_new(root)
                    .unwrap_err()
                    .is::<cli::lock::Busy>()
            );
            Ok(())
        })
        .await?;
    assert_eq!(read().state, State::Succeeded);
    assert!(Job::new(ID, NEXT)?.ensure_new(root).is_err());
    let other = Job::new(second, NEXT)?;
    other.ensure_new(root)?;
    let failure: Result<()> = other
        .track(root, async || anyhow::bail!("private download error"))
        .await;
    assert!(failure.is_err());
    assert_eq!(read().state, State::Failed);
    assert_eq!(read().id, second);
    let files = fs::read_dir(root)?.collect::<std::io::Result<Vec<_>>>()?;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].metadata()?.mode() & 0o777, 0o600);
    assert!(!fs::read_to_string(files[0].path())?.contains("private"));
    let restored = tempdir()?;
    assert!(Job::read(restored.path())?.is_none());
    Ok(())
}

#[tokio::test]
async fn restore_interrupted_worker_releases_the_running_snapshot() -> Result<()> {
    let cache = tempdir()?;
    let root = cache.path();
    let mut run = Box::pin(
        Job::new(ID, NEXT)?.track(root, async || std::future::pending::<Result<()>>().await),
    );
    tokio::select! {
        biased;
        _ = &mut run => panic!("worker exited early"),
        _ = std::future::ready(()) => (),
    }
    assert_eq!(Job::read(root)?.unwrap().state, State::Running);
    drop(run);
    assert_eq!(Job::read(root)?.unwrap().state, State::Unknown);
    Ok(())
}

#[tokio::test]
async fn restore_status_write_failure_preserves_the_committed_upgrade_result() -> Result<()> {
    let cache = tempdir()?;
    let root = cache.path().join("cache");
    fs::create_dir(&root)?;
    let moved = cache.path().join("moved");
    let version = Job::new(ID, NEXT)?
        .track(&root, async || {
            fs::rename(&root, &moved)?;
            Ok(NEXT)
        })
        .await?;
    assert_eq!(version, NEXT);
    assert_eq!(Job::read(&moved)?.unwrap().state, State::Unknown);
    Ok(())
}
