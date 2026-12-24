//! One-time upgrade from the split installation. A data backup contains none
//! of these host resources, so restoring it always uses the normal installer.
use super::{
    changes::Changes,
    local,
    paths::{self, LINK, MARKER, SERVICE, UNIT},
};
use crate::cli::{BACKUP, BIN, LEGACY_PROGRAM};
use anyhow::{Result, ensure};
use std::{fs, path::Path};

pub(super) const LOCAL: &str = "/var/lib/pug";
const CACHE: &str = "/var/cache/pug";
const EXECUTABLE: &str = "/usr/local/lib/pug/pug";
const ROLLBACK: [&str; 2] = ["pug", "previous.json"];

// Either system entry can survive a partial repair. Match both when present
// so a missing CLI link never sends the old service to an empty local DB.
fn matches(link: &Path, unit: &Path) -> Result<bool> {
    let old_link = paths::exists(link)?
        .then(|| fs::read_link(link))
        .transpose()?
        .map(|target| target == Path::new(EXECUTABLE));
    let old_unit = if paths::exists(unit)? {
        paths::check_file(unit)?;
        Some(fs::read_to_string(unit)? == SERVICE.replace(BIN, EXECUTABLE))
    } else {
        None
    };
    if old_unit == Some(true) || old_link == Some(true) {
        ensure!(
            old_link != Some(false) && old_unit != Some(false),
            "Conflicting legacy Pug entries"
        );
        return Ok(true);
    }
    Ok(false)
}

pub(crate) fn active() -> Result<bool> {
    if !matches(Path::new(LINK), Path::new(UNIT))? {
        return Ok(false);
    }
    let program = Path::new(LEGACY_PROGRAM);
    paths::check_dir(program)?;
    paths::check_file(Path::new(EXECUTABLE))?;
    ensure!(
        paths::marked(program)?,
        "Unexpected legacy Pug installation"
    );
    Ok(true)
}

pub(super) fn stage(changes: &mut Changes) -> Result<()> {
    local::stage(Path::new(LOCAL), Path::new(local::DIR))?;
    changes.new_local_databases();
    let backup = Path::new(LEGACY_PROGRAM).join("backup");
    if paths::exists(&backup)? {
        paths::check_dir(&backup)?;
        // Old executables expect the split layout. Preserve their rollback
        // files for recovery separately from the new updater's active pair.
        let archive = Path::new(BACKUP).join("legacy");
        for name in ROLLBACK {
            let file = backup.join(name);
            if paths::exists(&file)? {
                paths::check_file(&file)?;
                changes.dir(Path::new(BACKUP), true)?;
                changes.dir(&archive, true)?;
                changes.copy(
                    &file,
                    &archive.join(name),
                    if name == "pug" { 0o700 } else { 0o600 },
                )?;
            }
        }
    }
    Ok(())
}

// Originals remain available for the previous unit throughout the trial.
// Only remove files claimed by the validated legacy installation.
pub(super) fn finish() -> Result<()> {
    local::clear(Path::new(LOCAL))?;
    let dir = Path::new(LEGACY_PROGRAM);
    let backup = dir.join("backup");
    if paths::exists(&backup)? {
        for name in ROLLBACK {
            let file = backup.join(name);
            if paths::exists(&file)? {
                fs::remove_file(file)?;
            }
        }
        paths::remove_empty(&backup)?;
    }
    fs::remove_file(EXECUTABLE)?;
    fs::remove_file(dir.join(MARKER))?;
    paths::remove_empty(dir)?;
    let cache = Path::new(CACHE);
    if paths::exists(cache)? {
        paths::check_dir(cache)?;
        paths::remove_empty(cache)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn restore_identifies_the_legacy_service_even_with_a_missing_link() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let unit = tmp.path().join("pug.service");
        let link = tmp.path().join("pug");
        assert!(!matches(&link, &unit)?);
        fs::write(&unit, SERVICE.replace(BIN, EXECUTABLE))?;
        assert!(matches(&link, &unit)?);
        symlink(EXECUTABLE, &link)?;
        assert!(matches(&link, &unit)?);
        fs::write(&unit, SERVICE)?;
        assert!(matches(&link, &unit).is_err());
        fs::remove_file(&unit)?;
        assert!(matches(&link, &unit)?);
        Ok(())
    }
}
