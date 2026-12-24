use super::{ApiError, App, Session};
use crate::audit::{
    Category::Network,
    Outcome::{Failure, Success},
};
use crate::network::{AccessPoint, Action, Device, History, Overview};
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
};
use serde::Deserialize;

fn invalid(message: &'static str) -> ApiError {
    ApiError(StatusCode::UNPROCESSABLE_ENTITY, message)
}

pub async fn overview(_: Session, State(app): State<App>) -> Result<Json<Overview>, ApiError> {
    Ok(Json(app.network.overview().await?))
}

pub async fn devices(_: Session, State(app): State<App>) -> Result<Json<Vec<Device>>, ApiError> {
    Ok(Json(app.network.devices().await?))
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    name: Option<String>,
    page: Option<u32>,
}

pub async fn history(
    _: Session,
    State(app): State<App>,
    Query(query): Query<HistoryQuery>,
) -> Result<Json<History>, ApiError> {
    Ok(Json(
        app.network
            .history(query.name.as_deref(), query.page.unwrap_or(1))
            .await?,
    ))
}

#[derive(Deserialize)]
pub struct Scan {
    name: String,
}

pub async fn scan(
    _: Session,
    State(app): State<App>,
    Json(input): Json<Scan>,
) -> Result<Json<Vec<AccessPoint>>, ApiError> {
    Ok(Json(app.network.scan(&input.name).await.map_err(invalid)?))
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
enum Policy {
    Reconnect {
        enabled: bool,
        minutes: u8,
    },
    #[cfg(debug_assertions)]
    DropLink,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Command {
    Control(Action),
    Policy(Policy),
}

#[derive(Deserialize)]
pub struct Request {
    name: String,
    #[serde(flatten)]
    command: Command,
}

fn label(action: &Action) -> &'static str {
    match action {
        Action::Radio { enabled: true } => "开启 Wi-Fi",
        Action::Radio { enabled: false } => "关闭 Wi-Fi",
        Action::Disconnect => "断开 Wi-Fi",
        Action::Activate { .. } => "连接已保存的 Wi-Fi",
        Action::Forget { .. } => "忘记 Wi-Fi",
        Action::EnableAutoConnect { .. } => "开启系统自动连接",
        Action::Connect { .. } => "连接 Wi-Fi",
    }
}

pub async fn change(
    session: Session,
    State(app): State<App>,
    Json(input): Json<Request>,
) -> Result<StatusCode, ApiError> {
    // Network changes can sever this very request. Keep the transition and its
    // history update running to completion even if the client disconnects.
    tokio::spawn(async move {
        let mut target = None;
        let (action, result) = match &input.command {
            #[cfg(debug_assertions)]
            Command::Policy(Policy::DropLink) => {
                ("模拟 Wi-Fi 掉线", app.network.drop_link(&input.name).await)
            }
            Command::Control(action) => (
                label(action),
                app.network.change(&input.name, action, &mut target).await,
            ),
            Command::Policy(Policy::Reconnect { enabled, minutes }) => {
                let label = if *enabled {
                    "开启 Wi-Fi 断线重连"
                } else {
                    "关闭 Wi-Fi 断线重连"
                };
                (
                    label,
                    app.network.configure(&input.name, *enabled, *minutes).await,
                )
            }
        };
        // Use known device names, resolved SSIDs and public backend messages.
        // A submitted profile ID or connection payload may contain secrets.
        let mut detail = if result.is_ok() || app.network.has_device(&input.name) {
            format!("网卡 {}", input.name)
        } else {
            "未知网卡".into()
        };
        if let Some(ssid) = target {
            detail.push_str(&format!(", 网络 {ssid}"));
        }
        if let Command::Policy(Policy::Reconnect { minutes, .. }) = input.command {
            detail.push_str(&format!(", 检查间隔 {minutes} 分钟"));
        }
        let outcome = if let Err(reason) = result {
            detail.push_str(&format!(", {reason}"));
            Failure
        } else {
            Success
        };
        session
            .actor
            .record(app.db.pool(), Network, outcome, action, &detail)
            .await;
        result
    })
    .await
    .map_err(|_| invalid("Wi-Fi 操作失败, 请刷新后核对"))?
    .map_err(invalid)?;
    Ok(StatusCode::NO_CONTENT)
}
