use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};

use super::{ApiError, App, Session};
use crate::{audit, system, tasks};
use std::time::Duration;

pub(super) fn start_cleanup(pool: &sqlx::SqlitePool) {
    let pool = pool.clone();
    tokio::spawn(async move {
        // Keep both host logs bounded even when no tasks or clients are active.
        loop {
            tokio::time::sleep(Duration::from_secs(3600)).await;
            let now = system::unix_time() as i64;
            if let Err(error) = audit::prune(&pool, now).await {
                tracing::warn!(%error, "Cannot prune audit log");
            }
            if let Err(error) = tasks::storage::prune(&pool, now).await {
                tracing::warn!(%error, "Cannot prune task history");
            }
        }
    });
}

pub(super) async fn list(
    _: Session,
    State(app): State<App>,
    Query(filter): Query<audit::Filter>,
) -> Result<Json<audit::Page>, ApiError> {
    filter
        .validate()
        .map_err(|reason| ApiError(StatusCode::BAD_REQUEST, reason))?;
    Ok(Json(
        audit::read(app.db.pool(), &filter, system::unix_time() as i64).await?,
    ))
}
