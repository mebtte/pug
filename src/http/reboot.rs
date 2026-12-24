use axum::{Json, extract::State, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, App, Session};
use crate::{
    audit::{Category::System, Outcome},
    cli::lock::Busy,
    reboot, system,
};

pub async fn history(_: Session) -> Result<Json<Value>, ApiError> {
    let records = reboot::history::read().await?;
    Ok(Json(json!({
        "records": records,
        "timezone": system::local_timezone(),
        "time": system::unix_time(),
        "uptime": sysinfo::System::uptime().ok(),
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    #[serde(default)]
    confirm: bool,
}

pub(super) fn confirm(confirmed: bool) -> Result<(), ApiError> {
    if !confirmed {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "请确认立即重启主机",
        ));
    }
    Ok(())
}

pub async fn now(
    session: Session,
    State(app): State<App>,
    Json(input): Json<Confirmation>,
) -> Result<StatusCode, ApiError> {
    confirm(input.confirm)?;
    let request = (app.tasks.reboot)();
    // A reboot can close the HTTP connection or stop the service before
    // systemd returns. Commit who requested it before handing off the job.
    tokio::spawn(async move {
        if request.is_ok() {
            session
                .actor
                .record(
                    app.db.pool(),
                    System,
                    Outcome::Info,
                    "请求立即重启",
                    "管理员已确认重启主机",
                )
                .await;
        }
        let result = reboot::request::execute(request).await.map_err(|error| {
            if error.is::<Busy>() {
                return ApiError(
                    StatusCode::LOCKED,
                    "系统忙或已有重启请求, 请稍后核对主机状态",
                );
            }
            tracing::warn!(?error, "Immediate reboot failed");
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "立即重启失败, 请检查 Pug 日志",
            )
        });
        let (outcome, detail) = match &result {
            Ok(()) => (Outcome::Success, "系统已受理重启请求"),
            Err(err) => (Outcome::Failure, err.1),
        };
        session
            .actor
            .record(app.db.pool(), System, outcome, "立即重启主机", detail)
            .await;
        result
    })
    .await
    .map_err(anyhow::Error::from)??;
    Ok(StatusCode::NO_CONTENT)
}
