//! Record each completed step, so a failed install removes only its own
//! additions and can put the previous service back into operation.
use super::{
    paths::{self, LINK, MARKER, SERVICE, UNIT},
    program::Program,
};
use crate::cli::{BIN, CACHE, PROGRAM, manage::systemctl};
use anyhow::Result;
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, symlink},
    path::{Path, PathBuf},
};

enum Undo {
    File(PathBuf),
    Directory(PathBuf),
    NewDatabase(PathBuf),
    NewLocalDatabases,
    StopService,
    Systemctl(&'static [&'static str]),
}

#[derive(Default)]
pub struct Changes(Vec<Undo>);

impl Changes {
    pub fn create(&mut self, path: &Path, contents: &[u8], mode: u32) -> Result<()> {
        paths::create(path, contents, mode)?;
        self.0.push(Undo::File(path.to_owned()));
        Ok(())
    }

    pub fn dir(&mut self, path: &Path, private: bool) -> Result<()> {
        let exists = paths::exists(path)?;
        if private {
            paths::private_dir(path)?;
        } else if !exists {
            fs::DirBuilder::new().mode(0o755).create(path)?;
        }
        if !exists {
            self.0.push(Undo::Directory(path.to_owned()));
        }
        Ok(())
    }

    pub fn new_database(&mut self, path: &Path) {
        self.0.push(Undo::NewDatabase(path.to_owned()));
    }

    pub fn new_local_databases(&mut self) {
        self.0.push(Undo::NewLocalDatabases);
    }

    pub fn stop_for_repair(&mut self) -> Result<()> {
        systemctl(&["stop", "pug.service"])?;
        self.0.push(Undo::Systemctl(&["start", "pug.service"]));
        Ok(())
    }

    pub fn install_program(&mut self, program: &Program) -> Result<()> {
        let dir = Path::new(PROGRAM);
        if !paths::exists(dir)? {
            fs::create_dir_all("/usr/local/lib")?;
            self.dir(dir, false)?;
            self.create(&dir.join(MARKER), b"Pug\n", 0o600)?;
        }
        self.dir(&dir.join("backup"), true)?;
        self.dir(Path::new(CACHE), true)?;
        if !program.binary {
            paths::copy_binary()?;
            self.0.push(Undo::File(BIN.into()));
        }
        if !program.link {
            fs::create_dir_all("/usr/local/bin")?;
            symlink(BIN, LINK)?;
            self.0.push(Undo::File(LINK.into()));
        }
        if !program.unit {
            self.0.push(Undo::Systemctl(&["daemon-reload"]));
            self.create(Path::new(UNIT), SERVICE.as_bytes(), 0o644)?;
            systemctl(&["daemon-reload"])?;
        }
        Ok(())
    }

    pub fn start(&mut self, running: bool, enabled: bool) -> Result<()> {
        if !enabled {
            self.0.push(Undo::Systemctl(&["disable", "pug.service"]));
            systemctl(&["enable", "pug.service"])?;
        }
        if !running {
            self.0.push(Undo::StopService);
            systemctl(&["start", "pug.service"])?;
        }
        Ok(())
    }

    pub fn undo(self) -> Result<()> {
        self.rollback(systemctl)
    }

    fn rollback(self, run: impl Fn(&[&str]) -> Result<()>) -> Result<()> {
        let mut result = Ok(());
        for step in self.0.into_iter().rev() {
            // Never remove files underneath a live service. Other failures,
            // such as a daemon-reload error, still allow independent cleanup.
            let action = match step {
                Undo::StopService => {
                    run(&["stop", "pug.service"])?;
                    continue;
                }
                Undo::File(path) => fs::remove_file(path).map_err(Into::into),
                Undo::Directory(path) => paths::remove_empty(&path),
                Undo::NewDatabase(path) => remove_database(&path),
                Undo::NewLocalDatabases => super::local::purge(),
                Undo::Systemctl(args) => run(args),
            };
            result = result.and(action);
        }
        result
    }
}

fn remove_database(path: &Path) -> Result<()> {
    for suffix in ["-shm", "-wal", "-journal", ""] {
        let mut file = path.as_os_str().to_owned();
        file.push(suffix);
        if paths::exists(Path::new(&file))? {
            fs::remove_file(file)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_reload_still_cleans_up_only_new_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let data = tmp.path().join("data");
        let mut changes = Changes::default();
        changes.dir(&data, true)?;
        changes.new_database(&data.join("pug.db"));
        for name in ["pug.db", "pug.db-wal", "other"] {
            fs::write(data.join(name), "value")?;
        }
        changes.0.push(Undo::Systemctl(&["daemon-reload"]));
        assert!(
            changes
                .rollback(|_| anyhow::bail!("reload failed"))
                .is_err()
        );
        assert!(!data.join("pug.db").exists() && !data.join("pug.db-wal").exists());
        assert_eq!(fs::read_to_string(data.join("other"))?, "value");
        Ok(())
    }
}
