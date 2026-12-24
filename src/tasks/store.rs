use serde::Serialize;
use sqlx::{FromRow, SqliteConnection, types::Json};

use super::{Action, Definition, Error, Result, Run, Tasks, schedule, validate_key};
use crate::{
    audit::{Category, Outcome},
    system,
};

#[derive(FromRow)]
pub(super) struct Record {
    pub id: i64,
    pub task_key: String,
    pub version: i64,
    pub saved_minute: i64,
    #[sqlx(json)]
    pub definition: Definition,
}

#[derive(Serialize)]
pub(crate) struct Task {
    pub id: i64,
    pub revision: String,
    pub timezone: String,
    #[serde(flatten)]
    pub task: Definition,
    pub next: Vec<i64>,
    pub last: Option<Run>,
}

impl Record {
    pub async fn read(db: &mut SqliteConnection, id: i64) -> Result<Self> {
        sqlx::query_as("SELECT * FROM task WHERE id=? AND definition IS NOT NULL")
            .bind(id)
            .fetch_optional(db)
            .await?
            .ok_or(Error::Missing)
    }

    // A change of timezone changes the meaning of every wall-clock plan.
    pub fn revision(&self, timezone: &str) -> String {
        revision(&self.task_key, self.version, timezone)
    }

    pub fn check(&self, base: &str, zone: &str) -> Result<()> {
        if self.revision(zone) != base {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    fn view(self, zone: &str, time: i64, last: Option<Run>) -> Result<Task> {
        Ok(Task {
            id: self.id,
            revision: self.revision(zone),
            timezone: zone.to_owned(),
            next: schedule::next(&self.definition.plans, zone, time)?,
            task: self.definition,
            last,
        })
    }
}

impl Tasks {
    pub(crate) async fn list(&self, zone: &str, time: i64) -> Result<Vec<Task>> {
        // Omit script bytes from the polling response and fetch all last results at once.
        let mut tx = self.db.begin().await?;
        let records = sqlx::query_as::<_, Record>(
            "SELECT id,task_key,version,saved_minute,json_set(definition,'$.code','') AS definition
             FROM task WHERE definition IS NOT NULL ORDER BY id DESC",
        )
        .fetch_all(&mut *tx)
        .await?;
        let mut last = Run::latest(&mut tx).await?;
        tx.commit().await?;
        records
            .into_iter()
            .map(|r| {
                let run = last.remove(&r.id);
                r.view(zone, time, run)
            })
            .collect()
    }

    pub(crate) async fn get(&self, id: i64) -> Result<Task> {
        let mut tx = self.db.begin().await?;
        let record = Record::read(&mut tx, id).await?;
        let last = Run::last(&mut tx, id).await?;
        tx.commit().await?;
        record.view(&system::local_timezone(), system::unix_time() as i64, last)
    }

    pub(crate) async fn save(
        &self,
        token: &str,
        target: Option<(i64, &str)>,
        mut task: Definition,
        timezone: &str,
        key: Option<&str>,
    ) -> Result<Task> {
        task.name = task.name.trim().to_owned();
        if task.action == Some(Action::Backup) {
            // Persist the final basename so retries, edits and the worker
            // snapshot all refer to the same archive.
            task.filename =
                crate::backup::normalize_filename(&task.filename).map_err(Error::Invalid)?;
        }
        self.validate(&task)?;
        validate_key(key)?;
        let destination = if task.action == Some(Action::Backup) {
            // A mounted destination may be slow. Probe it before taking locks.
            let directory = task.directory.clone();
            tokio::task::spawn_blocking(move || crate::backup::validate_directory(&directory))
                .await
                .map_err(anyhow::Error::from)?
                .map_err(Error::Invalid)
        } else {
            Ok(())
        };
        let _guard = system::SETTINGS_LOCK.read().await;
        if timezone != system::local_timezone() {
            return Err(Error::Conflict);
        }
        let (mut tx, actor) = self.write(token).await?;
        let (saved, event) = if let Some((id, base)) = target {
            let row = Record::read(&mut tx, id).await?;
            row.check(base, timezone)?;
            // The user's confirmation and existing history refer to this task type.
            if row.definition.action != task.action {
                return Err(Error::Invalid("请为其他任务类型新建任务"));
            }
            // A restored schedule can be disabled before its mount returns.
            if row.definition.directory != task.directory {
                destination?;
            }
            let saved = sqlx::query_as::<_, Record>(
                "UPDATE task SET definition=?, version=version+1, saved_minute=unixepoch()/60
                 WHERE id=? RETURNING *",
            )
            .bind(Json(&task))
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
            (saved, Some(("修改任务", task.changes(id, &row.definition))))
        } else {
            destination?;
            // A lost response can safely be retried with the same creation key.
            let inserted = sqlx::query_as::<_, Record>(
                "INSERT INTO task (definition,request_id) VALUES (?,?)
                 ON CONFLICT(request_id) DO NOTHING RETURNING *",
            )
            .bind(Json(&task))
            .bind(key)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(row) = inserted {
                let detail = task.summary(row.id);
                (row, Some(("创建任务", detail)))
            } else {
                // A retry returns the existing view with its original audit event.
                let row = sqlx::query_as::<_, Record>("SELECT * FROM task WHERE request_id=?")
                    .bind(key)
                    .fetch_one(&mut *tx)
                    .await?;
                if row.definition != task {
                    return Err(Error::Conflict);
                }
                (row, None)
            }
        };
        let last = Run::last(&mut tx, saved.id).await?;
        let view = saved.view(timezone, system::unix_time() as i64, last)?;
        if view.next.is_empty() && view.task.plans.iter().any(|p| p.enabled) {
            return Err(Error::Invalid("当前时区暂无可用的运行时间, 请调整计划"));
        }
        if let Some((action, detail)) = event {
            actor
                .write(&mut tx, Category::Tasks, Outcome::Success, action, &detail)
                .await?;
        }
        tx.commit().await?;
        Ok(view)
    }
}

pub(super) fn revision(task_key: &str, version: i64, zone: &str) -> String {
    format!("{task_key}-{version}-{zone}")
}

// Disable schedules on uninstall while retaining the scripts for review.
pub(crate) async fn disarm(db: &sqlx::SqlitePool) -> anyhow::Result<()> {
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    for mut row in sqlx::query_as::<_, Record>("SELECT * FROM task WHERE definition IS NOT NULL")
        .fetch_all(&mut *tx)
        .await?
    {
        if row.definition.plans.iter().any(|p| p.enabled) {
            for plan in &mut row.definition.plans {
                plan.enabled = false;
            }
            sqlx::query("UPDATE task SET definition=?, version=version+1 WHERE id=?")
                .bind(Json(&row.definition))
                .bind(row.id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}
