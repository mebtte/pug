//! Task runs and output live in the attached history database on this host.
use std::collections::HashMap;

use serde::Serialize;
use sqlx::{FromRow, SqliteConnection};

use super::{Action, Error, Result, Tasks, runner::Outcome};

const PER_TASK: i64 = 100;

// Polling endpoints intentionally select only metadata. Load the bounded
// stdout/stderr transcript on demand when the user expands a single row.
const FIELDS: &str =
    "id, task_id, name, user, action, trigger, started_at, duration_ms, status, exit_code";

// Apply ownership and deletion checks before ordering or limiting results.
// The same host can retain history from a different portable database.
const VISIBLE_RUNS: &str = "(SELECT r.* FROM history.task_run r
    JOIN main.task t ON t.id=r.task_id AND t.task_key=r.task_key
    WHERE t.definition IS NOT NULL)";

#[derive(Debug, FromRow, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Run {
    pub id: i64,
    pub task_id: i64,
    pub name: String,
    pub user: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    pub trigger: String,
    pub started_at: i64,
    pub duration_ms: Option<i64>,
    pub status: String,
    pub exit_code: Option<i32>,
    #[sqlx(default)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
}

impl Run {
    pub(super) async fn prune(db: &mut SqliteConnection, task_key: &str) -> Result<()> {
        // Count the active run toward the quota and protect its result slot
        // even if a long job has accumulated more than 100 skipped triggers.
        sqlx::query(
            "DELETE FROM history.task_run WHERE id IN (
                SELECT id FROM history.task_run WHERE task_key=?
                ORDER BY (status='running') DESC, id DESC LIMIT -1 OFFSET ?)",
        )
        .bind(task_key)
        .bind(PER_TASK)
        .execute(db)
        .await?;
        Ok(())
    }

    pub(super) async fn retry(
        db: &mut SqliteConnection,
        task_key: &str,
        key: &str,
        base: &str,
    ) -> Result<Option<Self>> {
        // Reuse a result only for the same task version, including its timezone.
        Ok(sqlx::query_as(&format!(
            "SELECT {FIELDS} FROM history.task_run WHERE task_key=? AND request_id=? AND revision=?"
        ))
        .bind(task_key)
        .bind(key)
        .bind(base)
        .fetch_optional(db)
        .await?)
    }

    pub(super) async fn latest(db: &mut SqliteConnection) -> Result<HashMap<i64, Self>> {
        // Probe the running and history indexes for each current task. A newer
        // skipped occurrence must not hide an active process in the UI.
        let rows = sqlx::query_as::<_, Self>(&format!(
            "SELECT {FIELDS} FROM history.task_run WHERE id IN (
                SELECT COALESCE(
                    (SELECT id FROM history.task_run
                     WHERE task_id=t.id AND task_key=t.task_key AND status='running'),
                    (SELECT MAX(id) FROM history.task_run WHERE task_id=t.id AND task_key=t.task_key))
                FROM main.task t WHERE t.definition IS NOT NULL)"
        ))
        .fetch_all(db)
        .await?;
        Ok(rows.into_iter().map(|r| (r.task_id, r)).collect())
    }

    pub(super) async fn last(db: &mut SqliteConnection, id: i64) -> Result<Option<Self>> {
        Ok(sqlx::query_as(&format!(
            "SELECT {FIELDS} FROM {VISIBLE_RUNS} WHERE task_id=? ORDER BY (status='running') DESC, id DESC LIMIT 1"
        ))
        .bind(id)
        .fetch_optional(db)
        .await?)
    }

    pub(super) async fn active(db: &mut SqliteConnection, id: i64) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM history.task_run WHERE task_id=? AND status='running')",
        )
        .bind(id)
        .fetch_one(db)
        .await?)
    }
}

impl Tasks {
    // A lost response can outlive the run itself. Read the original request
    // from local history even if the task has since been edited.
    pub(crate) async fn manual_result(&self, task_id: i64, key: &str) -> Result<Option<Run>> {
        super::validate_key(Some(key))?;
        Ok(sqlx::query_as(&format!(
            "SELECT {FIELDS} FROM {VISIBLE_RUNS}
             WHERE task_id=? AND request_id=? AND trigger='manual'"
        ))
        .bind(task_id)
        .bind(key)
        .fetch_optional(&self.db)
        .await?)
    }

    pub(crate) async fn history(&self, task: Option<i64>) -> Result<Vec<Run>> {
        let rows =
            match task {
                Some(id) => sqlx::query_as(&format!(
                    "SELECT {FIELDS} FROM {VISIBLE_RUNS} WHERE task_id=? ORDER BY id DESC LIMIT ?"
                ))
                .bind(id)
                .bind(PER_TASK)
                .fetch_all(&self.db)
                .await?,
                None => {
                    sqlx::query_as(&format!(
                        "SELECT {FIELDS} FROM {VISIBLE_RUNS} ORDER BY id DESC LIMIT 30"
                    ))
                    .fetch_all(&self.db)
                    .await?
                }
            };
        Ok(rows)
    }

    pub(crate) async fn run(&self, id: i64) -> Result<Run> {
        sqlx::query_as(&format!("SELECT * FROM {VISIBLE_RUNS} WHERE id=?"))
            .bind(id)
            .fetch_optional(&self.db)
            .await?
            .ok_or(Error::Missing)
    }

    // A launch timeout can race a successful exec. Only the owner of an
    // unclaimed snapshot can publish a startup failure.
    pub(super) async fn finish(&self, id: i64, elapsed: i64, result: &Outcome) -> Result<()> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        let pending = sqlx::query("DELETE FROM history.task_worker WHERE run_id=?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if pending.rows_affected() == 1 {
            sqlx::query("UPDATE history.task_run SET status=?, exit_code=?, duration_ms=?, output=? WHERE id=? AND status='running'")
                .bind(&result.status).bind(result.exit_code).bind(elapsed).bind(&result.output).bind(id)
                .execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
