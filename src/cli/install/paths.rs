use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
};
use tempfile::NamedTempFile;

use super::super::ROOT;

pub const UNIT: &str = "/etc/systemd/system/pug.service";
pub const LINK: &str = "/usr/local/bin/pug";
pub const BIN: &str = "/opt/pug/pug";
pub const SERVICE: &str = include_str!("pug.service");
const MARKER: &str = ".pug-install";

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

pub fn prepare() -> Result<bool> {
    let root = Path::new(ROOT);
    if root.symlink_metadata().is_ok() {
        check_root(root)?;
        return Ok(false);
    }
    fs::create_dir(root)?;
    create(&root.join(MARKER), b"Pug\n", 0o600)?;
    Ok(true)
}

// Avoid claiming directories or service files belonging to another program.
pub fn check_root(root: &Path) -> Result<()> {
    let meta = root.symlink_metadata().context("Pug is not installed")?;
    ensure!(
        meta.is_dir()
            && meta.uid() == 0
            && meta.mode() & 0o022 == 0
            && fs::read(root.join(MARKER)).is_ok_and(|m| m == b"Pug\n"),
        "Unmanaged or unsafe installation directory: {}",
        root.display()
    );
    Ok(())
}

pub fn verify_installed() -> Result<()> {
    ensure!(
        Path::new(BIN).symlink_metadata()?.is_file()
            && fs::read_link(LINK).is_ok_and(|p| p == Path::new(BIN))
            && fs::read_to_string(UNIT).is_ok_and(|s| s == SERVICE),
        "Check the installed executable, CLI link and pug.service before continuing"
    );
    Ok(())
}

pub fn preflight() -> Result<()> {
    for file in [UNIT, LINK, BIN] {
        ensure!(
            Path::new(file).symlink_metadata().is_err(),
            "Path already in use: {file}"
        );
    }
    Ok(())
}

pub fn copy_binary() -> Result<()> {
    let mut dst = NamedTempFile::new_in(ROOT)?;
    std::io::copy(&mut fs::File::open(std::env::current_exe()?)?, &mut dst)?;
    persist(dst, Path::new(BIN), 0o755)
}

pub fn private_dir(name: &str) -> Result<()> {
    let path = Path::new(ROOT).join(name);
    if !path.try_exists()? {
        fs::create_dir(&path)?;
    }
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.uid() == 0,
        "Unsafe directory: {}",
        path.display()
    );
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreign_files_are_preserved() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(check_root(dir.path()).is_err());
        let file = dir.path().join("config.toml");
        create(&file, b"user content", 0o600)?;
        assert!(create(&file, b"overwrite", 0o600).is_err());
        assert_eq!(fs::read(file)?, b"user content");
        Ok(())
    }
}
