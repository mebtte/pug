use super::*;

#[cfg(target_os = "linux")]
pub(super) fn used(path: &Path, id: &str) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;

    // A mount can be removed or covered between reading mountinfo and sampling.
    let dev = fs::metadata(path).ok()?.dev();
    let actual = format!("{}:{}", libc::major(dev), libc::minor(dev));
    if id != actual {
        return None;
    }
    super::super::used_bytes(path)
}

// Btrfs assigns anonymous device numbers to subvolumes. Group them by the
// backing device set exposed by the filesystem, including multi-disk pools.
fn btrfs(sys: &Path, source: &str) -> Option<Vec<PathBuf>> {
    let source = Path::new(source);
    let name = source
        .canonicalize()
        .as_deref()
        .unwrap_or(source)
        .file_name()?
        .to_owned();
    for fs in fs::read_dir(sys.join("fs/btrfs")).ok()?.flatten() {
        let devices = fs.path().join("devices");
        if devices.join(&name).exists() {
            let mut paths = fs::read_dir(devices)
                .ok()?
                .map(|entry| entry.map(|e| e.path()))
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            paths.sort();
            return Some(paths);
        }
    }
    None
}

type Volumes<'a> = BTreeMap<Vec<PathBuf>, Vec<(PathBuf, &'a str)>>;

pub(super) fn volumes<'a>(sys: &Path, mounts: &'a [u8]) -> Volumes<'a> {
    let mut volumes = Volumes::new();
    for line in mounts
        .split(|&b| b == b'\n')
        .filter_map(|line| str::from_utf8(line).ok())
    {
        let mut fields = line.split_ascii_whitespace();
        let (Some(id), Some(path)) = (fields.nth(2), fields.nth(1)) else {
            continue;
        };
        let devices = if let Some((_, fs)) = line.split_once(" - btrfs ") {
            let Some(paths) = fs
                .split_ascii_whitespace()
                .next()
                .and_then(|source| btrfs(sys, source))
            else {
                continue;
            };
            paths
        } else if id.starts_with("0:") {
            continue;
        } else {
            vec![sys.join("dev/block").join(id)]
        };
        // A bind mount is an alternate path to the same filesystem. Decode
        // literal backslashes last to preserve names such as a literal "\040".
        let path = path
            .replace("\\040", " ")
            .replace("\\011", "\t")
            .replace("\\012", "\n")
            .replace("\\134", "\\");
        volumes.entry(devices).or_default().push((path.into(), id));
    }
    volumes
}
