//! Manual release checks and upgrades from the CLI and the panel worker.

mod assets;
mod layout;
mod release;
mod service;
mod switch;
pub(crate) mod web;

use std::{
    io::{self, Write},
    path::Path,
};

use anyhow::{Result, bail, ensure};
use reqwest::Client;

use crate::{
    VERSION,
    cli::{CACHE, LEGACY_PROGRAM, legacy_active, private_dir},
    config::Http,
};
use layout::Layout;
use release::stable;
pub use release::{NoRelease, check};
pub use service::wait_ready;
use tokio::signal::unix::{SignalKind, signal};

const REPOSITORY: &str = "mebtte/pug";

pub const ENABLED: bool = cfg!(pug_release);

pub fn require_enabled() -> Result<()> {
    ensure!(ENABLED, "Online updates are disabled in development builds");
    Ok(())
}

fn confirm(version: &str) -> Result<bool> {
    print!("Current version: {VERSION}\nTarget version:  {version}\nContinue? [y/N] ");
    io::stdout().flush()?;
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(matches!(
        input.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

// Report only a completed switch. A declined confirmation or an up-to-date
// installation leaves the current binary in place.
pub async fn install(
    client: &Client,
    http: &Http,
    version: Option<&str>,
) -> Result<Option<String>> {
    install_with_confirmation(client, http, version, confirm).await
}

async fn install_with_confirmation(
    client: &Client,
    http: &Http,
    version: Option<&str>,
    confirm: impl FnOnce(&str) -> Result<bool>,
) -> Result<Option<String>> {
    require_enabled()?;
    ensure!(
        !legacy_active()?,
        "Run sudo pug install first to finish migrating this installation"
    );
    let layout = Layout::current();
    layout.ensure_installed()?;
    let update = release::fetch(client, version).await?;
    if !update.available {
        println!("Pug {VERSION} is up to date.");
        return Ok(None);
    }

    let asset = assets::select(&update.assets, &update.version, std::env::consts::ARCH)?;
    if confirm(&update.version)? {
        apply(&layout, http, &update.version, Some((client, asset))).await?;
        println!("Updated to Pug {}.", update.version);
        return Ok(Some(update.version));
    }
    Ok(None)
}

pub async fn rollback(http: &Http) -> Result<Option<String>> {
    let layout = if legacy_active()? {
        Layout::legacy(Path::new(LEGACY_PROGRAM))
    } else {
        Layout::current()
    };
    layout.ensure_installed()?;
    let version = switch::previous(&layout.backup)?;
    ensure!(version != VERSION, "Pug {version} is already installed");
    if confirm(&version)? {
        // Keep the worker set idle through the entire rollback.
        let _pause = crate::cli::lock::pause_launches()?;
        crate::tasks::ensure_idle().await?;
        apply(&layout, http, &version, None).await?;
        println!("Restored Pug {version}.");
        return Ok(Some(version));
    }
    Ok(None)
}

async fn apply(
    layout: &Layout,
    http: &Http,
    target: &str,
    release: Option<(&Client, assets::Asset)>,
) -> Result<()> {
    // Let Ctrl+C and SSH disconnects cancel a download cleanly. After switching starts
    // this short-lived CLI must finish its health check or recover the previous binary.
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut hangup = signal(SignalKind::hangup())?;
    let download;
    let candidate = if let Some((client, asset)) = release {
        // Recreate a cleared download cache with private permissions.
        let cache = Path::new(CACHE);
        private_dir(cache)?;
        println!("Downloading and verifying Pug {target}...");
        download = tokio::select! {
            result = assets::download(client, asset, target, cache) => result?,
            _ = interrupt.recv() => bail!("Download cancelled"),
            _ = hangup.recv() => bail!("Terminal disconnected"),
        };
        switch::Candidate::Upgrade(&download)
    } else {
        switch::Candidate::Backup
    };
    switch::activate(layout, candidate, VERSION, target, async |version| {
        service::restart(http, version).await
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(pug_release))]
    #[tokio::test]
    async fn development_builds_reject_checks_and_installs_before_io() {
        let client = Client::builder().no_proxy().build().unwrap();
        let disabled = "Online updates are disabled in development builds";
        assert_eq!(check(&client).await.unwrap_err().to_string(), disabled);
        assert_eq!(
            install(&client, &Http::default(), None)
                .await
                .unwrap_err()
                .to_string(),
            disabled
        );
    }
}
