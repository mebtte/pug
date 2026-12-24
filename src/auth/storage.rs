//! Attach the same host databases to every connection in a pool.
use anyhow::{Context, Result};
use sqlx::{SqlitePool, sqlite::SqlitePoolOptions};
use std::path::Path;

pub(super) fn pool(sessions: &Path, history: Option<&Path>) -> Result<SqlitePoolOptions> {
    let history = history
        .map(|path| {
            path.to_str()
                .context("Invalid history path")
                .map(str::to_owned)
        })
        .transpose()?;
    let sessions = sessions
        .to_str()
        .context("Invalid session path")?
        .to_owned();
    Ok(SqlitePoolOptions::new().after_connect(move |db, _| {
        let history = history.clone();
        let sessions = sessions.clone();
        Box::pin(async move {
            if let Some(history) = history {
                sqlx::query("ATTACH DATABASE ? AS history")
                    .bind(history)
                    .execute(&mut *db)
                    .await?;
            }
            sqlx::query("ATTACH DATABASE ? AS sessions")
                .bind(sessions)
                .execute(db)
                .await?;
            Ok(())
        })
    }))
}

pub(super) async fn initialize(pool: &SqlitePool) -> Result<()> {
    crate::audit::initialize(pool).await?;
    crate::tasks::storage::initialize(pool).await?;
    let mut db = pool.acquire().await?;
    super::session::initialize(&mut db).await
}
