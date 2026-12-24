//! A missing panel process says nothing about a worker or its script.
//! Reconcile only after checking both units in a single systemd snapshot.
use std::{future::Future, time::Duration};

use tokio::sync::RwLock;

use super::{Result, Tasks, units::ActiveUnits};

// The scheduler and HTTP router have separate Tasks handles in the same
// server. Exclude the interval from committing a claim to handing it to PID 1.
pub(super) static HANDOFF: RwLock<()> = RwLock::const_new(());

impl Tasks {
    pub(super) async fn start_recovery(&self) {
        self.check_workers().await;
        let tasks = self.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                tasks.check_workers().await;
                // A restored marker can outlive a worker. Retry once that
                // worker has published its outcome or been reconciled.
                if let Err(error) = super::deletion::resume(&tasks.db).await {
                    tracing::warn!(?error, "Cannot check pending task deletions");
                }
            }
        });
    }

    async fn check_workers(&self) {
        if let Err(error) = self.reconcile(ActiveUnits::read).await {
            tracing::warn!(
                ?error,
                "Cannot verify task workers, retaining running status"
            );
        }
    }

    pub(super) async fn reconcile<F>(&self, read: impl FnOnce() -> F) -> Result<()>
    where
        F: Future<Output = anyhow::Result<ActiveUnits>>,
    {
        let candidates: Vec<(i64, i64, bool)> = {
            let _guard = HANDOFF.write().await;
            sqlx::query_as(
                "SELECT r.id, r.task_id, w.run_id IS NOT NULL FROM history.task_run r
                 LEFT JOIN history.task_worker w ON w.run_id=r.id WHERE r.status='running'",
            )
            .fetch_all(&self.db)
            .await?
        };
        if candidates.is_empty() {
            return Ok(());
        }
        // Keep systemd I/O outside SQLite transactions. A worker may claim
        // the snapshot or publish its final result while this probe is in flight.
        let units = read().await?;
        for (run, task, pending) in candidates {
            if units.running(run, task) {
                continue;
            }
            let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
            let updated = sqlx::query(
                "UPDATE history.task_run SET status='interrupted', output='任务已中断, 执行结果未知'
                 WHERE id=? AND status='running'
                   AND EXISTS(SELECT 1 FROM history.task_worker WHERE run_id=?)=?",
            )
            .bind(run)
            .bind(run)
            .bind(pending)
            .execute(&mut *tx)
            .await?;
            if updated.rows_affected() == 1 && pending {
                sqlx::query("DELETE FROM history.task_worker WHERE run_id=?")
                    .bind(run)
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
        }
        Ok(())
    }
}
