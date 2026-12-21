mod account;
mod reboot;
mod security;
mod session;
mod settings;
#[cfg(test)]
mod tests;
mod ui;

use std::{convert::Infallible, net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, Uri},
    middleware,
    response::{
        IntoResponse, Redirect, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post, put},
};
use serde_json::{Value, json};
use tower_http::trace::TraceLayer;

use crate::{
    VERSION,
    auth::Accounts,
    config::{BasePath, Config},
    system, update,
};
use session::Session;

struct Services {
    db: Accounts,
    base_path: BasePath,
    cookie_name: String,
    trusted: Vec<ipnet::IpNet>,
    limit: security::LoginLimit,
    client: reqwest::Client,
}

type App = Arc<Services>;

struct ApiError(StatusCode, &'static str);

impl From<anyhow::Error> for ApiError {
    fn from(err: anyhow::Error) -> Self {
        tracing::error!(error=?err,"Operation failed");
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            "操作失败, 请检查 Pug 日志",
        )
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error":self.1}))).into_response()
    }
}

fn router(config: &Config, db: Accounts) -> anyhow::Result<Router> {
    let base = &config.http.base_path;
    let state = Arc::new(Services {
        db,
        base_path: base.clone(),
        cookie_name: session::cookie_name(base.as_str()),
        trusted: config.http.trusted_networks()?,
        limit: Default::default(),
        client: config.proxy.client()?,
    });
    let api = Router::new()
        .route("/session", get(session::current))
        .route("/login", post(session::login))
        .route("/logout", post(session::logout))
        .route("/account", put(account::save))
        .route("/status", get(status))
        .route("/reboot", get(reboot::get).put(reboot::save))
        .route("/reboot/history", get(reboot::history))
        .route("/system", get(settings::get).put(settings::save))
        .route("/version", get(version))
        .route("/update", get(check_update))
        .fallback(|| async { ApiError(StatusCode::NOT_FOUND, "接口不存在") })
        .layer(DefaultBodyLimit::max(8192));
    let panel = Router::new()
        .nest("/api", api)
        .fallback(get(ui::asset))
        .with_state(state);
    // Mount the complete application once. This also scopes its SPA fallback,
    // so a subpath installation leaves the rest of the origin untouched.
    let app = if base.as_str() == "/" {
        panel
    } else {
        Router::new()
            .route(base.as_str().trim_end_matches('/'), get(add_slash))
            .nest_service(base.as_str(), panel)
    };
    Ok(app
        .layer(middleware::from_fn(security::headers))
        .layer(TraceLayer::new_for_http()))
}

async fn add_slash(uri: Uri) -> Redirect {
    let mut target = format!("{}/", uri.path());
    if let Some(query) = uri.query() {
        target.push('?');
        target.push_str(query);
    }
    Redirect::permanent(&target)
}

pub async fn serve(config: Config, db: Accounts) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(config.http.addr()).await?;
    tracing::info!(version=VERSION, address=%listener.local_addr()?, base_path=config.http.base_path.as_str(), "Starting Pug");
    axum::serve(
        listener,
        router(&config, db)?.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

async fn version() -> Json<Value> {
    Json(json!({"version":VERSION, "updatesEnabled":update::ENABLED}))
}

async fn check_update(
    _: Session,
    State(state): State<App>,
) -> Result<Json<update::Update>, ApiError> {
    if !update::ENABLED {
        return Err(ApiError(StatusCode::FORBIDDEN, "开发版已停用在线更新"));
    }
    update::check(&state.client)
        .await
        .map(Json)
        .map_err(|error| {
            tracing::warn!(%error,"Update check failed");
            if error.is::<update::NoRelease>() {
                ApiError(StatusCode::NOT_FOUND, "当前仓库还没有公开的正式版本")
            } else {
                ApiError(
                    StatusCode::BAD_GATEWAY,
                    "检查更新失败, 请检查网络或代理设置",
                )
            }
        })
}

async fn status(session: Session, State(state): State<App>) -> Response {
    let mut rx = system::subscribe();
    let stream = async_stream::stream! {
        loop {
            // Recheck long-lived streams after logouts and credential changes.
            match state.db.session(&session.token).await {
                Ok(Some(_)) => {}
                Ok(None) => {
                    yield Ok::<Event, Infallible>(Event::default().event("expired").data("expired"));
                    break;
                }
                Err(error) => {
                    tracing::warn!(%error, "Session check unavailable, reconnect stream");
                    break;
                }
            }
            let current=rx.borrow_and_update().clone();
            if let Some(snapshot)=current {
                let Ok(event)=Event::default().json_data(snapshot.as_ref()) else {break};
                yield Ok(event);
            }
            if rx.changed().await.is_err() {break;}
        }
    };
    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response();
    response
        .headers_mut()
        .insert("x-accel-buffering", "no".parse().unwrap());
    response
}
