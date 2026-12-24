use super::*;
use std::os::unix::fs::symlink;

fn drive(sys: &Path, name: &str, id: &str, sectors: u64) -> PathBuf {
    let path = sys.join("block").join(name);
    fs::create_dir_all(path.join("device")).unwrap();
    fs::create_dir_all(path.join("slaves")).unwrap();
    fs::write(path.join("size"), sectors.to_string()).unwrap();
    link(sys, &path, id);
    path
}

fn link(sys: &Path, path: &Path, id: &str) {
    let dev = sys.join("dev/block");
    fs::create_dir_all(&dev).unwrap();
    symlink(path, dev.join(id)).unwrap();
}

fn partition(sys: &Path, drive: &Path, name: &str, id: &str) -> PathBuf {
    let path = drive.join(name);
    fs::create_dir(&path).unwrap();
    fs::write(path.join("partition"), "1").unwrap();
    link(sys, &path, id);
    path
}

fn virtual_disk(sys: &Path, name: &str, id: &str, sources: &[&Path]) -> PathBuf {
    let path = sys.join("block").join(name);
    let slaves = path.join("slaves");
    fs::create_dir_all(&slaves).unwrap();
    fs::write(path.join("size"), "100").unwrap();
    for source in sources {
        symlink(source, slaves.join(source.file_name().unwrap())).unwrap();
    }
    link(sys, &path, id);
    path
}

#[test]
fn restore_disks_use_target_hardware_and_count_each_filesystem_once() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source");
    drive(&source, "sda", "8:0", 20);
    let mounts = b"1 0 8:0 / / rw - ext4 /dev/sda rw";
    assert_eq!(
        read_at(&source, mounts, |_, _| Some(500)),
        [Disk {
            name: "sda".into(),
            total: 10240,
            used: Some(500)
        }]
    );

    let sys = dir.path().join("target");
    let disk = drive(&sys, "nvme0n1", "259:0", 80);
    partition(&sys, &disk, "nvme0n1p1", "259:1");
    let data = partition(&sys, &disk, "nvme0n1p2", "259:2");
    let encrypted = virtual_disk(&sys, "dm-1", "253:1", &[&data]);
    virtual_disk(&sys, "dm-0", "253:0", &[&encrypted]);
    virtual_disk(&sys, "loop0", "7:0", &[]);
    virtual_disk(&sys, "zram0", "252:0", &[]);
    drive(&sys, "sdb", "8:16", 30);
    drive(&sys, "sdc", "8:32", 0);
    let optical = drive(&sys, "sr0", "11:0", 50);
    fs::write(optical.join("device/type"), "5\n").unwrap();
    let mounts = br"1 0 0:1 / /run rw - tmpfs tmpfs rw
2 0 0:2 / /merged rw - overlay overlay rw
3 0 259:1 / /boot rw - ext4 /dev/nvme0n1p1 rw
4 0 253:0 / / rw - ext4 /dev/mapper/root rw
5 0 253:0 /data /copy rw - ext4 /dev/dm-0 rw
6 0 11:0 / /cdrom ro - iso9660 /dev/sr0 ro
7 0 7:0 / /snap ro - squashfs /dev/loop0 ro
8 0 252:0 / /ram rw - ext4 /dev/zram0 rw
9 0 0:5 / /remote rw - nfs server:/share rw";
    let result = read_at(&sys, mounts, |path, _| match path.to_str()? {
        "/boot" => Some(100),
        "/" => Some(2500),
        _ => panic!("unexpected mount: {path:?}"),
    });
    assert_eq!(
        result,
        [
            Disk {
                name: "nvme0n1".into(),
                total: 40960,
                used: Some(2600)
            },
            Disk {
                name: "sdb".into(),
                total: 15360,
                used: None
            },
        ]
    );
    assert!(
        read_at(&sys, b"", |_, _| unreachable!())
            .iter()
            .all(|disk| disk.used.is_none())
    );
}

#[test]
fn restore_shared_volume_keeps_each_capacity_and_marks_usage_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let sys = dir.path();
    let a = drive(sys, "sda", "8:0", 10);
    let b = drive(sys, "sdb", "8:16", 20);
    partition(sys, &a, "sda1", "8:1");
    let data = partition(sys, &a, "sda2", "8:2");
    virtual_disk(sys, "md0", "9:0", &[&data, &b]);
    let mounts = b"1 0 8:1 / /boot rw - ext4 /dev/sda1 rw
2 0 9:0 / / rw - ext4 /dev/md0 rw";
    let disks = read_at(sys, mounts, |_, id| {
        assert_eq!(id, "8:1");
        Some(400)
    });
    assert_eq!(disks.len(), 2);
    assert_eq!((disks[0].total, disks[1].total), (5120, 10240));
    assert!(disks.iter().all(|disk| disk.used.is_none()));
}

#[test]
fn btrfs_subvolumes_share_one_reading_and_can_use_an_alternate_mount() {
    let dir = tempfile::tempdir().unwrap();
    let sys = dir.path();
    let a = drive(sys, "vda", "252:0", 10);
    let devices = sys.join("fs/btrfs/pool/devices");
    fs::create_dir_all(&devices).unwrap();
    symlink(a, devices.join("vda")).unwrap();
    let mounts = br"1 0 0:30 /@ / rw - btrfs /dev/vda rw
2 0 0:31 /@home /home\040data rw - btrfs /dev/vda rw";
    let sample = |bytes| read_at(sys, mounts, |_, _| Some(bytes))[0].used;
    assert_eq!(sample(123), Some(123));
    assert_eq!(sample(0), Some(0));
    assert_eq!(sample(6000), None);
    let disks = read_at(sys, mounts, |path, _| {
        (path == Path::new("/home data")).then_some(200)
    });
    assert_eq!(disks[0].used, Some(200));
    assert_eq!(read_at(sys, mounts, |_, _| None)[0].used, None);

    let b = drive(sys, "vdb", "252:16", 10);
    symlink(b, devices.join("vdb")).unwrap();
    let disks = read_at(sys, mounts, |_, _| unreachable!());
    assert!(disks.iter().all(|disk| disk.used.is_none()));
}
