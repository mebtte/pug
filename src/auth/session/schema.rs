//! Reconcile host-local sessions with the current administrator before serving requests.
use anyhow::Result;
use sqlx::{Connection, SqliteConnection};

pub(crate) async fn exists(db: &mut SqliteConnection) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM sessions.sqlite_master WHERE type='table' AND name='session')",
    )
    .fetch_one(db)
    .await?)
}

pub(crate) async fn initialize(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query("PRAGMA sessions.journal_mode=WAL")
        .execute(&mut *db)
        .await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::raw_sql(
        "CREATE TABLE IF NOT EXISTS sessions.session (
             token_hash BLOB PRIMARY KEY NOT NULL,
             expires INTEGER NOT NULL,
             admin_revision INTEGER NOT NULL,
             account_fingerprint BLOB NOT NULL
         );
         CREATE INDEX IF NOT EXISTS sessions.session_expires ON session(expires);",
    )
    .execute(&mut *tx)
    .await?;
    // Restoring a different main database must permanently revoke stale tokens.
    if let Some((revision, fingerprint)) = super::current_account(&mut tx).await? {
        prune(&mut tx, revision, &fingerprint).await?;
    } else {
        sqlx::query("DELETE FROM sessions.session")
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub(super) async fn prune(
    db: &mut SqliteConnection,
    revision: i64,
    fingerprint: &[u8],
) -> Result<()> {
    sqlx::query(
        "DELETE FROM sessions.session
         WHERE expires <= unixepoch() OR admin_revision <> ? OR account_fingerprint <> ?",
    )
    .bind(revision)
    .bind(fingerprint)
    .execute(db)
    .await?;
    Ok(())
}
