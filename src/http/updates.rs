use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};

use super::{ApiError, App, Session, update};

pub(super) async fn check(_: Session, State(state): State<App>) -> Response {
    if !update::ENABLED {
        return ApiError(StatusCode::FORBIDDEN, "开发版已停用在线更新").into_response();
    }
    match update::check(&state.client).await {
        Ok(result) => Json(result).into_response(),
        Err(error) => failure(error),
    }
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
