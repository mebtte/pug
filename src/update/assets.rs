//! Trust the key embedded at build time. GitHub supplies the bytes, never the trust root.

use std::{collections::BTreeMap, io::Write, os::unix::fs::PermissionsExt, path::Path};

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use reqwest::{Client, Response};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempPath};

use super::REPOSITORY;

#[derive(Deserialize)]
struct Manifest {
    version: String,
    files: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
struct Asset {
    size: u64,
    sha256: String,
}

fn verify(public_key: &str, raw: &[u8], sig: &[u8], version: &str, file: &str) -> Result<Asset> {
    let mut key = [0; 32];
    hex::decode_to_slice(public_key, &mut key)?;
    VerifyingKey::from_bytes(&key)?
        .verify_strict(raw, &Signature::from_slice(sig)?)
        .context("Release signature verification failed")?;

    let mut manifest: Manifest = serde_json::from_slice(raw)?;
    ensure!(manifest.version == version, "Unexpected release version");
    let asset = manifest
        .files
        .remove(file)
        .context("Release architecture missing")?;
    ensure!(
        (1..=256 * 1024 * 1024).contains(&asset.size),
        "Invalid release size"
    );
    ensure!(
        asset.sha256.len() == 64 && asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid release checksum"
    );
    Ok(asset)
}

// Stream even small text files with a limit, including responses without Content-Length.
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
    key: &str,
    version: &str,
    root: &Path,
) -> Result<TempPath> {
    let file = match std::env::consts::ARCH {
        "x86_64" => "pug-linux-amd64",
        "aarch64" => "pug-linux-arm64",
        _ => bail!("Unsupported CPU architecture"),
    };
    // Only accept our own fixed asset names. The tag has already passed strict semver parsing.
    let base = format!("https://github.com/{REPOSITORY}/releases/download/{version}");
    let manifest = read(
        client.get(format!("{base}/manifest.json")).send().await?,
        16384,
    )
    .await?;
    let signature = read(
        client
            .get(format!("{base}/manifest.json.sig"))
            .send()
            .await?,
        64,
    )
    .await?;
    let asset = verify(key, &manifest, &signature, version, file)?;
    let response = client.get(format!("{base}/{file}")).send().await?;
    stage(response, asset, root).await
}

async fn stage(response: Response, asset: Asset, root: &Path) -> Result<TempPath> {
    let mut response = response.error_for_status()?;
    let mut output = NamedTempFile::new_in(root)?;
    let mut digest = Sha256::new();
    let mut size = 0;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len() as u64;
        ensure!(size <= asset.size, "Update exceeds the signed size");
        digest.update(&chunk);
        output.write_all(&chunk)?;
    }
    ensure!(size == asset.size, "Incomplete update");
    ensure!(
        hex::encode(digest.finalize()) == asset.sha256,
        "Update checksum mismatch"
    );
    output
        .as_file()
        .set_permissions(std::fs::Permissions::from_mode(0o755))?;
    output.as_file().sync_all()?;
    // Drop the writable handle before systemd executes the file.
    Ok(output.into_temp_path())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[tokio::test]
    async fn only_complete_verified_downloads_are_executable() {
        let dir = tempfile::tempdir().unwrap();
        let asset = || Asset {
            size: 3,
            sha256: hex::encode(Sha256::digest(b"pug")),
        };
        let response = |bytes: &'static str| Response::from(axum::http::Response::new(bytes));
        for content in ["pu", "pUG", "pugs"] {
            assert!(stage(response(content), asset(), dir.path()).await.is_err());
        }
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
        let path = stage(response("pug"), asset(), dir.path()).await.unwrap();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        assert!(read(response("oversized"), 8).await.is_err());
    }

    #[test]
    fn release_binds_key_version_and_architecture() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let public = hex::encode(key.verifying_key().as_bytes());
        let name = "pug-linux-arm64";
        let raw = serde_json::to_vec(&serde_json::json!({
            "version": "1.2.3",
            "files": { (name): { "size": 89, "sha256": "f".repeat(64) } }
        }))
        .unwrap();
        let raw = raw.as_slice();
        let sig = key.sign(raw).to_bytes();
        assert_eq!(verify(&public, raw, &sig, "1.2.3", name).unwrap().size, 89);
        assert!(verify(&public, raw, &sig, "2.0.0", name).is_err());
        assert!(verify(&public, raw, &sig, "1.2.3", "pug-linux-amd64").is_err());
        assert!(verify(&public, raw, &[0; 64], "1.2.3", name).is_err());
        let mut changed = raw.to_vec();
        changed.push(b' ');
        assert!(verify(&public, &changed, &sig, "1.2.3", name).is_err());
    }
}
