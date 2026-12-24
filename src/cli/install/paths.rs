use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt},
    path::Path,
};
use tempfile::NamedTempFile;

use super::super::{BIN, PROGRAM};

pub const UNIT: &str = "/etc/systemd/system/pug.service";
pub const LINK: &str = "/usr/local/bin/pug";
pub const SERVICE: &str = include_str!("pug.service");
pub const MARKER: &str = ".pug-install";

// Inspect the entry itself. A dangling symlink also occupies an install path.
pub fn exists(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| path.display().to_string()),
    }
}

fn check(path: &Path, directory: bool) -> Result<()> {
    let meta = path
        .symlink_metadata()
        .with_context(|| path.display().to_string())?;
    // All production callers run as root. Validate every component inside the
    // restored tree before SQLite or a cleanup operation can follow a link.
    let expected_type = if directory {
        meta.is_dir()
    } else {
        meta.is_file()
    };
    ensure!(
        expected_type && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o022 == 0,
        "Unsafe Pug path: {}. Check owner, type and permissions",
        path.display()
    );
    Ok(())
}

pub fn check_dir(path: &Path) -> Result<()> {
    check(path, true)
}

pub fn check_file(path: &Path) -> Result<()> {
    check(path, false)
}

pub fn marked(dir: &Path) -> Result<bool> {
    let path = dir.join(MARKER);
    if !exists(&path)? {
        return Ok(false);
    }
    check_file(&path)?;
    ensure!(
        fs::read(&path)? == b"Pug\n",
        "Unexpected file at {}",
        path.display()
    );
    Ok(true)
}

pub fn create(path: &Path, content: &[u8], mode: u32) -> Result<()> {
    // A partial write must never occupy an installation path or replace an existing file.
    let mut file = NamedTempFile::new_in(path.parent().context("Missing parent directory")?)?;
    file.write_all(content)?;
    persist(file, path, mode)
}

fn persist(file: NamedTempFile, path: &Path, mode: u32) -> Result<()> {
    file.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    file.as_file().sync_all()?;
    file.persist_noclobber(path)
        .with_context(|| format!("Cannot create {}", path.display()))?;
    Ok(())
}

pub fn copy_binary() -> Result<()> {
    let mut dst = NamedTempFile::new_in(PROGRAM)?;
    std::io::copy(&mut fs::File::open(std::env::current_exe()?)?, &mut dst)?;
    persist(dst, Path::new(BIN), 0o755)
}

pub fn private_dir(path: &Path) -> Result<()> {
    if !exists(path)? {
        fs::DirBuilder::new().mode(0o700).create(path)?;
    }
    check_dir(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

// A data volume can remain mounted after purge. Leave unrelated entries intact.
pub fn remove_empty(path: &Path) -> Result<()> {
    match fs::remove_dir(path) {
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::DirectoryNotEmpty | std::io::ErrorKind::ResourceBusy
            ) =>
        {
            println!("Kept directory {}", path.display());
            Ok(())
        }
        other => Ok(other?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_files_are_preserved() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("config.toml");
        create(&file, b"user content", 0o600)?;
        assert!(create(&file, b"overwrite", 0o600).is_err());
        assert_eq!(fs::read(file)?, b"user content");
        std::os::unix::fs::symlink(dir.path().join("absent"), dir.path().join(MARKER))?;
        assert!(marked(dir.path()).is_err());
        Ok(())
    }
}
