use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};

use super::{ApiError, App, Session};
use crate::{audit, system};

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
