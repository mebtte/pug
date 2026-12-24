use serde::Serialize;
#[cfg(any(target_os = "linux", all(target_os = "macos", debug_assertions)))]
use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt, path::Path};

#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(all(target_os = "macos", debug_assertions))]
mod macos;

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(super) struct Disk {
    name: String,
    total: u64,
    used: Option<u64>,
}

pub(super) fn read() -> Vec<Disk> {
    #[cfg(target_os = "linux")]
    return linux::read();
    #[cfg(all(target_os = "macos", debug_assertions))]
    return macos::read();
    #[cfg(not(any(target_os = "linux", all(target_os = "macos", debug_assertions))))]
    Vec::new()
}

#[cfg(any(target_os = "linux", all(target_os = "macos", debug_assertions)))]
fn used_bytes(path: &Path) -> Option<u64> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stats = MaybeUninit::uninit();
    // SAFETY: statvfs fills the output on success and the path stays valid for the call.
    let stats = unsafe {
        if libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) != 0 {
            return None;
        }
        stats.assume_init()
    };
    // f_bfree includes reserved blocks, matching the used column in df on Linux.
    let blocks = stats.f_blocks.checked_sub(stats.f_bfree)?;
    #[cfg(target_os = "macos")]
    let blocks = u64::from(blocks);
    blocks.checked_mul(stats.f_frsize)
}
