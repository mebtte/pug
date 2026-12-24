use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, App, Session};
use crate::{
    system,
    tasks::{Error, Run, Task, schedule::Plan},
};

mod changes;
mod directories;
use changes::{create, delete, reboot, run, update};

pub(super) fn routes() -> Router<App> {
    // Scope the larger body allowance to scripts. JSON escapes can expand
    // each input byte, so enforce actual script and plan lengths separately.
    Router::new()
        .route("/tasks", get(list).post(create))
        .route("/tasks/{id}", get(one).put(update))
        .route("/tasks/preview", post(preview))
        .layer(DefaultBodyLimit::max(512 * 1024))
        .merge(
            Router::new()
                .route("/tasks/backup-directories", post(directories::list))
                .route("/tasks/{id}/run", get(run_result).post(run))
                .route("/tasks/{id}/reboot", post(reboot))
                .route("/tasks/{id}/delete", post(delete))
                .route("/tasks/runs", get(history))
                .route("/tasks/runs/{id}", get(output))
                .layer(DefaultBodyLimit::max(8192)),
        )
}

impl From<Error> for ApiError {
    fn from(error: Error) -> Self {
        match error {
            Error::Expired => super::session::UNAUTHORIZED,
            Error::Missing => Self(StatusCode::NOT_FOUND, "任务或运行记录已删除"),
            Error::Invalid(reason) => Self(StatusCode::UNPROCESSABLE_ENTITY, reason),
            Error::Conflict => Self(StatusCode::CONFLICT, "任务或主机时区已更改, 请核对最新值"),
            Error::Busy => Self(StatusCode::CONFLICT, "任务正在运行, 请在结束后重试"),
            other => Self::from(anyhow::Error::from(other)),
        }
    }
}

async fn list(_: Session, State(app): State<App>) -> Result<Json<Value>, ApiError> {
    let timezone = system::local_timezone();
    let time = system::unix_time() as i64;
    let tasks = app.tasks.list(&timezone, time).await?;
    Ok(Json(
        json!({"time":time,"timezone":timezone,"tasks":tasks,"users":app.tasks.users()}),
    ))
}

async fn one(
    _: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
) -> Result<Json<Task>, ApiError> {
    Ok(Json(app.tasks.get(id).await?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preview {
    #[serde(default)]
    plans: Vec<Plan>,
}

async fn preview(_: Session, Json(input): Json<Preview>) -> Result<Json<Value>, ApiError> {
    let timezone = system::local_timezone();
    let time = system::unix_time() as i64;
    let next = crate::tasks::preview(&input.plans, &timezone, time)?;
    Ok(Json(json!({"time":time,"timezone":timezone,"next":next})))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RunQuery {
    request_id: String,
}

async fn run_result(
    _: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(query): Query<RunQuery>,
) -> Result<Json<Run>, ApiError> {
    app.tasks
        .manual_result(id, &query.request_id)
        .await?
        .map(Json)
        .ok_or(ApiError(StatusCode::NOT_FOUND, "未找到本次运行记录"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct History {
    task_id: Option<i64>,
    before: Option<i64>,
    limit: Option<i64>,
}

async fn history(
    _: Session,
    State(app): State<App>,
    Query(query): Query<History>,
) -> Result<Json<Vec<Run>>, ApiError> {
    let rows = match (query.task_id, query.before, query.limit) {
        (task, None, None) => app.tasks.history(task).await?,
        (Some(id), before, limit) => app.tasks.task_history(id, before, limit).await?,
        _ => return Err(Error::Invalid("请指定要查看运行日志的任务").into()),
    };
    Ok(Json(rows))
}

async fn output(
    _: Session,
    State(app): State<App>,
    Path(id): Path<i64>,
) -> Result<Json<Run>, ApiError> {
    Ok(Json(app.tasks.run(id).await?))
}
