//! Restart the installed service and wait for its actual version, not just a listening socket.

use std::{
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::Client;
use serde::Deserialize;
use tokio::{process::Command, time};

use super::assets;
use crate::config::Http;

const SECOND: Duration = Duration::from_secs(1);

#[derive(Deserialize)]
struct Health {
    version: String,
}

fn local(mut addr: SocketAddr) -> SocketAddr {
    if addr.ip().is_unspecified() {
        addr.set_ip(if addr.is_ipv4() {
            Ipv4Addr::LOCALHOST.into()
        } else {
            Ipv6Addr::LOCALHOST.into()
        });
    }
    addr
}

fn probe_url(http: &Http) -> String {
    // The normalized base path includes both slashes, including for a root deployment.
    format!(
        "http://{}{}api/version",
        local(http.addr()),
        http.base_path.as_str()
    )
}

async fn probe(client: &Client, url: &str) -> Result<String> {
    let response = client.get(url).send().await?;
    let health: Health = serde_json::from_slice(&assets::read(response, 2048).await?)?;
    Ok(health.version)
}

async fn systemctl(action: &str) -> Result<()> {
    let result = time::timeout(
        30 * SECOND,
        Command::new("/usr/bin/systemctl")
            .args([action, "pug.service"])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("Service operation timed out")??;
    ensure!(
        result.status.success(),
        "systemctl {action} failed: {}",
        String::from_utf8_lossy(&result.stderr).trim()
    );
    Ok(())
}

pub(super) async fn restart(http: &Http, version: &str) -> Result<()> {
    // A failed trial may have hit systemd's restart limit. Reset it before recovery.
    systemctl("reset-failed").await?;
    systemctl("restart").await?;
    wait_ready(http, version).await
}

pub async fn wait_ready(http: &Http, version: &str) -> Result<()> {
    // Always check this host directly, regardless of the outbound proxy configuration.
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(SECOND)
        .build()?;
    let url = probe_url(http);
    let deadline = time::Instant::now() + 15 * SECOND;
    while time::Instant::now() < deadline {
        if probe(&client, &url)
            .await
            .as_deref()
            .is_ok_and(|v| v == version)
        {
            return Ok(());
        }
        time::sleep(Duration::from_millis(250)).await;
    }
    bail!("Timed out waiting for Pug {version} to respond at {url}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_listener_is_checked_on_loopback() {
        for (bind, probe) in [
            ("0.0.0.0:9527", "127.0.0.1:9527"),
            ("[::]:9527", "[::1]:9527"),
            ("192.0.2.1:9000", "192.0.2.1:9000"),
        ] {
            assert_eq!(local(bind.parse().unwrap()).to_string(), probe);
        }
    }

    #[test]
    fn health_checks_keep_the_mount_path_on_every_restart() {
        assert_eq!(
            probe_url(&Http::default()),
            "http://127.0.0.1:9527/api/version"
        );
        let http = Http {
            host: Ipv6Addr::UNSPECIFIED.into(),
            port: 8080,
            base_path: "/ops/pug/".parse().unwrap(),
            ..Http::default()
        };
        assert_eq!(probe_url(&http), "http://[::1]:8080/ops/pug/api/version");
    }
}
