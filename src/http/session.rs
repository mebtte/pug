use std::net::{IpAddr, SocketAddr};

use axum::{
    Json,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{HeaderMap, Method, StatusCode, request::Parts},
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, App, security};
use crate::audit::{
    Actor,
    Category::Auth,
    Outcome::{Failure, Success},
};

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
    pub(super) actor: Actor,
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
        // Task polling, session probes and status reconnects can run in an idle tab.
        let username = match (&parts.method, parts.uri.path()) {
            (
                &Method::GET,
                "/session" | "/logs" | "/status" | "/status/traffic" | "/tasks" | "/tasks/runs"
                | "/network" | "/network/wifi" | "/network/history" | "/update/status",
            )
            | (&Method::POST, "/tasks/preview") => state.db.session(&token).await?,
            _ => state.db.renew_session(&token).await?,
        }
        .ok_or(UNAUTHORIZED)?;
        let ip = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|peer| security::client(peer.ip(), &parts.headers, &state.trusted).0);
        Ok(Self {
            token,
            actor: Actor { name: username, ip },
        })
    }
}

#[derive(Deserialize)]
pub struct Login {
    username: String,
    password: String,
}

pub(super) async fn check_attempt(state: &App, ip: IpAddr) -> Result<(), ApiError> {
    match state.limit.check(ip) {
        security::Attempt::Allowed => return Ok(()),
        security::Attempt::FirstBlocked => {
            Actor {
                name: "系统".into(),
                ip: Some(ip),
            }
            .record(
                state.db.pool(),
                Auth,
                Failure,
                "触发登录限制",
                "密码验证尝试过多",
            )
            .await;
        }
        security::Attempt::Blocked => {}
    }
    Err(ApiError(
        StatusCode::TOO_MANY_REQUESTS,
        "登录尝试过多, 请稍后重试",
    ))
}

pub async fn login(
    State(state): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(login): Json<Login>,
) -> Result<(CookieJar, Json<Value>), ApiError> {
    let (ip, tls) = security::client(peer.ip(), &headers, &state.trusted);
    check_attempt(&state, ip).await?;
    // Only attribute a login to a verified account. A failed attempt can
    // contain accidentally pasted secrets even in the username field.
    let Some(token) = state.db.login(&login.username, login.password).await? else {
        Actor {
            name: "未登录".into(),
            ip: Some(ip),
        }
        .record(state.db.pool(), Auth, Failure, "登录", "用户名或密码错误")
        .await;
        return Err(ApiError(StatusCode::UNAUTHORIZED, "用户名或密码错误"));
    };
    let actor = Actor {
        name: login.username,
        ip: Some(ip),
    };
    actor
        .record(state.db.pool(), Auth, Success, "登录", "登录管理面板")
        .await;
    state.limit.clear(ip);
    if let Some(old) = jar.get(&state.cookie_name) {
        state.db.logout(old.value()).await?;
    }
    let cookie = Cookie::build((state.cookie_name.clone(), token))
        .http_only(true)
        .same_site(SameSite::Strict)
        .secure(tls)
        .path(state.base_path.as_str().to_owned());
    Ok((jar.add(cookie), Json(json!({"username":actor.name}))))
}

pub async fn current(session: Session) -> Json<Value> {
    Json(json!({"username":session.actor.name}))
}

pub async fn logout(
    State(state): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), ApiError> {
    if let Some(old) = jar.get(&state.cookie_name) {
        let user = state.db.session(old.value()).await?;
        state.db.logout(old.value()).await?;
        if let Some(name) = user {
            let (ip, _) = security::client(peer.ip(), &headers, &state.trusted);
            Actor { name, ip: Some(ip) }
                .record(state.db.pool(), Auth, Success, "退出登录", "结束当前会话")
                .await;
        }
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
