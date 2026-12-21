use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, Session};
use crate::{reboot, system};

pub async fn get(_: Session) -> Result<Json<reboot::Schedule>, ApiError> {
    Ok(Json(reboot::read().await?))
}

pub async fn history(_: Session) -> Result<Json<Value>, ApiError> {
    let records = reboot::history::read().await?;
    Ok(Json(
        json!({"records":records,"timezone":system::local_timezone()}),
    ))
}

#[derive(Deserialize)]
pub struct Change {
    revision: Option<String>,
    plans: Vec<reboot::Plan>,
}

pub async fn save(_: Session, Json(input): Json<Change>) -> Response {
    let Some(base) = input.revision.filter(|s| !s.is_empty()) else {
        return ApiError(StatusCode::PRECONDITION_REQUIRED, "请先读取当前重启计划").into_response();
    };
    match reboot::save(base, input.plans).await {
        Ok(saved) => Json(saved).into_response(),
        Err(err) => {
            if let Some(reboot::Conflict(current)) = err.downcast_ref::<reboot::Conflict>() {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"error":"重启计划或时区已更改, 请核对最新值","current":current})),
                )
                    .into_response();
            }
            if err.is::<reboot::Invalid>() {
                return ApiError(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "请检查星期, 时间及重复的重启计划",
                )
                .into_response();
            }
            tracing::warn!(error=?err,"Could not save reboot schedule");
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "保存重启计划失败, 请检查 Pug 日志",
            )
            .into_response()
        }
    }
}
