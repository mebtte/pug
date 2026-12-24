use super::Disk;
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

mod mounts;
#[cfg(test)]
mod tests;

#[cfg(target_os = "linux")]
pub(super) fn read() -> Vec<Disk> {
    let mounts = fs::read("/proc/self/mountinfo").unwrap_or_default();
    read_at(Path::new("/sys"), &mounts, mounts::used)
}

fn physical(entry: fs::DirEntry) -> Option<Disk> {
    let path = entry.path();
    let name = entry.file_name().into_string().ok()?;
    // /sys/block lists whole devices. A hardware link distinguishes them from
    // loop, RAM and device-mapper nodes. SCSI type 5 denotes optical media.
    let device = path.join("device");
    if !device.exists()
        || fs::read_to_string(device.join("type")).is_ok_and(|ty| ty.trim() == "5")
        || (name.starts_with("mmcblk") && name.contains("boot"))
    {
        return None;
    }
    // Linux reports size in 512-byte sectors even on 4K drives.
    let sectors: u64 = fs::read_to_string(path.join("size"))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    let total = sectors.checked_mul(512)?;
    (total > 0).then_some(Disk {
        name,
        total,
        used: None,
    })
}

// Follow partitions and stacked devices (e.g. LVM over dm-crypt) to whole disks.
fn roots(mut paths: Vec<PathBuf>) -> (HashSet<String>, bool) {
    let mut seen = HashSet::new();
    let mut names = HashSet::new();
    let mut complete = true;
    while let Some(path) = paths.pop() {
        let Ok(mut disk) = path.canonicalize() else {
            complete = false;
            continue;
        };
        if disk.join("partition").exists() {
            disk.pop();
        }
        if !seen.insert(disk.clone()) {
            continue;
        }
        let Ok(slaves) = fs::read_dir(disk.join("slaves")) else {
            complete = false;
            continue;
        };
        let mut slaves = slaves.peekable();
        if slaves.peek().is_none()
            && let Some(name) = disk.file_name().and_then(|n| n.to_str())
        {
            names.insert(name.to_owned());
        }
        for slave in slaves {
            match slave {
                Ok(entry) => paths.push(entry.path()),
                Err(_) => complete = false,
            }
        }
    }
    (names, complete)
}

fn read_at(sys: &Path, mounts: &[u8], used: impl Fn(&Path, &str) -> Option<u64>) -> Vec<Disk> {
    let Ok(entries) = fs::read_dir(sys.join("block")) else {
        return Vec::new();
    };
    let mut disks: BTreeMap<_, _> = entries
        .flatten()
        .filter_map(physical)
        .map(|disk| (disk.name.clone(), disk))
        .collect();
    let mut unknown = HashSet::new();
    for (volume, paths) in mounts::volumes(sys, mounts) {
        let (names, complete) = roots(volume);
        // A shared volume reports one filesystem-wide figure. Assign it only
        // when every branch leads to the same disk, including multiple partitions.
        if !complete || names.len() > 1 {
            unknown.extend(names);
            continue;
        }
        let Some(disk) = names.iter().next().and_then(|name| disks.get_mut(name)) else {
            continue;
        };
        let bytes = paths.iter().find_map(|(path, id)| used(path, id));
        match bytes.and_then(|n| disk.used.unwrap_or(0).checked_add(n)) {
            Some(sum) if sum <= disk.total => disk.used = Some(sum),
            _ => {
                unknown.insert(disk.name.clone());
            }
        }
    }
    for name in unknown {
        if let Some(disk) = disks.get_mut(&name) {
            disk.used = None;
        }
    }
    disks.into_values().collect()
}
