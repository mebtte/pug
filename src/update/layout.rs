//! A release installed by the previous updater can still roll back before
//! the next install migrates the executable and host databases together.
use std::{
    io,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyhow::{Result, ensure};

use crate::cli::{BACKUP, PROGRAM, check_dir, check_file};

pub(super) struct Layout {
    pub program: PathBuf,
    pub backup: PathBuf,
}

impl Layout {
    pub fn current() -> Self {
        Self {
            program: PROGRAM.into(),
            backup: BACKUP.into(),
        }
    }

    pub fn legacy(program: &Path) -> Self {
        Self {
            program: program.to_owned(),
            backup: program.join("backup"),
        }
    }

    #[cfg(test)]
    pub fn test(root: &Path) -> Result<Self> {
        let paths = Self {
            program: root.join("bin"),
            backup: root.join("backup"),
        };
        crate::cli::private_dir(&paths.program)?;
        crate::cli::private_dir(&paths.backup)?;
        Ok(paths)
    }

    pub fn ensure_installed(&self) -> Result<()> {
        self.check()?;
        let binary = self.program.join("pug");
        check_file(&binary)?;
        // Compare versions against the executable that will actually be replaced.
        ensure!(
            std::env::current_exe()?.canonicalize()? == binary.canonicalize()?,
            "Run the installed {} executable",
            binary.display()
        );
        Ok(())
    }

    pub fn check(&self) -> Result<()> {
        // The hard link and every atomic rename must stay on the installation
        // filesystem, with distinct destinations for both executables.
        check_dir(&self.program)?;
        check_dir(&self.backup)?;
        let installed = self.program.metadata()?;
        let rollback = self.backup.metadata()?;
        ensure!(
            installed.dev() == rollback.dev() && installed.ino() != rollback.ino(),
            "Program and rollback directories must be distinct and share a filesystem"
        );
        for name in ["pug", "previous.json"] {
            let path = self.backup.join(name);
            match path.symlink_metadata() {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
                Ok(_) => check_file(&path)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
    };

    #[test]
    fn installation_paths_match_the_cli() {
        let layout = Layout::current();
        assert_eq!(layout.program.join("pug"), Path::new(crate::cli::BIN));
        assert_eq!(layout.backup, Path::new(crate::cli::ROOT).join("backup"));
    }

    #[test]
    fn rejects_aliases_and_unusable_rollback_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Layout::test(dir.path())?;
        paths.check()?;
        let check = |program: &Path, backup: &Path| {
            Layout {
                program: program.to_owned(),
                backup: backup.to_owned(),
            }
            .check()
        };
        let alias = dir.path().join("alias");
        symlink(&paths.backup, &alias)?;
        assert!(check(&paths.program, &paths.program).is_err());
        assert!(check(&paths.program, &alias).is_err());
        assert!(check(&alias, &paths.backup).is_err());
        fs::set_permissions(&paths.backup, fs::Permissions::from_mode(0o777))?;
        assert!(paths.check().is_err());
        fs::set_permissions(&paths.backup, fs::Permissions::from_mode(0o700))?;
        symlink(paths.program.join("pug"), paths.backup.join("pug"))?;
        assert!(paths.check().is_err());
        fs::remove_file(paths.backup.join("pug"))?;
        fs::create_dir(paths.backup.join("previous.json"))?;
        assert!(paths.check().is_err());
        Ok(())
    }
}
