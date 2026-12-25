//! The transient service owns the maintenance lock and the upgrade. Only
//! the confirmed release number and a client-generated correlation ID cross
//! the systemd boundary. The worker fetches trusted metadata itself.
mod status;

use std::{env, os::unix::net::UnixDatagram, path::Path, time::Duration};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use tokio::{process::Command, time::timeout};

use super::{VERSION, install_with_confirmation, layout::Layout, stable};
use crate::{
    cli::{self, BIN, CACHE},
    config::Config,
};

#[derive(Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
enum State {
    Running,
    Succeeded,
    Failed,
    Unknown,
}

#[derive(Deserialize, Serialize, Debug)]
pub(crate) struct Job {
    id: String,
    version: String,
    state: State,
}

impl Job {
    pub(crate) fn new(id: &str, version: &str) -> Result<Self> {
        ensure!(
            id.len() == 32
                && id
                    .bytes()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "Invalid update request ID"
        );
        ensure!(
            stable(version)? > stable(VERSION)?,
            "Expected a newer release"
        );
        Ok(Self {
            id: id.into(),
            version: version.into(),
            state: State::Running,
        })
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new("/usr/bin/systemd-run");
        // A fixed unit excludes two simultaneous submissions. Wait for the
        // worker's READY signal, then let it survive a restart of pug.service.
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .args([
                "--unit=pug-update.service",
                "--collect",
                "--quiet",
                "--no-ask-password",
                "--service-type=notify",
                "--property=TimeoutStartSec=15s",
                "--property=UMask=0077",
                "--",
                BIN,
                "update-worker",
                &self.id,
                &self.version,
            ])
            .kill_on_drop(true);
        cmd
    }

    pub(crate) async fn launch(&self) -> Result<()> {
        // Serialize submissions across the gap between the panel's preflight
        // and the worker taking its own maintenance lock through final audit.
        static HANDOFF: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _handoff = HANDOFF.try_lock().map_err(|_| cli::lock::Busy)?;
        {
            let _lock = cli::lock::maintenance()?;
            Layout::current().ensure_installed()?;
            self.ensure_new(Path::new(CACHE))?;
        }
        let output = timeout(Duration::from_secs(20), self.command().output()).await??;
        ensure!(
            output.status.success(),
            "Cannot start update worker: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(())
    }

    pub(crate) async fn run(self, cfg: Config) -> Result<Option<String>> {
        let root = Path::new(CACHE);
        cli::private_dir(root)?;
        self.ensure_new(root)?;
        let version = self.version.clone();
        self.track(root, async || {
            ready()?;
            let result = install_with_confirmation(
                &cfg.proxy.client()?,
                &cfg.http,
                Some(&version),
                |target| Ok(target == version),
            )
            .await?;
            ensure!(
                result.as_deref() == Some(&version),
                "Unexpected update result"
            );
            Ok(result)
        })
        .await
    }
}

// Send from the main process, so systemd's default NotifyAccess=main applies.
// A direct invocation without a systemd notification socket stops here.
fn ready() -> Result<()> {
    let path = env::var_os("NOTIFY_SOCKET").context("Expected systemd notification socket")?;
    let socket = UnixDatagram::unbound()?;
    #[cfg(target_os = "linux")]
    if let Some(name) = path.as_encoded_bytes().strip_prefix(b"@") {
        use std::os::{linux::net::SocketAddrExt, unix::net::SocketAddr};
        socket.send_to_addr(b"READY=1", &SocketAddr::from_abstract_name(name)?)?;
        return Ok(());
    }
    socket.send_to(b"READY=1", path)?;
    Ok(())
}

#[cfg(test)]
mod tests;
