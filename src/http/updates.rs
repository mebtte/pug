use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, App, Session, update};
use crate::{
    VERSION,
    audit::{Category::System, Outcome},
    cli,
    update::web::Job,
};

fn enabled() -> Result<(), ApiError> {
    if !update::ENABLED {
        return Err(ApiError(StatusCode::FORBIDDEN, "开发版已停用在线更新"));
    }
    Ok(())
}

pub(super) async fn check(_: Session, State(state): State<App>) -> Response {
    if let Err(error) = enabled() {
        return error.into_response();
    }
    match update::check(&state.client).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => failure(error),
    }
}

pub(super) async fn status(_: Session) -> Result<Json<Value>, ApiError> {
    enabled()?;
    Ok(Json(json!({ "current": VERSION, "job": Job::status()? })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Confirmation {
    id: String,
    version: String,
    confirm: bool,
}

impl Confirmation {
    fn job(&self) -> Result<Job, ApiError> {
        if !self.confirm {
            return Err(ApiError(StatusCode::UNPROCESSABLE_ENTITY, "请确认升级 Pug"));
        }
        Job::new(&self.id, &self.version).map_err(|_| {
            ApiError(
                StatusCode::UNPROCESSABLE_ENTITY,
                "升级请求无效, 请重新检查更新",
            )
        })
    }
}

pub(super) async fn install(
    session: Session,
    State(app): State<App>,
    Json(input): Json<Confirmation>,
) -> Result<(StatusCode, Json<Job>), ApiError> {
    enabled()?;
    let job = input.job()?;
    if cli::legacy_active()? {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "请先在主机运行 sudo pug install 完成迁移",
        ));
    }
    // Keep the authenticated audit entry and the handoff together even if
    // the connection is dropped. The independent worker logs the outcome.
    tokio::spawn(async move {
        session
            .actor
            .record(
                app.db.pool(),
                System,
                Outcome::Info,
                "请求在线升级",
                &format!("Pug {VERSION} -> {}", input.version),
            )
            .await;
        if let Err(error) = job.launch().await {
            let failure = launch_error(error);
            session
                .actor
                .record(
                    app.db.pool(),
                    System,
                    Outcome::Failure,
                    "启动在线升级",
                    failure.1,
                )
                .await;
            return Err(failure);
        }
        Ok((StatusCode::ACCEPTED, Json(job)))
    })
    .await
    .map_err(anyhow::Error::from)?
}

fn launch_error(error: anyhow::Error) -> ApiError {
    if error.is::<cli::lock::Busy>() {
        return ApiError(StatusCode::LOCKED, "已有升级或其他维护操作, 请稍后重试");
    }
    tracing::warn!(?error, "Update worker handoff failed");
    if error.is::<tokio::time::error::Elapsed>() {
        return ApiError(
            StatusCode::GATEWAY_TIMEOUT,
            "等待升级任务启动超时, 请核对升级状态",
        );
    }
    ApiError(
        StatusCode::INTERNAL_SERVER_ERROR,
        "启动升级失败, 请检查 Pug 服务日志",
    )
}

fn failure(error: anyhow::Error) -> Response {
    tracing::warn!(%error, "Update check failed");
    if error.is::<update::NoRelease>() {
        ApiError(StatusCode::NOT_FOUND, "当前仓库还没有公开的正式版本")
    } else {
        ApiError(
            StatusCode::BAD_GATEWAY,
            "检查更新失败, 请检查网络或代理设置",
        )
    }
    .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_confirmed_target_can_reach_the_worker() {
        let mut input = Confirmation {
            id: "a".repeat(32),
            confirm: false,
            version: "18446744073709551615.0.0".into(),
        };
        assert_eq!(input.job().unwrap_err().0, StatusCode::UNPROCESSABLE_ENTITY);
        input.confirm = true;
        assert!(input.job().is_ok());
        input.version = VERSION.into();
        assert_eq!(input.job().unwrap_err().0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(launch_error(cli::lock::Busy.into()).0, StatusCode::LOCKED);
        let failure = launch_error(anyhow::anyhow!("secret"));
        assert_eq!(failure.0, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!failure.1.contains("secret"));
    }

    #[test]
    fn missing_release_and_upstream_failures_have_different_status_codes() {
        assert_eq!(
            failure(anyhow::anyhow!("unreachable")).status(),
            StatusCode::BAD_GATEWAY
        );
        assert_eq!(
            failure(update::NoRelease.into()).status(),
            StatusCode::NOT_FOUND
        );
    }
}
