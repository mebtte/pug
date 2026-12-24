use super::*;
use crate::update::{
    layout::Layout,
    switch::{self, Candidate},
};
use flate2::{Compression, write::GzEncoder};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};
use tar::EntryType;

fn asset(bytes: &[u8]) -> Asset {
    Asset {
        name: "pug-1.2.3-linux-arm64.tar.gz".into(),
        size: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

fn response(bytes: &[u8]) -> Response {
    Response::from(axum::http::Response::new(bytes.to_vec()))
}

#[tokio::test]
async fn verifies_download_before_opening_the_archive() -> Result<()> {
    let cache = tempfile::tempdir()?;
    for (content, message) in [
        ("pu", "Incomplete update"),
        ("pUG", "Update checksum mismatch"),
        ("pugs", "Update exceeds the release asset size"),
    ] {
        let result = stage(response(content.as_bytes()), asset(b"pug"), cache.path()).await;
        assert_eq!(result.unwrap_err().to_string(), message);
    }
    assert_eq!(cache.path().read_dir()?.count(), 0);
    assert!(read(response(b"oversized"), 8).await.is_err());
    Ok(())
}

// Use the same tar format as the release workflow, including its block padding.
#[tokio::test]
async fn restore_release_archive_can_upgrade_and_roll_back() -> Result<()> {
    let program = tempfile::tempdir()?;
    let layout = Layout::test(program.path())?;
    let binary = layout.program.join("pug");
    let script = b"#!/bin/sh\necho 'pug 1.2.3'\n";
    fs::write(&binary, script)?;
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o755))?;
    let cache = tempfile::tempdir()?;
    let package = cache.path().join("pug-1.2.3-linux-arm64.tar.gz");
    let status = Command::new("tar")
        .current_dir(&layout.program)
        .env("COPYFILE_DISABLE", "1")
        .args(["--format=ustar", "-czf"])
        .arg(&package)
        .arg("pug")
        .status()?;
    ensure!(status.success(), "Release packaging failed");
    let bytes = fs::read(&package)?;
    fs::remove_file(&package)?;
    let original = b"#!/bin/sh\necho 'pug 1.2.2'\n";
    fs::write(&binary, original)?;

    let path = stage(response(&bytes), asset(&bytes), cache.path()).await?;
    assert_eq!(fs::read(&path)?, script);
    assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o755);
    switch::activate(
        &layout,
        Candidate::Upgrade(&path),
        "1.2.2",
        "1.2.3",
        async |_| Ok(()),
    )
    .await?;
    drop(path);

    // A corrupt next download must leave this installation and backup usable.
    let truncated = &bytes[..bytes.len() - 1];
    assert!(
        stage(response(truncated), asset(truncated), cache.path())
            .await
            .is_err()
    );
    assert_eq!(cache.path().read_dir()?.count(), 0);
    assert_eq!(fs::read(&binary)?, script);
    assert_eq!(switch::previous(&layout.backup)?, "1.2.2");
    switch::activate(&layout, Candidate::Backup, "1.2.3", "1.2.2", async |_| {
        Ok(())
    })
    .await?;
    assert_eq!(fs::read(&binary)?, original);
    Ok(())
}

fn package(entries: &[(&str, EntryType, u64)]) -> Result<Vec<u8>> {
    let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
    for &(name, kind, size) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_entry_type(kind);
        header.set_mode(0o755);
        header.set_size(size);
        // The oversized case only needs a header to exercise the size check.
        let data = if size == 0 { &b""[..] } else { &b"x"[..] };
        tar.append_data(&mut header, name, data)?;
    }
    Ok(tar.into_inner()?.finish()?)
}

#[tokio::test]
async fn rejects_malformed_or_ambiguous_archives_even_with_matching_digest() -> Result<()> {
    let cache = tempfile::tempdir()?;
    let pug = ("pug", EntryType::Regular, 1);
    let valid = package(&[pug])?;
    for bytes in [
        b"pug".to_vec(),
        package(&[])?,
        package(&[("bin/pug", EntryType::Regular, 1)])?,
        package(&[("pug", EntryType::Symlink, 1)])?,
        package(&[("pug", EntryType::Regular, 0)])?,
        package(&[("pug", EntryType::Regular, MAX_SIZE + 1)])?,
        package(&[pug, pug])?,
        package(&[pug, ("extra", EntryType::Regular, 1)])?,
        [valid.as_slice(), valid.as_slice()].concat(),
    ] {
        assert!(
            stage(response(&bytes), asset(&bytes), cache.path())
                .await
                .is_err()
        );
        assert_eq!(cache.path().read_dir()?.count(), 0);
    }
    Ok(())
}
