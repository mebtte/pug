use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, StatusCode},
};
use axum_extra::extract::cookie::CookieJar;
use serde::Deserialize;

use super::{ApiError, App, Session, security, session};
use crate::audit::{
    Category::Auth,
    Outcome::{Failure, Success},
};
use crate::auth::{ChangeResult, validate_password, validate_username};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    current_password: String,
    username: Option<String>,
    new_password: Option<String>,
}

pub async fn save(
    session: Session,
    State(state): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(input): Json<Change>,
) -> Result<(CookieJar, StatusCode), ApiError> {
    let username = input
        .username
        .as_deref()
        .filter(|u| *u != session.actor.name);
    let password = input.new_password;
    if username.is_none() && password.is_none() {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "请修改用户名或密码",
        ));
    }
    if username.is_some_and(|u| validate_username(u).is_err()) {
        return Err(ApiError(
            StatusCode::UNPROCESSABLE_ENTITY,
            "用户名限 1-64 位英文字母, 数字, 点, 下划线或短横线",
        ));
    }
    if let Some(new_password) = &password {
        validate_password(new_password).map_err(|_| {
            ApiError(
                StatusCode::UNPROCESSABLE_ENTITY,
                "新密码至少 12 个字符, 最多 1024 字节",
            )
        })?;
        if *new_password == input.current_password {
            return Err(ApiError(
                StatusCode::UNPROCESSABLE_ENTITY,
                "请使用与当前密码不同的新密码",
            ));
        }
    }

    // Password checks share the login attempt limit, including behind trusted proxies.
    let (ip, _) = security::client(peer.ip(), &headers, &state.trusted);
    session::check_attempt(&state, ip).await?;
    let action = match (username.is_some(), password.is_some()) {
        (true, true) => "修改用户名和密码",
        (true, false) => "修改用户名",
        _ => "修改密码",
    };
    let result = match state
        .db
        .change(&session.token, input.current_password, username, password)
        .await?
    {
        ChangeResult::WrongPassword => Err(ApiError(StatusCode::FORBIDDEN, "当前密码错误")),
        ChangeResult::Expired => Err(session::UNAUTHORIZED),
        ChangeResult::Saved => {
            state.limit.clear(ip);
            Ok(session::clear_cookie(&state, jar))
        }
    };
    let (outcome, detail) = match &result {
        Ok(_) => (
            Success,
            match username {
                Some(name) => format!("新用户名 {name}, 已注销所有会话"),
                None => "已注销所有会话".to_owned(),
            },
        ),
        Err(err) => (Failure, err.1.to_owned()),
    };
    session
        .actor
        .record(state.db.pool(), Auth, outcome, action, &detail)
        .await;
    result
}
