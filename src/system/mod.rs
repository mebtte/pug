mod disks;
mod monitor;
mod settings;
mod snapshot;
mod traffic;

pub(crate) use monitor::Monitor;
pub(crate) use settings::ACCESS as SETTINGS_LOCK;
pub use settings::{Conflict, Settings, apply, read};
pub use snapshot::Snapshot;
pub(crate) use traffic::{DailyTraffic, initialize as initialize_traffic};

pub(crate) fn unix_time() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// timedated updates this symlink immediately. Reading it avoids a D-Bus call per sample.
pub(crate) fn local_timezone() -> String {
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|path| {
            path.to_str()?
                .split_once("zoneinfo/")
                .map(|(_, zone)| zone.to_owned())
        })
        .unwrap_or_else(|| "UTC".to_owned())
}
