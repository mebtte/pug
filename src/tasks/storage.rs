//! Initialize task history on this host before starting the scheduler.
use anyhow::Result;
use sqlx::SqlitePool;

pub(crate) async fn initialize(pool: &SqlitePool) -> Result<()> {
    sqlx::query("PRAGMA history.journal_mode=WAL")
        .execute(pool)
        .await?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::raw_sql(include_str!("storage/schema.sql"))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    super::deletion::resume(pool).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
