//! Portable state is identified by the configuration and account database.
//! The installation marker belongs to the host, never to a new data volume.
use super::paths;
use anyhow::Result;
use std::{fs, path::Path};

pub fn check_root(root: &Path) -> Result<()> {
    paths::check_dir(root)?;
    paths::check_file(&root.join("config.toml"))?;
    let data = root.join("data");
    paths::check_dir(&data)?;
    paths::check_file(&data.join("pug.db"))?;
    for name in ["pug.db-wal", "pug.db-shm", "pug.db-journal"] {
        let path = data.join(name);
        if paths::exists(&path)? {
            paths::check_file(&path)?;
        }
    }
    Ok(())
}

pub fn fresh(root: &Path) -> Result<bool> {
    if !paths::exists(root)? {
        return Ok(true);
    }
    paths::check_dir(root)?;
    // An empty directory (including an empty mounted volume) is a first install.
    // An incomplete backup must never generate a replacement administrator.
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_name() != "lost+found" || !entry.file_type()?.is_dir() {
            check_root(root)?;
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests;
