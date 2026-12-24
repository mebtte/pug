use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;

use super::{ApiError, App, Session};
use crate::{
    audit::{Actor, Category, Outcome},
    tasks::{Definition, Error, Manual, Run, Task},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Save {
    task: Definition,
    timezone: String,
    request_id: Option<String>,
    revision: Option<String>,
}

fn revision(value: Option<String>) -> Result<String, ApiError> {
    value.filter(|s| !s.is_empty()).ok_or(ApiError(
        StatusCode::PRECONDITION_REQUIRED,
        "请先读取当前任务",
    ))
}

// Successful actions are recorded in the transaction that accepts the
// operation. Rejections use only the public error and numeric task ID.
async fn checked<T>(
    app: &App,
    actor: &Actor,
    action: &'static str,
    id: Option<i64>,
    result: Result<T, Error>,
) -> Result<T, ApiError> {
    let error = match result {
        Ok(value) => return Ok(value),
        Err(error) => ApiError::from(error),
    };
    let detail = match id {
        Some(id) => format!("任务 #{id}, {}", error.1),
        None => error.1.to_owned(),
    };
    actor
        .record(
            app.db.pool(),
            Category::Tasks,
            Outcome::Failure,
            action,
            &detail,
        )
        .await;
    Err(error)
}

pub(super) async fn create(
    session: Session,
    State(app): State<App>,
    Json(body): Json<Save>,
) -> Result<Json<Task>, ApiError> {
    let saved = if body.revision.is_some() {
        Err(Error::Conflict)
    } else {
        app.tasks
            .with_ip(session.actor.ip)
            .save(
                &session.token,
                None,
                body.task,
                &body.timezone,
                body.request_id.as_deref(),
            )
            .await
    };
    checked(&app, &session.actor, "创建任务", None, saved)
        .await
        .map(Json)
}

pub(super) async fn update(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Save>,
) -> Result<Json<Task>, ApiError> {
    let base = revision(body.revision)?;
    let saved = app
        .tasks
        .with_ip(session.actor.ip)
        .save(
            &session.token,
            Some((id, &base)),
            body.task,
            &body.timezone,
            None,
        )
        .await;
    checked(&app, &session.actor, "修改任务", Some(id), saved)
        .await
        .map(Json)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Action {
    revision: Option<String>,
    request_id: Option<String>,
}

pub(super) async fn delete(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Action>,
) -> Result<StatusCode, ApiError> {
    let deleted = app
        .tasks
        .with_ip(session.actor.ip)
        .delete(&session.token, id, &revision(body.revision)?)
        .await;
    checked(&app, &session.actor, "删除任务", Some(id), deleted).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn run(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Action>,
) -> Result<Json<Run>, ApiError> {
    let run = app
        .tasks
        .with_ip(session.actor.ip)
        .manual(
            session.token,
            id,
            revision(body.revision)?,
            Manual::Worker(body.request_id),
        )
        .await;
    checked(&app, &session.actor, "手动运行任务", Some(id), run)
        .await
        .map(Json)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reboot {
    revision: Option<String>,
    request_id: String,
    confirm: bool,
}

pub(super) async fn reboot(
    session: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Json(body): Json<Reboot>,
) -> Result<Json<Run>, ApiError> {
    super::super::reboot::confirm(body.confirm)?;
    let run = app
        .tasks
        .with_ip(session.actor.ip)
        .manual(
            session.token,
            id,
            revision(body.revision)?,
            Manual::Reboot(body.request_id),
        )
        .await;
    checked(&app, &session.actor, "手动触发重启", Some(id), run)
        .await
        .map(Json)
}
