//! Verify the binary against the metadata returned by GitHub for the selected release.

use std::{io::Write, os::unix::fs::PermissionsExt, path::Path};

use anyhow::{Context, Result, bail, ensure};
use hex::FromHex;
use reqwest::{Client, Response};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempPath};

use super::REPOSITORY;

#[derive(Debug, Deserialize)]
pub(super) struct ReleaseAsset {
    name: String,
    size: u64,
    digest: Option<String>,
}

pub(super) struct Asset {
    name: &'static str,
    size: u64,
    sha256: [u8; 32],
}

pub(super) fn select(assets: &[ReleaseAsset], arch: &str) -> Result<Asset> {
    let name = match arch {
        "x86_64" => "pug-linux-amd64",
        "aarch64" => "pug-linux-arm64",
        _ => bail!("Unsupported CPU architecture"),
    };
    let mut matches = assets.iter().filter(|asset| asset.name == name);
    let asset = matches
        .next()
        .with_context(|| format!("Missing release asset {name}"))?;
    ensure!(matches.next().is_none(), "Duplicate release asset {name}");
    ensure!(
        (1..=256 * 1024 * 1024).contains(&asset.size),
        "Invalid release size"
    );
    // GitHub may omit a digest for older uploads. Require a full SHA256 before downloading.
    let digest = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .context("Missing GitHub SHA256 digest")?;
    let sha256 = <[u8; 32]>::from_hex(digest).context("Invalid GitHub SHA256 digest")?;
    Ok(Asset {
        name,
        size: asset.size,
        sha256,
    })
}

// Limit metadata and health responses even when Content-Length is absent.
pub(super) async fn read(response: Response, limit: usize) -> Result<Vec<u8>> {
    let mut response = response.error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            chunk.len() <= limit - bytes.len(),
            "Release metadata too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(super) async fn download(
    client: &Client,
    asset: Asset,
    version: &str,
    root: &Path,
) -> Result<TempPath> {
    // Pin the repository, validated tag and architecture even if a newer release appears.
    let url = format!(
        "https://github.com/{REPOSITORY}/releases/download/{version}/{}",
        asset.name
    );
    let response = client.get(url).send().await?;
    stage(response, asset, root).await
}

async fn stage(response: Response, asset: Asset, root: &Path) -> Result<TempPath> {
    let mut response = response.error_for_status()?;
    let mut output = NamedTempFile::new_in(root)?;
    let mut digest = Sha256::new();
    let mut size = 0;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len() as u64;
        ensure!(size <= asset.size, "Update exceeds the release asset size");
        digest.update(&chunk);
        output.write_all(&chunk)?;
    }
    ensure!(size == asset.size, "Incomplete update");
    let sha256: [u8; 32] = digest.finalize().into();
    ensure!(sha256 == asset.sha256, "Update checksum mismatch");
    output
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    output.as_file().sync_all()?;
    // Drop the writable handle before systemd executes the file.
    Ok(output.into_temp_path())
}

#[cfg(test)]
mod tests;
