use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{HeaderMap, StatusCode, request::Parts},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, App, security};

pub(super) const UNAUTHORIZED: ApiError = ApiError(StatusCode::UNAUTHORIZED, "请登录");

pub(super) fn cookie_name(base: &str) -> String {
    use sha2::{Digest, Sha256};
    // Browsers also send cookies from parent paths. Keep a previous root login
    // or a second Pug instance from shadowing this installation's session.
    if base == "/" {
        "pug_session".into()
    } else {
        format!("pug_session_{}", hex::encode(&Sha256::digest(base)[..8]))
    }
}

pub struct Session {
    pub token: String,
    pub(super) username: String,
}

impl FromRequestParts<App> for Session {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &App) -> Result<Self, ApiError> {
        let jar = CookieJar::from_headers(&parts.headers);
        let token = jar
            .get(&state.cookie_name)
            .ok_or(UNAUTHORIZED)?
            .value()
            .to_owned();
        // Session probes and status stream reconnects can run in an idle tab.
        let username = match parts.uri.path() {
            "/session" | "/status" => state.db.session(&token).await?,
            _ => state.db.renew_session(&token).await?,
        }
        .ok_or(UNAUTHORIZED)?;
        Ok(Self { token, username })
    }
}

#[derive(Deserialize)]
pub struct Login {
    username: String,
    password: String,
}

pub async fn login(
    State(state): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(login): Json<Login>,
) -> Result<(CookieJar, Json<Value>), ApiError> {
    let (ip, tls) = security::client(peer.ip(), &headers, &state.trusted);
    if !state.limit.allow(ip) {
        return Err(ApiError(
            StatusCode::TOO_MANY_REQUESTS,
            "登录尝试过多, 请稍后重试",
        ));
    }
    let token = state
        .db
        .login(&login.username, login.password)
        .await?
        .ok_or(ApiError(StatusCode::UNAUTHORIZED, "用户名或密码错误"))?;
    state.limit.clear(ip);
    if let Some(old) = jar.get(&state.cookie_name) {
        state.db.logout(old.value()).await?;
    }
    let cookie = Cookie::build((state.cookie_name.clone(), token))
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(tls)
        .path(state.base_path.as_str().to_owned());
    Ok((jar.add(cookie), Json(json!({"username":login.username}))))
}

pub async fn current(session: Session) -> Json<Value> {
    Json(json!({"username":session.username}))
}

pub async fn logout(
    State(state): State<App>,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), ApiError> {
    if let Some(old) = jar.get(&state.cookie_name) {
        state.db.logout(old.value()).await?;
    }
    Ok(clear_cookie(&state, jar))
}

pub(super) fn clear_cookie(state: &App, jar: CookieJar) -> (CookieJar, StatusCode) {
    (
        jar.remove(
            Cookie::build(state.cookie_name.clone()).path(state.base_path.as_str().to_owned()),
        ),
        StatusCode::NO_CONTENT,
    )
}
