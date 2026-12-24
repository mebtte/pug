//! One online backup implementation for the CLI and the built-in task.
mod archive;
mod directory;
mod filename;
mod snapshot;
#[cfg(test)]
mod tests;

use crate::cli;
use anyhow::{Context, Result, ensure};
use directory::Directory;
use std::path::{Path, PathBuf};

pub(crate) use directory::{Listing, check_path, list, validate_directory};
pub(crate) use filename::{check_filename, normalize_filename};

struct Destination {
    directory: Directory,
    filename: String,
    replace: bool,
}

impl Destination {
    fn open(directory: &str) -> Result<Directory> {
        let directory = Directory::open(directory).map_err(anyhow::Error::msg)?;
        directory.writable().map_err(anyhow::Error::msg)?;
        Ok(directory)
    }

    fn for_task(directory: &str, task_key: &str, filename: &str) -> Result<Self> {
        // The portable key survives edits and restores. Validate it before
        // using it in a root-owned filename, even for a restored database.
        ensure!(
            task_key.len() == 32
                && task_key
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "备份任务标识无效"
        );
        let filename = if filename.is_empty() {
            format!("pug-task-{task_key}.tar.gz")
        } else {
            normalize_filename(filename).map_err(anyhow::Error::msg)?
        };
        Ok(Self {
            directory: Self::open(directory)?,
            filename,
            replace: true,
        })
    }

    fn new(directory: &str, filename: Option<&str>) -> Result<Self> {
        let filename = match filename {
            Some(name) => {
                ensure!(
                    !name.chars().any(char::is_control),
                    "Invalid backup filename"
                );
                name.to_owned()
            }
            None => {
                // Distinguish repeated runs even on the same second or after
                // the system clock is set back.
                let stamp = jiff::Timestamp::now()
                    .strftime("%Y%m%d-%H%M%SZ")
                    .to_string();
                format!("pug-{stamp}-{:08x}.tar.gz", rand::random::<u32>())
            }
        };
        Ok(Self {
            directory: Self::open(directory)?,
            filename,
            replace: false,
        })
    }

    fn from_argument(path: &Path) -> Result<Self> {
        ensure!(!path.as_os_str().is_empty(), "Missing backup destination");
        let absolute = std::path::absolute(path)?;
        let path = absolute.to_str().context("Invalid backup path")?;
        if path.ends_with(".tar.gz") && !absolute.is_dir() {
            let parent = absolute.parent().context("Missing output directory")?;
            Self::new(
                parent.to_str().context("Invalid output directory")?,
                absolute.file_name().and_then(|name| name.to_str()),
            )
        } else {
            Self::new(path, None)
        }
    }
}

// The command dispatcher already holds the maintenance lock during the
// command and its audit entry. Workers acquire it independently of the panel.
pub(crate) async fn command(destination: &Path) -> Result<PathBuf> {
    create(
        Path::new(cli::ROOT),
        Destination::from_argument(destination)?,
    )
    .await
}

#[cfg(test)]
pub(crate) async fn backup_for_restore(root: &Path, destination: &Path) -> Result<PathBuf> {
    create(root, Destination::from_argument(destination)?).await
}

pub(crate) async fn run_task(directory: &str, task_key: &str, filename: &str) -> Result<PathBuf> {
    let _maintenance = cli::lock::maintenance()?;
    create(
        Path::new(cli::ROOT),
        Destination::for_task(directory, task_key, filename)?,
    )
    .await
}

async fn create(root: &Path, destination: Destination) -> Result<PathBuf> {
    cli::check_root(root)?;
    // Stage outside the live data directory. The archiver only sees the
    // checked portable files, never WALs, host databases or previous backups.
    let data = snapshot::capture(root).await?;
    archive::publish(data.path(), destination).await
}
