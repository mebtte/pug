mod restore;

use super::*;
use std::os::unix::fs::symlink;

#[test]
fn restored_data_needs_both_files_and_no_host_marker() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    assert!(fresh(root)?);
    fs::write(root.join("config.toml"), "[http]")?;
    assert!(fresh(root).is_err());
    fs::create_dir(root.join("data"))?;
    fs::write(root.join("data/pug.db"), b"database")?;
    assert!(!fresh(root)?);
    symlink(root.join("config.toml"), root.join("data/pug.db-wal"))?;
    assert!(fresh(root).is_err());
    Ok(())
}

#[test]
fn reject_foreign_or_linked_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(root.join("user-file"), [])?;
    assert!(fresh(root).is_err());
    fs::write(root.join("config.toml"), [])?;
    symlink(root, root.join("data"))?;
    assert!(fresh(root).is_err());
    Ok(())
}
