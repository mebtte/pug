use super::{ApiError, Json, Session, StatusCode};
use crate::backup;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    path: String,
}

// The browser selects server directories, never local files. Avoid blocking
// the HTTP runtime while traversing a mounted backup disk.
pub(super) async fn list(
    _: Session,
    Json(input): Json<Request>,
) -> Result<Json<backup::Listing>, ApiError> {
    tokio::task::spawn_blocking(move || backup::list(&input.path))
        .await
        .map_err(anyhow::Error::from)?
        .map(Json)
        .map_err(|reason| ApiError(StatusCode::UNPROCESSABLE_ENTITY, reason))
}
