mod task;

use super::*;
use crate::auth::Accounts;
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    process::Command,
};

const CONFIG: &[u8] = b"[http]\nport = 18500\nbase_path = \"/ops/\"\n";

fn source(root: &Path) -> Result<PathBuf> {
    cli::private_dir(root)?;
    cli::private_dir(&root.join("data"))?;
    let config = root.join("config.toml");
    fs::write(&config, CONFIG)?;
    fs::set_permissions(config, fs::Permissions::from_mode(0o600))?;
    Ok(root.join("data/pug.db"))
}

fn extract(archive: &Path, destination: &Path) -> Result<PathBuf> {
    assert_eq!(archive.metadata()?.permissions().mode() & 0o777, 0o600);
    assert!(
        Command::new("/usr/bin/tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(destination)
            .status()?
            .success()
    );
    let root = destination.join("pug");
    cli::check_root(&root)?;
    assert_eq!(fs::read_dir(destination)?.count(), 1);
    assert_eq!(fs::read_dir(&root)?.count(), 2);
    assert_eq!(fs::read_dir(root.join("data"))?.count(), 1);
    assert_eq!(fs::read(root.join("config.toml"))?, CONFIG);
    Ok(root.join("data/pug.db"))
}

#[tokio::test]
async fn restore_online_snapshot_sees_committed_wal_pages_only() -> Result<()> {
    let src = tempfile::tempdir()?;
    let backup = tempfile::tempdir()?;
    let output = backup.path().canonicalize()?.join("备份 ' $(echo ok)");
    fs::create_dir(&output)?;
    let file = source(src.path())?;
    // The source intentionally also contains unrelated files and local databases.
    fs::write(src.path().join("other.tar.gz"), "old")?;
    let db = Accounts::open(&file, true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let old_token = db.login(&username, password.clone()).await?.unwrap();
    let mut conn = db.pool().acquire().await?;
    sqlx::query("PRAGMA main.wal_checkpoint(TRUNCATE)")
        .execute(&mut *conn)
        .await?;
    let definition =
        serde_json::json!({"name":"备份 Pug","action":"backup","directory":output,"plans":[]})
            .to_string();
    sqlx::query("INSERT INTO task(definition) VALUES (?)")
        .bind(&definition)
        .execute(&mut *conn)
        .await?;
    assert!(file.with_extension("db-wal").metadata()?.len() > 0);
    // Leave a concurrent writer active throughout backup.
    let mut pending = db.pool().begin().await?;
    sqlx::query("DELETE FROM task")
        .execute(&mut *pending)
        .await?;
    let archive = create(src.path(), Destination::from_argument(&output)?).await?;
    pending.commit().await?;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM task")
            .fetch_one(&mut *conn)
            .await?,
        0
    );
    drop(conn);
    let fresh = tempfile::tempdir()?;
    let restored = extract(&archive, fresh.path())?;
    Accounts::restore(&restored).await?;
    let target = Accounts::open(&restored, true).await?;
    let saved: Vec<String> = sqlx::query_scalar("SELECT definition FROM task")
        .fetch_all(target.pool())
        .await?;
    assert_eq!(saved, [definition]);
    assert!(target.session(&old_token).await?.is_none());
    assert!(target.login(&username, password).await?.is_some());
    target.close().await;
    let next = create(src.path(), Destination::from_argument(&output)?).await?;
    assert_ne!(archive, next);
    let fresh = tempfile::tempdir()?;
    let restored = extract(&next, fresh.path())?;
    let target = Accounts::portable(&restored, false).await?;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM task")
            .fetch_one(target.pool())
            .await?,
        0
    );
    target.close().await;
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn stopped_source_stays_portable_and_existing_archives_are_preserved() -> Result<()> {
    let src = tempfile::tempdir()?;
    let file = source(src.path())?;
    let db = Accounts::portable(&file, true).await?;
    db.initialize().await?;
    db.close().await;
    Accounts::prepare_backup(&file).await?;
    let output = tempfile::tempdir()?;
    let name = output.path().canonicalize()?.join("name.tar.gz");
    let backup = async || create(src.path(), Destination::from_argument(&name)?).await;
    assert_eq!(backup().await?, name);
    let first = fs::read(&name)?;
    assert!(backup().await.is_err());
    assert_eq!(fs::read(&name)?, first);
    assert_eq!(fs::read_dir(output.path())?.count(), 1);
    assert_eq!(fs::read_dir(src.path().join("data"))?.count(), 1);
    Ok(())
}

#[tokio::test]
async fn invalid_sources_never_publish_or_print_configuration() -> Result<()> {
    let src = tempfile::tempdir()?;
    let file = source(src.path())?;
    let db = Accounts::portable(&file, true).await?;
    let output = tempfile::tempdir()?;
    let out = output.path().canonicalize()?;
    let backup = async || create(src.path(), Destination::from_argument(&out)?).await;
    assert!(backup().await.is_err()); // Empty administrator table.
    db.initialize().await?;
    fs::write(src.path().join("config.toml"), "api-key = private-secret")?;
    assert!(!format!("{:#}", backup().await.unwrap_err()).contains("private-secret"));
    fs::write(src.path().join("config.toml"), CONFIG)?;
    sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (1000, 'future', 1, X'00', 0)")
        .execute(db.pool()).await?;
    assert!(backup().await.is_err());
    sqlx::query("DELETE FROM _sqlx_migrations WHERE version=1000")
        .execute(db.pool())
        .await?;
    sqlx::query("CREATE TABLE sessions(id INTEGER)")
        .execute(db.pool())
        .await?;
    assert!(backup().await.is_err());
    db.close().await;
    assert_eq!(fs::read_dir(&out)?.count(), 0);
    Ok(())
}

#[test]
fn destinations_reject_managed_paths_and_symlinks() -> Result<()> {
    for path in [
        "",
        "relative",
        "/tmp/../opt/pug",
        "/opt//pug/./data",
        "/opt/pug/local",
        cli::PROGRAM,
        cli::CACHE,
        cli::BACKUP,
        cli::LEGACY_PROGRAM,
        "/var/lib/pug",
        "/proc/self/fd",
        "/sys",
        "/dev",
        "/tmp/new\nline",
    ] {
        assert!(check_path(path).is_err(), "{path}");
    }
    assert!(check_path("/opt/pug-backups").is_ok());
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    fs::create_dir(root.join("real"))?;
    symlink(&root, root.join("link"))?;
    for dir in ["link", "link/real", "missing"] {
        assert!(Destination::from_argument(&root.join(dir)).is_err());
    }
    assert!(Destination::from_argument(&root.join("real")).is_ok());
    Ok(())
}

#[tokio::test]
async fn failed_compression_leaves_the_destination_empty() -> Result<()> {
    let stage = tempfile::tempdir()?;
    let output = tempfile::tempdir()?;
    let target = Destination::from_argument(&output.path().canonicalize()?)?;
    // There is no pug subtree in the staging directory, so tar must fail.
    assert!(archive::publish(stage.path(), target).await.is_err());
    assert_eq!(fs::read_dir(output.path())?.count(), 0);
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn moved_directory_cannot_redirect_publication_or_report_false_success() -> Result<()> {
    let stage = tempfile::tempdir()?;
    fs::create_dir(stage.path().join("pug"))?;
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let dir = root.join("backups");
    fs::create_dir(&dir)?;
    let target = Destination::from_argument(&dir.join("pug.tar.gz"))?;
    fs::rename(&dir, root.join("original"))?;
    fs::create_dir(&dir)?;
    let replacement = dir.join("pug.tar.gz");
    fs::write(&replacement, "existing")?;
    assert!(archive::publish(stage.path(), target).await.is_err());
    assert!(root.join("original/pug.tar.gz").is_file());
    assert_eq!(fs::read_to_string(replacement)?, "existing");
    Ok(())
}
