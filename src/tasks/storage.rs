//! Initialize task history on this host before starting the scheduler.
use anyhow::Result;
use sqlx::SqlitePool;

const RETENTION_SECONDS: i64 = 90 * 86_400;

pub(super) fn cutoff() -> i64 {
    crate::system::unix_time() as i64 - RETENTION_SECONDS
}

pub(crate) async fn prune(pool: &SqlitePool, now: i64) -> sqlx::Result<()> {
    // An active worker still needs its run and pending snapshot to publish a result.
    sqlx::query("DELETE FROM history.task_run WHERE started_at < ? AND status <> 'running'")
        .bind(now - RETENTION_SECONDS)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn initialize(pool: &SqlitePool) -> Result<()> {
    sqlx::query("PRAGMA history.journal_mode=WAL")
        .execute(pool)
        .await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::raw_sql(include_str!("storage/schema.sql"))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    prune(pool, crate::system::unix_time() as i64).await?;
    super::deletion::resume(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
