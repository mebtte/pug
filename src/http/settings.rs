use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::json;

use super::{ApiError, Session};
use crate::system;

pub async fn get(_: Session) -> Result<Json<system::Settings>, ApiError> {
    Ok(Json(system::read().await?))
}

#[derive(Deserialize)]
pub struct Change {
    hostname: String,
    timezone: String,
    revision: Option<String>,
}

pub async fn save(_: Session, Json(input): Json<Change>) -> Response {
    let Some(base) = input.revision.filter(|s| !s.is_empty()) else {
        return ApiError(StatusCode::PRECONDITION_REQUIRED, "请先读取当前系统设置").into_response();
    };
    match system::apply(&input.hostname, &input.timezone, &base).await {
        Ok(settings) => Json(settings).into_response(),
        Err(err) => {
            // The server returns the snapshot taken while holding the write lock.
            // The client can explicitly rebase just the fields its user edited.
            if let Some(system::Conflict(current)) = err.downcast_ref::<system::Conflict>() {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({
                        "error": "系统设置已更改, 请核对最新值",
                        "current": current
                    })),
                )
                    .into_response();
            }
            tracing::warn!(error=?err,"System change failed");
            ApiError(
                StatusCode::UNPROCESSABLE_ENTITY,
                "系统设置保存失败, 请检查设备名, 时区和系统服务",
            )
            .into_response()
        }
    }
}
