//! Only claim host resources created by Pug.
use super::paths::{self, LINK, SERVICE, UNIT};
use crate::cli::{BACKUP, BIN, CACHE, PROGRAM};
use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};

// A missing link or unit can be repaired. Check the exact target and content
// before treating either existing entry as part of this installation.
fn check_link(path: &Path) -> Result<bool> {
    if !paths::exists(path)? {
        return Ok(false);
    }
    ensure!(
        fs::read_link(path)? == Path::new(BIN),
        "Unexpected CLI link at {}",
        path.display()
    );
    Ok(true)
}

fn check_unit(path: &Path) -> Result<bool> {
    if !paths::exists(path)? {
        return Ok(false);
    }
    paths::check_file(path)?;
    ensure!(
        fs::read_to_string(path)? == SERVICE,
        "Unexpected service at {}",
        path.display()
    );
    Ok(true)
}

pub struct Program {
    pub binary: bool,
    pub link: bool,
    pub unit: bool,
    pub legacy: bool,
}

impl Program {
    pub fn inspect() -> Result<Self> {
        let dir = Path::new(PROGRAM);
        let managed = paths::exists(dir)?;
        let legacy = super::legacy::active()?;
        ensure!(!(managed && legacy), "Conflicting Pug installations");
        if managed {
            paths::check_dir(dir)?;
            ensure!(
                paths::marked(dir)?,
                "Unmanaged installation directory: {PROGRAM}"
            );
        }
        let binary = paths::exists(Path::new(BIN))?;
        if binary {
            paths::check_file(Path::new(BIN))?;
        }
        for dir in [Path::new(BACKUP), Path::new(CACHE)] {
            if paths::exists(dir)? {
                paths::check_dir(dir)?;
                ensure!(
                    managed || fs::read_dir(dir)?.next().is_none(),
                    "Directory already in use: {}",
                    dir.display()
                );
            }
        }
        let (link, unit) = if legacy {
            (
                paths::exists(Path::new(LINK))?,
                paths::exists(Path::new(UNIT))?,
            )
        } else {
            (check_link(Path::new(LINK))?, check_unit(Path::new(UNIT))?)
        };
        // A copied installation tree can contain another host's executable,
        // account sessions and historical data. Never delegate to it on import.
        ensure!(
            link || unit || !managed,
            "Extract a Pug backup into an empty /opt/pug before installing"
        );
        Ok(Self {
            binary,
            link,
            unit,
            legacy,
        })
    }

    pub fn absent(&self) -> bool {
        !self.binary && !self.link && !self.unit
    }

    pub fn complete(&self) -> bool {
        self.binary && self.link && self.unit
    }
}

pub fn service_state(action: &str) -> Result<bool> {
    Ok(Command::new("/usr/bin/systemctl")
        .args([action, "--quiet", "pug.service"])
        .status()?
        .success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn repair_accepts_only_missing_or_managed_units_and_links() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let unit = dir.path().join("pug.service");
        let link = dir.path().join("pug");
        assert!(!check_link(&link)?);
        assert!(!check_unit(&unit)?);
        symlink(BIN, &link)?;
        fs::write(&unit, SERVICE)?;
        assert!(check_link(&link)?);
        assert!(check_unit(&unit)?);
        assert!(SERVICE.contains(&format!("ExecStart={BIN} serve")));
        fs::write(&unit, SERVICE.replace(BIN, "/usr/bin/other"))?;
        assert!(check_unit(&unit).is_err());
        let other = dir.path().join("other");
        symlink("/usr/bin/other", &other)?;
        assert!(check_link(&other).is_err());
        assert!(check_unit(&other).is_err());
        Ok(())
    }
}
