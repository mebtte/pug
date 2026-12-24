//! Extract only the release executable into a private file in the update cache.

use std::{
    fs::{File, Permissions},
    io::{self, BufRead, BufReader, Read, Seek},
    os::unix::fs::PermissionsExt,
};

use anyhow::{Context, Result, ensure};
use flate2::bufread::GzDecoder;
use tempfile::{NamedTempFile, TempPath};

use super::MAX_SIZE;

pub(super) fn extract(mut file: File, mut output: NamedTempFile) -> Result<TempPath> {
    file.rewind()?;
    let mut archive = tar::Archive::new(GzDecoder::new(BufReader::new(file)));
    // Read the raw header so extensions cannot override the name, type or size.
    // Copy the payload only. All filesystem paths and permissions are local.
    let mut entry = archive
        .entries()?
        .raw(true)
        .next()
        .context("Empty Pug archive")??;
    ensure!(
        entry.path_bytes().as_ref() == b"pug" && entry.header().entry_type().is_file(),
        "Expected a regular file named pug"
    );
    let size = entry.size();
    ensure!(
        (1..=MAX_SIZE).contains(&size),
        "Invalid Pug executable size"
    );
    ensure!(
        io::copy(&mut entry, &mut output)? == size,
        "Incomplete Pug executable"
    );
    drop(entry);

    // A single-file tar ends with zero padding and two 512-byte zero blocks.
    // Bound that padding and read to EOF to verify the gzip trailer as well.
    let mut gzip = archive.into_inner();
    let mut tail = Vec::new();
    const MAX_PADDING: u64 = 16 * 1024;
    gzip.by_ref().take(MAX_PADDING + 1).read_to_end(&mut tail)?;
    ensure!(
        (1024..=MAX_PADDING).contains(&(tail.len() as u64))
            && (size + tail.len() as u64).is_multiple_of(512)
            && tail.iter().all(|&byte| byte == 0)
            && gzip.into_inner().fill_buf()?.is_empty(),
        "Unexpected data in Pug archive"
    );

    output
        .as_file()
        .set_permissions(Permissions::from_mode(0o755))?;
    output.as_file().sync_all()?;
    Ok(output.into_temp_path())
}
