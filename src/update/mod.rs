//! Manual release checks and CLI-only upgrades.

mod assets;
mod service;
mod switch;

use std::{
    io::{self, Write},
    path::Path,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use reqwest::Client;
use semver::Version;
use serde::{Deserialize, Serialize};

use crate::{VERSION, cli::ROOT, config::Http};
pub use service::wait_ready;
use tokio::signal::unix::{SignalKind, signal};

const REPOSITORY: &str = "mebtte/pug";

pub const ENABLED: bool = cfg!(pug_release);

pub fn require_enabled() -> Result<()> {
    ensure!(ENABLED, "Online updates are disabled in development builds");
    Ok(())
}

#[derive(Debug, thiserror::Error)]
#[error("The upstream repository has no published release")]
pub struct NoRelease;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    pub available: bool,
    pub notes: String,
    pub url: String,
    pub published_at: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    body: Option<String>,
    published_at: String,
}

fn stable(tag: &str) -> Result<Version> {
    let version = Version::parse(tag).context("Expected a release version in x.y.z format")?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Expected a stable release"
    );
    Ok(version)
}

impl Release {
    fn into_update(self, current: &str) -> Result<Update> {
        let available = stable(&self.tag_name)? > Version::parse(current)?;
        Ok(Update {
            available,
            url: format!(
                "https://github.com/{REPOSITORY}/releases/tag/{}",
                self.tag_name
            ),
            version: self.tag_name,
            notes: self.body.unwrap_or_default(),
            published_at: self.published_at,
        })
    }
}

pub async fn check(client: &Client) -> Result<Update> {
    require_enabled()?;
    let response = client
        .get(format!(
            "https://api.github.com/repos/{REPOSITORY}/releases/latest"
        ))
        .timeout(Duration::from_secs(20))
        .send()
        .await?;
    ensure!(response.status() != 404, NoRelease);
    let release: Release = serde_json::from_slice(&assets::read(response, 2 * 1024 * 1024).await?)?;
    release.into_update(VERSION)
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

pub async fn install(client: &Client, http: &Http) -> Result<()> {
    require_enabled()?;
    let root = Path::new(ROOT);
    switch::ensure_installed(root)?;
    let update = check(client).await?;
    if !update.available {
        println!("Pug {VERSION} is up to date.");
        return Ok(());
    }

    let key = option_env!("PUG_UPDATE_PUBLIC_KEY")
        .filter(|key| !key.is_empty())
        .context("This build has no embedded release verification key")?;
    if confirm(&update.version)? {
        apply(root, http, &update.version, Some((client, key))).await?;
        println!("Updated to Pug {}.", update.version);
    }
    Ok(())
}

pub async fn rollback(http: &Http) -> Result<()> {
    let root = Path::new(ROOT);
    switch::ensure_installed(root)?;
    let backup = root.join("backup");
    let version = switch::previous(&backup)?;
    ensure!(version != VERSION, "Pug {version} is already installed");
    if confirm(&version)? {
        apply(root, http, &version, None).await?;
        println!("Restored Pug {version}.");
    }
    Ok(())
}

async fn apply(
    root: &Path,
    http: &Http,
    target: &str,
    release: Option<(&Client, &str)>,
) -> Result<()> {
    // Let Ctrl+C and SSH disconnects cancel a download cleanly. After switching starts
    // this short-lived CLI must finish its health check or recover the previous binary.
    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut hangup = signal(SignalKind::hangup())?;
    let cache = root.join("cache");
    let backup = root.join("backup/pug");
    let download;
    let candidate = if let Some((client, key)) = release {
        println!("Downloading and verifying Pug {target}...");
        download = tokio::select! {
            result = assets::download(client, key, target, &cache) => result?,
            _ = interrupt.recv() => bail!("Download cancelled"),
            _ = hangup.recv() => bail!("Terminal disconnected"),
        };
        download.as_ref()
    } else {
        backup.as_path()
    };
    switch::activate(root, candidate, VERSION, target, async |version| {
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
            install(&client, &Http::default())
                .await
                .unwrap_err()
                .to_string(),
            disabled
        );
    }

    #[test]
    fn checks_only_numeric_tags_in_semantic_version_order() {
        for tag in [
            "v1.0.0",
            "1.02.0",
            "1.2",
            "1.2.0-rc",
            "1.2.3+build",
            "../1.0.0",
        ] {
            assert!(stable(tag).is_err());
        }
        let release = || Release {
            tag_name: "1.10.0".into(),
            body: None,
            published_at: String::new(),
        };
        assert!(release().into_update("1.9.9").unwrap().available);
        assert!(!release().into_update("1.10.0").unwrap().available);
        assert!(!release().into_update("2.0.0").unwrap().available);
    }
}
