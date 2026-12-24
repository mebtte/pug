//! Loopback API for Vite on a Mac. Preview state stays in the ignored workspace directory.
use super::{Accounts, Config, SocketAddr, router_with_network};
use crate::network::Network;
use anyhow::{Result, ensure};
use std::{fs::DirBuilder, os::unix::fs::DirBuilderExt, path::Path};

pub(crate) async fn run(wifi: bool) -> Result<()> {
    ensure!(cfg!(target_os = "macos"), "Local preview requires macOS");
    ensure!(
        unsafe { libc::geteuid() } != 0,
        "Run preview as the development user"
    );
    tracing_subscriber::fmt().with_ansi(false).init();
    let mut config = Config::default();
    config.http.port = 19528;
    if let Ok(path) = std::env::var("PUG_BASE_PATH") {
        config.http.base_path = path.parse().map_err(anyhow::Error::msg)?;
    }
    let listener = tokio::net::TcpListener::bind(config.http.addr()).await?;
    let directory = Path::new(".dev/preview-data");
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let db = Accounts::with_local(
        &directory.join("pug.db"),
        &directory.join("task-runs.db"),
        &directory.join("sessions.db"),
    )
    .await?;
    // Keep the initial login out of terminal and server logs, also on repeated starts.
    if let Some((username, password)) = db.initialize().await? {
        let login = directory.join("initial-login.json");
        let file = tempfile::NamedTempFile::new_in(directory)?;
        serde_json::to_writer_pretty(
            &file,
            &serde_json::json!({ "username": username, "password": password }),
        )?;
        file.persist(&login)?;
        println!("Initial login saved in {}", login.display());
    }
    let network = if wifi {
        Network::simulated(&directory.join("wifi-sim.db"), db.pool()).await?
    } else {
        Network::new(db.pool())
    };
    // Only the HTTP router and network observer are needed for the local preview.
    let app = router_with_network(
        &config,
        db,
        || anyhow::bail!("Reboot requires Ubuntu"),
        network,
    )?;
    tracing::info!(address=%listener.local_addr()?, wifi_simulation=wifi, "Starting local preview");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
