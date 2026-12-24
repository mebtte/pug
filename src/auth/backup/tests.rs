use super::*;
use sqlx::sqlite::SqliteJournalMode;
use std::{fs, time::Duration};

#[tokio::test]
async fn restore_busy_checkpoint_reports_failure_then_keeps_the_latest_commit() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("pug.db");
    assert!(Accounts::prepare_backup(&path).await.is_err());
    assert!(!path.exists());
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::ZERO);
    let mut writer = SqliteConnection::connect_with(&options).await?;
    sqlx::query("CREATE TABLE sample (value TEXT)")
        .execute(&mut writer)
        .await?;
    let mut reader = SqliteConnection::connect_with(&options).await?;
    let mut snapshot = reader.begin().await?;
    sqlx::query("SELECT * FROM sample")
        .fetch_all(&mut *snapshot)
        .await?;
    sqlx::query("INSERT INTO sample VALUES ('last commit')")
        .execute(&mut writer)
        .await?;
    // This snapshot pins the old pages, so SQLite must preserve the WAL.
    assert!(checkpoint(&mut writer).await.is_err());
    assert!(path.with_extension("db-wal").metadata()?.len() > 0);
    snapshot.commit().await?;
    reader.close().await?;
    // Even an idle connection keeps the shared index alive.
    assert!(Accounts::prepare_backup(&path).await.is_err());
    writer.close().await?;
    Accounts::prepare_backup(&path).await?;
    assert_eq!(fs::read_dir(tmp.path())?.count(), 1);
    let mut db = SqliteConnection::connect_with(&options).await?;
    let value: String = sqlx::query_scalar("SELECT value FROM sample")
        .fetch_one(&mut db)
        .await?;
    assert_eq!(value, "last commit");
    db.close().await?;
    Ok(())
}

#[tokio::test]
async fn restore_recovers_a_committed_task_from_the_wal() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let active = tmp.path().join("active.db");
    let backup = tmp.path().join("pug.db");
    let db = Accounts::portable(&active, true).await?;
    let mut conn = db.pool().acquire().await?;
    checkpoint(&mut conn).await?;
    sqlx::query("INSERT INTO task (definition) VALUES ('{}')")
        .execute(&mut *conn)
        .await?;
    // Simulate a crash before SQLite checkpoints the committed task.
    fs::copy(&active, &backup)?;
    fs::copy(
        active.with_extension("db-wal"),
        backup.with_extension("db-wal"),
    )?;
    drop(conn);
    db.close().await;
    assert!(backup.with_extension("db-wal").metadata()?.len() > 0);
    Accounts::prepare_backup(&backup).await?;
    assert!(!backup.with_extension("db-wal").exists());
    let server = Accounts::portable(&backup, false).await?;
    let tasks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM task")
        .fetch_one(server.pool())
        .await?;
    assert_eq!(tasks, 1);
    server.close().await;
    Ok(())
}

#[tokio::test]
async fn restore_session_activity_leaves_the_portable_database_unchanged() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("pug.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let mut conn = db.pool().acquire().await?;
    checkpoint(&mut conn).await?;
    drop(conn);
    let before = fs::read(&path)?;
    let token = db.login(&name, password).await?.unwrap();
    let mut connections = Vec::new();
    for _ in 0..4 {
        let mut conn = db.pool().acquire().await?;
        assert_eq!(
            Accounts::session_on(&mut conn, &token).await?,
            Some(name.clone())
        );
        connections.push(conn);
    }
    drop(connections);
    assert_eq!(db.renew_session(&token).await?, Some(name));
    db.logout(&token).await?;
    assert_eq!(path.with_extension("db-wal").metadata()?.len(), 0);
    db.close().await;
    assert!(before == fs::read(path)?);
    Ok(())
}
