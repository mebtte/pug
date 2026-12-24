//! Read one immutable release snapshot for checking and downloading.

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::Client;
use semver::Version;
use serde::{Deserialize, Serialize};

use super::{REPOSITORY, VERSION, assets, require_enabled};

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
    // Keep the exact asset metadata from this check for the CLI download.
    #[serde(skip)]
    pub(super) assets: Vec<assets::ReleaseAsset>,
}

#[derive(Deserialize)]
pub(super) struct Release {
    draft: bool,
    prerelease: bool,
    tag_name: String,
    body: Option<String>,
    published_at: String,
    assets: Vec<assets::ReleaseAsset>,
}

pub(super) fn stable(tag: &str) -> Result<Version> {
    let version = Version::parse(tag).context("Expected a release version in x.y.z format")?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "Expected a stable release"
    );
    Ok(version)
}

impl Release {
    pub(super) fn into_update(self, current: &str, requested: Option<&str>) -> Result<Update> {
        ensure!(
            !self.draft && !self.prerelease,
            "Expected a published stable release"
        );
        if let Some(tag) = requested {
            ensure!(tag == self.tag_name, "Unexpected release for Pug {tag}");
        }
        Ok(Update {
            available: stable(&self.tag_name)? > stable(current)?,
            url: format!(
                "https://github.com/{REPOSITORY}/releases/tag/{}",
                self.tag_name
            ),
            version: self.tag_name,
            notes: self.body.unwrap_or_default(),
            published_at: self.published_at,
            assets: self.assets,
        })
    }
}

pub async fn check(client: &Client) -> Result<Update> {
    fetch(client, None).await
}

// Validate the target version before using it as a URL segment.
fn endpoint(current: &str, requested: Option<&str>) -> Result<String> {
    let base = format!("https://api.github.com/repos/{REPOSITORY}/releases");
    if let Some(tag) = requested {
        ensure!(
            stable(tag)? > stable(current)?,
            "Choose a release newer than Pug {current}"
        );
        Ok(format!("{base}/tags/{tag}"))
    } else {
        Ok(format!("{base}/latest"))
    }
}

pub(super) async fn fetch(client: &Client, requested: Option<&str>) -> Result<Update> {
    require_enabled()?;
    let response = client
        .get(endpoint(VERSION, requested)?)
        .timeout(Duration::from_secs(20))
        .send()
        .await?;
    if let Some(tag) = requested {
        ensure!(response.status() != 404, "No published Pug release {tag}");
    }
    ensure!(response.status() != 404, NoRelease);
    let release: Release = serde_json::from_slice(&assets::read(response, 2 * 1024 * 1024).await?)?;
    release.into_update(VERSION, requested)
}

#[cfg(test)]
mod tests;
