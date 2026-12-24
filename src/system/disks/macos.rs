//! Physical drives for local macOS previews.
use super::{Disk, used_bytes};
use serde_json::Value;
use std::{
    path::Path,
    process::{Command, Stdio},
};

fn list(kind: &str) -> Option<Vec<Value>> {
    let mut source = Command::new("/usr/sbin/diskutil")
        .args(["list", "-plist", kind])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let json = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(source.stdout.take()?)
        .output();
    let status = source.wait().ok()?;
    let json = json.ok()?;
    if !status.success() || !json.status.success() {
        return None;
    }
    let mut report: Value = serde_json::from_slice(&json.stdout).ok()?;
    Some(std::mem::take(
        report.get_mut("AllDisksAndPartitions")?.as_array_mut()?,
    ))
}

pub(super) fn read() -> Vec<Disk> {
    let Some(drives) = list("physical") else {
        return Vec::new();
    };
    collect(&drives, &list("virtual").unwrap_or_default(), used_bytes)
}

fn entries(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn collect(
    drives: &[Value],
    virtuals: &[Value],
    usage: impl Fn(&Path) -> Option<u64>,
) -> Vec<Disk> {
    let mut disks = Vec::new();
    for drive in drives {
        let (Some(name), Some(total @ 1..)) =
            (drive["DeviceIdentifier"].as_str(), drive["Size"].as_u64())
        else {
            continue;
        };
        let devices = std::iter::once(drive).chain(entries(&drive["Partitions"]));
        let mut mounts = devices
            .clone()
            .filter_map(|d| d["MountPoint"].as_str())
            .collect::<Vec<_>>();
        let mut shared = false;
        for container in virtuals {
            let stores = entries(&container["APFSPhysicalStores"]);
            let owns = |store: &Value| {
                devices
                    .clone()
                    .any(|d| d["DeviceIdentifier"] == store["DeviceIdentifier"])
            };
            // Every APFS volume reports the space used by its entire container.
            if stores.iter().any(owns)
                && let Some(path) = entries(&container["APFSVolumes"])
                    .iter()
                    .find_map(|v| v["MountPoint"].as_str())
            {
                shared |= !stores.iter().all(owns);
                mounts.push(path);
            }
        }
        let used = if shared || mounts.is_empty() {
            None
        } else {
            mounts
                .into_iter()
                .try_fold(0_u64, |sum, path| sum.checked_add(usage(Path::new(path))?))
        };
        disks.push(Disk {
            name: name.to_owned(),
            total,
            used: used.filter(|value| *value <= total),
        });
    }
    disks.sort_by(|a, b| a.name.cmp(&b.name));
    disks
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn restore_preview_counts_mounted_apfs_containers_once_per_physical_drive() {
        let drives = [
            json!({"DeviceIdentifier":"disk5", "Size":40}),
            json!({"DeviceIdentifier":"disk0", "Size":100, "Partitions":[
                {"DeviceIdentifier":"disk0s1"}, {"DeviceIdentifier":"disk0s2", "MountPoint":"/data"}
            ]}),
        ];
        let virtuals = [
            json!({"APFSPhysicalStores":[{"DeviceIdentifier":"disk0s1"}],
                "APFSVolumes":[{}, {"MountPoint":"/"}, {"MountPoint":"/System/Volumes/Data"}]}),
            json!({"DeviceIdentifier":"disk2", "MountPoint":"/image"}),
        ];
        let disks = collect(&drives, &virtuals, |path| match path.to_str()? {
            "/" => Some(45),
            "/data" => Some(12),
            _ => unreachable!(),
        });
        assert_eq!(disks.len(), 2);
        assert_eq!(
            disks[0],
            Disk {
                name: "disk0".into(),
                total: 100,
                used: Some(57)
            }
        );
        assert_eq!(disks[1].used, None);
    }

    #[test]
    fn preview_keeps_usage_unknown_for_shared_containers() {
        let drives = [
            json!({"DeviceIdentifier":"disk0", "Size":100, "MountPoint":"/data"}),
            json!({"DeviceIdentifier":"disk1", "Size":100}),
        ];
        let virtuals = [json!({
            "APFSPhysicalStores":[{"DeviceIdentifier":"disk0"}, {"DeviceIdentifier":"disk1"}],
            "APFSVolumes":[{"MountPoint":"/shared"}]
        })];
        let disks = collect(&drives, &virtuals, |_| Some(10));
        assert_eq!(disks.len(), 2);
        assert!(disks.iter().all(|disk| disk.used.is_none()));
    }

    #[test]
    #[ignore = "requires access to macOS Disk Arbitration"]
    fn preview_reads_physical_drives() {
        assert!(read().iter().any(|disk| disk.used.is_some_and(|n| n > 0)));
    }
}
