use sqlx::types::Json;
use std::time::Duration;

use super::{
    Action, Error, Plan, Result, Run, Tasks, claim::Trigger, recovery::HANDOFF, runner, schedule,
    store::revision, validate_key, worker,
};
use crate::system;

pub(crate) enum Manual {
    Worker(Option<String>),
    Reboot(String),
}

impl Tasks {
    pub(crate) async fn start(&self) {
        self.start_recovery().await;
        let tasks = self.clone();
        tokio::spawn(async move {
            // Re-anchor each tick to the host wall clock. After a suspension
            // only consider the current minute, never backfill missed slots.
            loop {
                let wait = 60 - system::unix_time() % 60;
                tokio::time::sleep(Duration::from_secs(wait)).await;
                if let Err(err) = tasks.tick().await {
                    tracing::error!(?err, "Task scheduling failed");
                }
            }
        });
    }

    pub(super) async fn tick(&self) -> Result<()> {
        self.tick_at(system::unix_time() as i64).await
    }

    pub(super) async fn tick_at(&self, now: i64) -> Result<()> {
        let zone = system::local_timezone();
        // Only scheduled tasks need a minute check. Manual runs read the saved
        // definition directly, including after a restore with no plans field.
        let rows = sqlx::query_as::<_, (i64, String, i64, Json<Vec<Plan>>, Option<Action>)>(
            "SELECT id,task_key,version,json_extract(definition,'$.plans'),
                    json_extract(definition,'$.action') FROM task
             WHERE definition IS NOT NULL AND json_array_length(definition,'$.plans') > 0",
        )
        .fetch_all(&self.db)
        .await?;
        for (id, key, version, plans, action) in rows {
            match schedule::due(&plans, &zone, now) {
                Ok(true) => {
                    let base = revision(&key, version, &zone);
                    let trigger = Trigger::Scheduled(now, action);
                    if let Err(err) = self.dispatch(id, &base, trigger).await {
                        tracing::warn!(id, ?err, "Scheduled task could not start");
                    }
                }
                Ok(false) => (),
                Err(err) => tracing::error!(id, ?err, "Invalid stored schedule"),
            }
        }
        Ok(())
    }

    pub(crate) async fn manual(
        &self,
        token: String,
        id: i64,
        base: String,
        request: Manual,
    ) -> Result<Run> {
        let tasks = self.clone();
        // Finish recording the result even if the POST disconnects during reboot.
        tokio::spawn(async move {
            let trigger = match &request {
                Manual::Worker(key) => {
                    validate_key(key.as_deref())?;
                    Trigger::Manual(&token, key.as_deref())
                }
                Manual::Reboot(key) => {
                    validate_key(Some(key))?;
                    Trigger::Reboot(&token, key)
                }
            };
            tasks
                .dispatch(id, &base, trigger)
                .await?
                .ok_or(Error::Conflict)
        })
        .await
        .map_err(anyhow::Error::from)?
    }

    async fn dispatch(&self, id: i64, base: &str, trigger: Trigger<'_>) -> Result<Option<Run>> {
        let scheduled = matches!(trigger, Trigger::Scheduled(..));
        let reboot = matches!(
            trigger,
            Trigger::Reboot(..) | Trigger::Scheduled(_, Some(Action::Reboot))
        )
        .then(|| (self.reboot)());
        let handoff = HANDOFF.read().await;
        let Some((run, launch)) = self.claim(id, base, trigger).await? else {
            return Ok(None);
        };
        if !launch {
            return Ok(Some(run));
        }
        if scheduled {
            // A slow systemd start must not consume the minute allocated
            // to claiming the remaining schedules. Keep the handoff guarded.
            let tasks = self.clone();
            let run_id = run.id;
            tokio::spawn(async move {
                let _guard = handoff;
                let result = match reboot {
                    Some(request) => tasks.run_reboot(run_id, request).await.map(drop),
                    None => tasks.launch(run_id).await,
                };
                if let Err(error) = result {
                    tracing::error!(run_id, ?error, "Cannot record scheduled task result");
                }
            });
        } else if let Some(request) = reboot {
            return self.run_reboot(run.id, request).await.map(Some);
        } else {
            self.launch(run.id).await?;
        }
        Ok(Some(run))
    }

    async fn launch(&self, run_id: i64) -> Result<()> {
        if let Err(error) = worker::launch(run_id).await {
            let failure = runner::Outcome {
                status: "failed".into(),
                exit_code: None,
                output: format!("{error:#}"),
            };
            self.finish(run_id, 0, &failure).await?;
        }
        Ok(())
    }
}
