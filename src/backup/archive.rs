use super::Destination;
use anyhow::{Context, Result, ensure};
use std::{
    fs::Permissions,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Stdio,
};
use tempfile::NamedTempFile;
use tokio::process::Command;

// Replace only a regular archive owned by the worker. In particular, never
// follow a symlink or remove it to make space for a backup.
fn previous_archive(path: &Path, display: &Path) -> Result<bool> {
    let info = match path.symlink_metadata() {
        Ok(info) => info,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    ensure!(
        info.is_file() && info.uid() == unsafe { libc::geteuid() },
        "请检查同名备份文件的类型和所有者"
    );
    // If the original mount moved, keep its last known good archive intact.
    let current = display
        .symlink_metadata()
        .context("保存位置已变更, 请检查备份目录")?;
    ensure!(
        current.dev() == info.dev() && current.ino() == info.ino(),
        "保存位置已变更, 请检查备份目录"
    );
    Ok(true)
}

pub(super) async fn publish(stage: &Path, target: Destination) -> Result<PathBuf> {
    let dir = target.directory.pinned();
    let path = dir.join(&target.filename);
    let display = target.directory.path.join(&target.filename);
    let output = NamedTempFile::new_in(&dir).context("无法在保存目录创建临时归档")?;
    let file = output.as_file();
    file.set_permissions(Permissions::from_mode(0o600))?;
    let meta = file.metadata()?;
    ensure!(
        meta.mode() & 0o777 == 0o600 && meta.uid() == unsafe { libc::geteuid() },
        "保存目录需要支持私有文件权限 (0600)"
    );

    // No caller-controlled strings are passed to tar. A failed compressor
    // leaves only the private temporary file, which is removed on drop.
    let status = Command::new("/usr/bin/tar")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("COPYFILE_DISABLE", "1")
        .args(["-czf", "-", "pug"])
        .current_dir(stage)
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .context("无法启动 tar, 请检查 tar 和 gzip")?;
    ensure!(
        status.success() && file.metadata()?.len() > 0,
        "归档失败, 请检查磁盘空间和 gzip"
    );
    file.sync_all()?;
    // Stage on the same filesystem. A single rename replaces a task's last
    // completed archive only after compression and sync have both succeeded.
    let published = if target.replace && previous_archive(&path, &display)? {
        let staged = output.path().symlink_metadata()?;
        ensure!(
            staged.dev() == meta.dev() && staged.ino() == meta.ino(),
            "临时归档已变更, 请检查保存目录"
        );
        output.persist(&path)
    } else {
        output.persist_noclobber(&path)
    };
    published
        .map_err(|err| err.error)
        .with_context(|| format!("无法保存 {}, 请核对文件名和目录权限", display.display()))?;
    target
        .directory
        .sync()
        .context("归档已写入, 请检查保存目录的同步状态")?;
    // A mount or directory can move during compression. Only report success
    // if the displayed path still leads to the actual file that we wrote.
    let saved = display
        .symlink_metadata()
        .context("保存位置已变更, 请检查备份目录")?;
    ensure!(
        saved.dev() == meta.dev() && saved.ino() == meta.ino(),
        "备份文件已变更, 请检查保存位置"
    );
    Ok(display)
}
