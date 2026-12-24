//! Check the worker and its script against one snapshot of the system manager.
use std::{collections::HashSet, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use tokio::{process::Command, time::timeout};

#[derive(Default)]
pub(super) struct ActiveUnits {
    workers: HashSet<i64>,
    tasks: HashSet<i64>,
}

impl ActiveUnits {
    pub(super) async fn read() -> Result<Self> {
        let output = timeout(
            Duration::from_secs(5),
            Command::new("/usr/bin/systemctl")
                .env_clear()
                .env("LC_ALL", "C")
                .env("SYSTEMD_COLORS", "0")
                .args([
                    "list-units",
                    "--all",
                    "--plain",
                    "--no-legend",
                    "--no-pager",
                    "--full",
                    "pug-worker-*.service",
                    "pug-task-*.service",
                ])
                .kill_on_drop(true)
                .output(),
        )
        .await
        .context("Timed out listing task units")?
        .context("Cannot run systemctl")?;
        ensure!(
            output.status.success(),
            "systemctl list-units failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Self::parse(std::str::from_utf8(&output.stdout)?)
    }

    pub(super) fn parse(text: &str) -> Result<Self> {
        let mut units = Self::default();
        for line in text.lines() {
            let mut columns = line.split_ascii_whitespace();
            let Some(unit) = columns.next() else { continue };
            let name = unit.strip_suffix(".service").context("Invalid task unit")?;
            let (ids, id) = if let Some(run) = name.strip_prefix("pug-worker-") {
                (&mut units.workers, run)
            } else if let Some(task) = name.strip_prefix("pug-task-") {
                (&mut units.tasks, task)
            } else {
                bail!("Unexpected task unit {unit}");
            };
            // The two globs can also match unrelated, user-defined services.
            let Ok(id) = id.parse::<i64>() else { continue };
            if id <= 0 {
                continue;
            }

            // UNIT LOAD ACTIVE SUB [JOB] DESCRIPTION. Keep transitional and
            // unfamiliar states busy, including a queued start on a dead unit.
            let active = columns.nth(1).context("Missing unit state")?;
            let sub = columns.next().context("Missing unit substate")?;
            let terminal = matches!((active, sub), ("inactive", "dead") | ("failed", "failed"));
            if !terminal || matches!(columns.next(), Some("start" | "restart" | "try-restart")) {
                ids.insert(id);
            }
        }
        Ok(units)
    }

    pub(super) fn running(&self, run_id: i64, task_id: i64) -> bool {
        self.workers.contains(&run_id) || self.tasks.contains(&task_id)
    }

    pub(super) fn any(&self) -> bool {
        !self.workers.is_empty() || !self.tasks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_process_keeps_its_run_busy() -> Result<()> {
        let units = ActiveUnits::parse(
            "  pug-worker-7.service loaded active running Pug worker 7
               pug-task-14.service  loaded active running Pug task 14",
        )?;
        assert!(units.any());
        assert!(units.running(7, 1));
        assert!(units.running(3, 14));
        assert!(!units.running(14, 7));
        Ok(())
    }

    #[test]
    fn only_settled_units_release_the_run() -> Result<()> {
        assert!(!ActiveUnits::parse("")?.any());
        assert!(!ActiveUnits::parse("pug-task-cleanup.service loaded active running")?.any());
        let finished = ActiveUnits::parse(
            "pug-worker-8.service loaded inactive dead
             pug-task-2.service loaded failed failed",
        )?;
        assert!(!finished.any());
        assert!(!finished.running(8, 2));
        for state in [
            "activating start",
            "deactivating stop",
            "reloading reload",
            "inactive dead start",
            "failed failed restart",
            "unknown unknown",
        ] {
            let units = ActiveUnits::parse(&format!("pug-task-2.service loaded {state}"))?;
            assert!(units.running(8, 2), "{state}");
        }
        Ok(())
    }

    #[test]
    fn malformed_snapshots_fail_closed() {
        for text in [
            "unexpected output",
            "pug-worker-9.service loaded active",
            "pug-task-3.service loaded",
        ] {
            assert!(ActiveUnits::parse(text).is_err());
        }
    }
}
