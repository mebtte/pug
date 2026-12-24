//! The picker and the worker resolve a host path independently. A saved path
//! may point to another mount or a symlink by the time the schedule fires.
use crate::cli;
use serde::Serialize;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::{
    ffi::CString,
    fs::{self, File},
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

const LIMIT: usize = 200;
type Validation<T> = Result<T, &'static str>;

fn reserved(path: &Path) -> bool {
    [
        cli::ROOT,
        // Also reserve split installations during the one-time upgrade.
        cli::LEGACY_PROGRAM,
        "/var/cache/pug",
        "/var/lib/pug",
        "/var/lib/pug-task",
        "/var/lib/private/pug-task",
        "/proc",
        "/sys",
        "/dev",
    ]
    .iter()
    .any(|base| path.starts_with(base))
}

pub(crate) fn check_path(path: &str) -> Validation<()> {
    let dir = Path::new(path);
    if !dir.is_absolute()
        || path.len() >= 4096
        || path.chars().any(char::is_control)
        || dir.components().any(|c| c == Component::ParentDir)
    {
        return Err("请填写服务器上的绝对目录路径, 路径中请使用实际目录名");
    }
    if reserved(dir) {
        return Err("请选择 Pug 管理目录和系统设备目录以外的保存位置");
    }
    Ok(())
}

pub(super) struct Directory {
    pub path: PathBuf,
    handle: File,
}

impl Directory {
    pub fn open(path: &str) -> Validation<Self> {
        check_path(path)?;
        let mut dir = Self {
            path: PathBuf::from("/"),
            handle: File::open("/").map_err(|_| "无法访问服务器目录")?,
        };
        for component in Path::new(path).components() {
            if let Component::Normal(name) = component {
                // Follow each component relative to the open parent, never a
                // symlink substituted for a parent between checks.
                dir.handle = File::options()
                    .read(true)
                    .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                    .open(dir.pinned().join(name))
                    .map_err(|_| "请确认目录已存在, 可访问且路径中均为实际目录")?;
                dir.path.push(name);
            }
        }
        Ok(dir)
    }

    // Workers and CLI run on Linux. Keep the directory FD alive through
    // atomic publication, even if its original name is moved meanwhile.
    pub fn pinned(&self) -> PathBuf {
        #[cfg(target_os = "linux")]
        return PathBuf::from(format!("/proc/self/fd/{}", self.handle.as_raw_fd()));
        #[cfg(not(target_os = "linux"))]
        self.path.clone()
    }

    // Persist the newly published directory entry as well as its file data.
    pub fn sync(&self) -> std::io::Result<()> {
        self.handle.sync_all()
    }

    pub fn writable(&self) -> Validation<()> {
        let name = CString::new(self.pinned().as_os_str().as_bytes()).map_err(|_| "路径无效")?;
        // SAFETY: name is NUL-terminated and lives for the whole access call.
        if unsafe { libc::access(name.as_ptr(), libc::W_OK | libc::X_OK) } != 0 {
            return Err("请选择可写入的保存目录");
        }
        Ok(())
    }
}

pub(crate) fn validate_directory(path: &str) -> Validation<()> {
    Directory::open(path)?.writable()
}

#[derive(Serialize)]
pub(crate) struct Listing {
    path: PathBuf,
    directories: Vec<String>,
    selectable: bool,
    truncated: bool,
}

pub(crate) fn list(path: &str) -> Validation<Listing> {
    let dir = Directory::open(path)?;
    let mut directories = Vec::new();
    let mut truncated = false;
    for entry in fs::read_dir(dir.pinned()).map_err(|_| "无法读取目录")? {
        let entry = entry.map_err(|_| "无法读取目录")?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.')
            || name.chars().any(char::is_control)
            || !entry.file_type().is_ok_and(|kind| kind.is_dir())
            || reserved(&dir.path.join(&name))
        {
            continue;
        }
        if directories.len() == LIMIT {
            truncated = true;
            break;
        }
        directories.push(name);
    }
    directories.sort();
    Ok(Listing {
        selectable: dir.writable().is_ok(),
        path: dir.path,
        directories,
        truncated,
    })
}
