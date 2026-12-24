use std::time::Instant;

use super::{Result, Run, Tasks};
use crate::{cli::lock::Busy, reboot::request};

impl Tasks {
    // The claim is already durable and HANDOFF excludes worker recovery.
    // Reboot requests remain in the panel process. Only scripts and backups
    // are handed off to independent workers.
    pub(super) async fn run_reboot(
        &self,
        id: i64,
        request: anyhow::Result<request::Request>,
    ) -> Result<Run> {
        let started = Instant::now();
        let (status, output) = match request::execute(request).await {
            Ok(()) => ("success", "系统已受理重启请求"),
            Err(error) if error.is::<Busy>() => ("skipped", "系统忙, 已跳过本次重启"),
            Err(error) => {
                tracing::warn!(id, ?error, "Task reboot request failed");
                ("failed", "重启请求失败, 请检查 Pug 日志")
            }
        };
        Ok(sqlx::query_as(
            "UPDATE history.task_run SET status=?, output=?, duration_ms=?
             WHERE id=? AND status='running' RETURNING *",
        )
        .bind(status)
        .bind(output)
        .bind(started.elapsed().as_millis() as i64)
        .bind(id)
        .fetch_one(&self.db)
        .await?)
    }
}
