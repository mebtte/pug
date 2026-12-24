//! Finish portable writes through SQLite, including after a service crash.
use super::Accounts;
use anyhow::{Context, Result, ensure};
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::path::Path;

impl Accounts {
    pub(crate) async fn prepare_backup(file: &Path) -> Result<()> {
        // A single connection to main avoids opening host databases. Explicitly
        // wait for the SQLite worker to close before returning from pug stop.
        let options = SqliteConnectOptions::new().filename(file);
        let mut db = SqliteConnection::connect_with(&options)
            .await
            .with_context(|| format!("Cannot open {}", file.display()))?;
        let result = checkpoint(&mut db).await;
        db.close().await?;
        result?;
        // An idle third-party connection may still own an empty WAL and its
        // index. Let SQLite remove them when the last connection closes.
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut sidecar = file.as_os_str().to_owned();
            sidecar.push(suffix);
            let path = Path::new(&sidecar);
            ensure!(
                !path.try_exists()?,
                "{} is still present. Close other connections and run pug stop again before backing up",
                path.display()
            );
        }
        Ok(())
    }
}

async fn checkpoint(db: &mut SqliteConnection) -> Result<()> {
    // A busy checkpoint can return a successful SQL result with a nonzero
    // status. Leave the WAL intact for SQLite to recover on the next attempt.
    let busy: i64 = sqlx::query_scalar("PRAGMA main.wal_checkpoint(TRUNCATE)")
        .fetch_one(db)
        .await?;
    ensure!(
        busy == 0,
        "Database busy. Close other connections and run pug stop again before backing up"
    );
    Ok(())
}

#[cfg(test)]
mod tests;
