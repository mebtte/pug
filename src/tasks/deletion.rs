//! A WAL commit is atomic within one file. Keep a durable marker in the
//! portable task row until a separate commit has removed this host's runs.
use sqlx::SqlitePool;

use super::{Error, Result, Tasks, store::Record};
use crate::{
    audit::{Category, Outcome},
    system,
};

impl Tasks {
    pub(crate) async fn delete(&self, token: &str, id: i64, base: &str) -> Result<()> {
        let key = self.mark_deleted(token, id, base).await?;
        cleanup(&self.db, &key).await;
        Ok(())
    }

    async fn mark_deleted(&self, token: &str, id: i64, base: &str) -> Result<String> {
        let _guard = system::SETTINGS_LOCK.read().await;
        let (mut tx, actor) = self.write(token).await?;
        let task = Record::read(&mut tx, id).await?;
        task.check(base, &system::local_timezone())?;
        // This commit retires the script, its schedules and the creation key
        // while holding the same write lock as a new worker claim.
        let changed = sqlx::query(
            "UPDATE main.task SET definition=NULL, request_id=NULL WHERE task_key=?1
             AND NOT EXISTS(SELECT 1 FROM history.task_run WHERE task_key=?1 AND status='running')",
        )
        .bind(&task.task_key)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() == 0 {
            return Err(Error::Busy);
        }
        actor
            .write(
                &mut tx,
                Category::Tasks,
                Outcome::Success,
                "删除任务",
                &task.definition.summary(id),
            )
            .await?;
        tx.commit().await?;
        Ok(task.task_key)
    }
}

pub(super) async fn resume(db: &SqlitePool) -> Result<()> {
    let pending: Vec<String> =
        sqlx::query_scalar("SELECT task_key FROM main.task WHERE definition IS NULL")
            .fetch_all(db)
            .await?;
    for key in pending {
        cleanup(db, &key).await;
    }
    Ok(())
}

async fn cleanup(db: &SqlitePool, key: &str) {
    // The deletion already committed. Leave the marker for recovery
    // if either of the two independent, repeatable writes fails.
    if let Err(error) = clear_runs(db, key).await {
        tracing::warn!(?error, "Task history cleanup deferred");
    }
}

async fn clear_runs(db: &SqlitePool, key: &str) -> Result<()> {
    // A restored marker may meet a live worker on a different host.
    sqlx::query("DELETE FROM history.task_run WHERE task_key=? AND status<>'running'")
        .bind(key)
        .execute(db)
        .await?;
    sqlx::query(
        "DELETE FROM main.task WHERE task_key=?1 AND definition IS NULL
         AND NOT EXISTS(SELECT 1 FROM history.task_run WHERE task_key=?1)",
    )
    .bind(key)
    .execute(db)
    .await?;
    Ok(())
}
