//! One atomic, host-local result. A lock on the running snapshot dies with
//! the worker, including across power loss or an interrupted systemd unit.
use std::{
    fs::{File, TryLockError},
    os::unix::fs::MetadataExt,
    path::Path,
};

use anyhow::{Result, ensure};
use tempfile::NamedTempFile;

use super::{CACHE, Job, State, cli};

const FILE: &str = "web-update.json";

impl Job {
    pub(crate) fn status() -> Result<Option<Self>> {
        Self::read(Path::new(CACHE))
    }

    pub(super) fn read(root: &Path) -> Result<Option<Self>> {
        if !root.try_exists()? {
            return Ok(None);
        }
        cli::check_dir(root)?;
        let path = root.join(FILE);
        while path.try_exists()? {
            cli::check_file(&path)?;
            let file = File::open(&path)?;
            let mut job: Job = serde_json::from_reader(&file)?;
            if job.state == State::Running {
                match file.try_lock_shared() {
                    Err(TryLockError::WouldBlock) => (),
                    Err(e) => return Err(e.into()),
                    Ok(()) => {
                        // A final snapshot may have replaced the file while
                        // we were reading it. Prefer that committed result.
                        if path.metadata()?.ino() != file.metadata()?.ino() {
                            continue;
                        }
                        job.state = State::Unknown;
                    }
                }
            }
            return Ok(Some(job));
        }
        Ok(None)
    }

    pub(super) fn ensure_new(&self, root: &Path) -> Result<()> {
        if let Some(last) = Self::read(root)? {
            ensure!(
                last.id != self.id && last.state != State::Running,
                cli::lock::Busy
            );
        }
        Ok(())
    }

    fn publish(&self, root: &Path) -> Result<File> {
        let file = NamedTempFile::new_in(root)?;
        file.as_file().try_lock()?;
        serde_json::to_writer(file.as_file(), self)?;
        file.as_file().sync_all()?;
        Ok(file.persist(root.join(FILE))?)
    }

    pub(super) async fn track<T>(
        mut self,
        root: &Path,
        run: impl AsyncFnOnce() -> Result<T>,
    ) -> Result<T> {
        let _running = self.publish(root)?;
        let result = run().await;
        self.state = if result.is_ok() {
            State::Succeeded
        } else {
            State::Failed
        };
        // A full cache volume after activation must not change the outcome
        // recorded in the audit log. Readers will see an unlocked snapshot.
        if let Err(error) = self.publish(root) {
            eprintln!("Cannot record Web update status: {error:#}");
        }
        result
    }
}
