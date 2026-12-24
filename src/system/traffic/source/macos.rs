//! Physical traffic in local macOS previews.
use super::{Bytes, Counters};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    ffi::{CString, OsStr},
    process::Command,
    sync::Mutex,
    time::{Duration, Instant},
};
use sysinfo::Networks;

struct Host {
    boot: String,
    ports: Vec<String>,
    checked: Instant,
}

fn query(program: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(program).args(args).output()?;
    ensure!(result.status.success(), "{program} failed");
    let text = String::from_utf8(result.stdout)?;
    ensure!(!text.trim().is_empty(), "{program} returned no data");
    Ok(text.trim().to_owned())
}

fn ports(report: &str) -> Result<Vec<String>> {
    // Hardware Ports may also contain a Thunderbolt bridge over the physical ports.
    let names: Vec<_> = report
        .lines()
        .filter_map(|line| line.trim().strip_prefix("Device: "))
        .filter(|name| {
            name.strip_prefix("en")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_owned)
        .collect();
    ensure!(!names.is_empty(), "Cannot identify physical network ports");
    Ok(names)
}

pub(super) fn read() -> Result<Counters> {
    // Share discovery between the recorder and live samples. Read counters on every call.
    static HOST: Mutex<Option<Host>> = Mutex::new(None);
    let mut cached = HOST.lock().unwrap();
    if cached
        .as_ref()
        .is_none_or(|h| h.checked.elapsed() >= Duration::from_secs(60))
    {
        let ports = ports(&query(
            "/usr/sbin/networksetup",
            &["-listallhardwareports"],
        )?)?;
        let boot = match cached.as_ref() {
            Some(host) => host.boot.clone(),
            None => query("/usr/sbin/sysctl", &["-n", "kern.bootsessionuuid"])?,
        };
        *cached = Some(Host {
            boot,
            ports,
            checked: Instant::now(),
        });
    }
    let host = cached.as_ref().unwrap();
    let networks = Networks::new_with_refreshed_list()?;
    let mut cards = BTreeMap::new();
    for name in &host.ports {
        let card = networks
            .get(OsStr::new(name))
            .with_context(|| format!("Missing port {name}"))?;
        let name = CString::new(name.as_str())?;
        // SAFETY: the terminated interface name stays alive through this call.
        let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
        ensure!(index != 0, "Missing interface index");
        cards.insert(
            index,
            Bytes {
                rx: card.total_received(),
                tx: card.total_transmitted(),
            },
        );
    }
    Ok(Counters {
        boot: host.boot.clone(),
        cards,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_only_counts_numbered_hardware_ports() {
        let report = "Hardware Port: Wi-Fi\nDevice: en0\nDevice: en11\nDevice: bridge0\nDevice: utun2\nDevice: en\nDevice: en1x";
        assert_eq!(ports(report).unwrap(), ["en0", "en11"]);
        assert!(ports("Permission denied").is_err());
    }

    #[test]
    #[ignore = "requires access to macOS hardware ports and boot session"]
    fn preview_reads_host_counters() -> Result<()> {
        let first = read()?;
        let next = read()?;
        assert!(!first.cards.is_empty());
        assert_eq!(first.boot, next.boot);
        assert!(first.cards.keys().eq(next.cards.keys()));
        Ok(())
    }
}
