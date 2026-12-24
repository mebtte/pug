use crate::config::Config;
use anyhow::{Context, Result, ensure};
use sqlx::{ConnectOptions, Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::{
    fs::{self, DirBuilder, Permissions},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::Path,
};
use tempfile::TempDir;

pub(super) async fn capture(root: &Path) -> Result<TempDir> {
    let stage = tempfile::Builder::new()
        .prefix("pug-backup-")
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let copy = stage.path().join("pug");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(copy.join("data"))?;
    let original = root.join("config.toml");
    let config = fs::read(&original)?;
    let saved = copy.join("config.toml");
    fs::write(&saved, &config)?;
    fs::set_permissions(&saved, Permissions::from_mode(0o600))?;
    // A parse error can include secrets from the config. Keep it out of
    // command output, task history and audit logs.
    ensure!(Config::load(&saved).is_ok(), "请检查 Pug 配置文件后重试");

    let target = copy.join("data/pug.db");
    // Open the existing database normally so SQLite can remove its sidecars
    // when this is the last connection, including backups after pug stop.
    let mut db = SqliteConnectOptions::new()
        .filename(root.join("data/pug.db"))
        .create_if_missing(false)
        .connect()
        .await?;
    // VACUUM INTO takes a consistent SQLite read snapshot, including committed
    // WAL pages. A dedicated connection sees only the portable main database.
    sqlx::query("VACUUM main INTO ?")
        .bind(target.to_str().context("Invalid snapshot path")?)
        .execute(&mut db)
        .await
        .context("生成 Pug 数据库快照失败")?;
    db.close().await?;
    ensure!(fs::read(original)? == config, "备份期间配置已变化, 请重试");
    fs::set_permissions(&target, Permissions::from_mode(0o600))?;
    verify(&target).await?;
    Ok(stage)
}

async fn verify(path: &Path) -> Result<()> {
    // Read the snapshot on its own, without creating sidecars in the archive.
    let mut db = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(path)
            .read_only(true)
            .immutable(true),
    )
    .await?;
    let status: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(&mut db)
        .await?;
    ensure!(status == "ok", "备份数据库完整性校验失败");
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM main.sqlite_schema WHERE type='table' AND name NOT GLOB 'sqlite_*' ORDER BY name",
    )
    .fetch_all(&mut db)
    .await?;
    ensure!(
        tables == ["_sqlx_migrations", "administrator", "task"],
        "主库结构与当前版本不一致, 请核对 Pug 版本和迁移状态"
    );
    let admin: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM administrator WHERE id=1)")
        .fetch_one(&mut db)
        .await?;
    ensure!(admin, "Pug 备份缺少管理员账号");
    // Match the installer's SQLx migration checks. The immutable connection
    // also rejects any outstanding migration without changing the snapshot.
    sqlx::migrate!("./migrations")
        .run(&mut db)
        .await
        .context("备份数据库版本校验失败, 请核对 Pug 版本和迁移状态")?;
    db.close().await?;
    Ok(())
}
