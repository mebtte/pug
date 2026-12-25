mod account;
mod logs;
mod network;
#[cfg(debug_assertions)]
pub(crate) mod preview;
mod reboot;
mod security;
mod session;
mod settings;
mod tasks;
#[cfg(test)]
mod tests;
mod ui;
mod updates;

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
    network: crate::network::Network,
    monitor: system::Monitor,
    tasks: crate::tasks::Tasks,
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
    router_with_reboot(config, db, crate::reboot::request::now)
}

fn router_with_reboot(
    config: &Config,
    db: Accounts,
    reboot_now: crate::reboot::request::Handler,
) -> anyhow::Result<Router> {
    let network = crate::network::Network::new(db.pool());
    router_with_network(config, db, reboot_now, network)
}

fn router_with_network(
    config: &Config,
    db: Accounts,
    reboot_now: crate::reboot::request::Handler,
    network: crate::network::Network,
) -> anyhow::Result<Router> {
    let base = &config.http.base_path;
    let mut tasks = crate::tasks::Tasks::new(db.pool(), &config.tasks);
    tasks.reboot = reboot_now;
    let state = Arc::new(Services {
        tasks,
        network,
        monitor: system::Monitor::new(db.pool()),
        db,
        base_path: base.clone(),
        cookie_name: session::cookie_name(base.as_str()),
        trusted: config.http.trusted_networks()?,
        limit: Default::default(),
        client: config.proxy.client()?,
    });
    if !cfg!(test) {
        logs::start_cleanup(state.db.pool());
        state.network.clone().start();
    }
    let api = Router::new()
        .route("/session", get(session::current))
        .route("/logs", get(logs::list))
        .route("/login", post(session::login))
        .route("/logout", post(session::logout))
        .route("/account", put(account::save))
        .route("/status", get(status))
        .route("/status/traffic", get(traffic))
        .route("/network", get(network::overview))
        .route("/network/wifi", get(network::devices).post(network::change))
        .route("/network/wifi/scan", post(network::scan))
        .route("/network/history", get(network::history))
        .route("/reboot/now", post(reboot::now))
        .route("/reboot/history", get(reboot::history))
        .route("/system", get(settings::get).put(settings::save))
        .route("/version", get(version))
        .route("/update", get(updates::check).post(updates::install))
        .route("/update/status", get(updates::status))
        .fallback(|| async { ApiError(StatusCode::NOT_FOUND, "接口不存在") })
        .layer(DefaultBodyLimit::max(8192))
        .merge(tasks::routes());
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
    let app = router(&config, db.clone())?;
    crate::tasks::Tasks::new(db.pool(), &config.tasks)
        .start()
        .await;
    crate::audit::Actor::local("系统")
        .record(
            db.pool(),
            crate::audit::Category::System,
            crate::audit::Outcome::Info,
            "启动 Pug 服务",
            &format!("版本 {VERSION}"),
        )
        .await;
    tracing::info!(version=VERSION, address=%listener.local_addr()?, base_path=config.http.base_path.as_str(), "Starting Pug");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

async fn version() -> Json<Value> {
    Json(json!({"version":VERSION, "updatesEnabled":update::ENABLED}))
}

async fn traffic(
    _: Session,
    State(state): State<App>,
) -> Result<Json<system::DailyTraffic>, ApiError> {
    Ok(Json(system::DailyTraffic::read(state.db.pool()).await?))
}

async fn status(session: Session, State(state): State<App>) -> Response {
    let mut rx = state.monitor.subscribe();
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
