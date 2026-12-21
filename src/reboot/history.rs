use anyhow::Result;
use serde::Serialize;

#[cfg(any(target_os = "linux", test))]
mod events;
#[cfg(target_os = "linux")]
mod linux;

#[derive(Debug, Eq, PartialEq, Serialize)]
pub struct Record {
    kind: &'static str,
    time: u64,
}

pub async fn read() -> Result<Vec<Record>> {
    #[cfg(target_os = "linux")]
    {
        let events = linux::read().await;
        if !events.is_empty() {
            return Ok(events);
        }
    }

    // Machines with no retained logs can still report the current kernel boot.
    Ok(vec![Record {
        kind: "boot",
        time: sysinfo::System::boot_time()?,
    }])
}
