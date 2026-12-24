use super::routes;
use serde::Serialize;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
use sysinfo::{InterfaceOperationalState as State, Networks};

pub(crate) const NET: &str = "/sys/class/net";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Interface {
    name: String,
    kind: &'static str,
    connected: bool,
    addresses: Vec<String>,
    mac: String,
    speed: Option<u64>,
    rx_rate: u64,
    tx_rate: u64,
    gateways: Vec<String>,
}

#[derive(Default, Clone, Serialize)]
pub struct Overview {
    interfaces: Vec<Interface>,
    dns: Vec<String>,
    timezone: String,
}

pub(super) fn kind(path: &Path) -> &'static str {
    interface_kind(path).unwrap_or("virtual")
}

// Traffic accounting needs to distinguish a virtual interface from a failed sysfs lookup.
pub(crate) fn interface_kind(path: &Path) -> std::io::Result<&'static str> {
    if path.join("phy80211").try_exists()? || path.join("wireless").try_exists()? {
        Ok("wifi")
    } else if !path.join("device").try_exists()? {
        Ok("virtual")
    } else if fs::read_to_string(path.join("type")).is_ok_and(|ty| ty.trim() == "1") {
        Ok("ethernet")
    } else {
        Ok("other")
    }
}

// Only actual wireless interfaces from sysfs can reach privileged backends.
pub(super) fn wireless() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = fs::read_dir(NET) {
        for entry in entries.flatten() {
            if kind(&entry.path()) == "wifi"
                && let Ok(name) = entry.file_name().into_string()
            {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

// Both counters are monotonic for the lifetime of a Linux interface. The
// down counter distinguishes a brief loss from a delayed authentication.
#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) struct Link {
    pub changes: u64,
    pub drops: u64,
}

pub(super) fn link(name: &str) -> Option<Link> {
    let path = Path::new(NET).join(name);
    let read = |file: &str| {
        fs::read_to_string(path.join(file))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    Some(Link {
        changes: read("carrier_changes")?,
        drops: read("carrier_down_count")?,
    })
}

#[derive(Default)]
pub(super) struct Sampler {
    counters: Option<(Networks, Instant)>,
    latest: Overview,
}

impl Sampler {
    pub fn sample(&mut self) -> anyhow::Result<Overview> {
        let now = Instant::now();
        // Concurrent tabs share one delta. Start a fresh baseline after an idle period.
        let elapsed = if let Some((counters, last)) = &mut self.counters {
            let elapsed = now.duration_since(*last);
            if elapsed < Duration::from_millis(800) {
                return Ok(self.latest.clone());
            }
            counters.refresh(true);
            *last = now;
            Some(elapsed.as_secs_f64()).filter(|v| *v <= 10.)
        } else {
            self.counters = Some((Networks::new_with_refreshed_list()?, now));
            None
        };
        let rate = |bytes: u64| elapsed.map_or(0, |s| (bytes as f64 / s).round() as u64);
        let mut defaults = routes::defaults(
            &fs::read_to_string("/proc/net/route").unwrap_or_default(),
            &fs::read_to_string("/proc/net/ipv6_route").unwrap_or_default(),
        );
        let mut interfaces = Vec::new();
        for (name, net) in &self.counters.as_ref().unwrap().0 {
            let Some(name) = name.to_str().filter(|name| !matches!(*name, "lo" | "lo0")) else {
                continue;
            };
            let path = Path::new(NET).join(name);
            let connected = match net.operational_state() {
                State::Up => true,
                State::Unknown => {
                    fs::read_to_string(path.join("carrier")).is_ok_and(|v| v.trim() == "1")
                }
                _ => false,
            };
            let mut addresses = net.ip_networks().to_vec();
            addresses.sort();
            interfaces.push(Interface {
                name: name.into(),
                kind: kind(&path),
                connected,
                mac: net.mac_address().to_string(),
                addresses: addresses.iter().map(ToString::to_string).collect(),
                speed: net
                    .receive_link_speed()
                    .map(|v| v / 1_000_000)
                    .filter(|v| *v > 0 && connected),
                rx_rate: rate(net.received()),
                tx_rate: rate(net.transmitted()),
                gateways: defaults.remove(name).unwrap_or_default(),
            });
        }
        interfaces.sort_by(|a, b| {
            (a.kind == "virtual", a.gateways.is_empty(), &a.name).cmp(&(
                b.kind == "virtual",
                b.gateways.is_empty(),
                &b.name,
            ))
        });
        self.latest = Overview {
            interfaces,
            dns: routes::nameservers(),
            // Wi-Fi history and reconnect times share the current host zone.
            timezone: crate::system::local_timezone(),
        };
        Ok(self.latest.clone())
    }
}

#[cfg(debug_assertions)]
impl Overview {
    // Preserve the host's wired and virtual interfaces. Use documentation addresses for the radios.
    pub(super) fn with_radios(mut self, radios: impl Iterator<Item = super::Wifi>) -> Self {
        self.interfaces.retain(|card| card.kind != "wifi");
        for (index, wifi) in radios.enumerate() {
            self.interfaces.retain(|card| card.name != wifi.name);
            let connected = wifi.current.is_some();
            let last = 10 + index;
            self.interfaces.push(Interface {
                name: wifi.name,
                kind: "wifi",
                connected,
                addresses: if connected {
                    vec![format!("192.0.2.{last}/24")]
                } else {
                    vec![]
                },
                mac: format!("02:00:00:00:00:{last:02x}"),
                speed: wifi.current.and_then(|point| point.rate).map(u64::from),
                rx_rate: if connected { 125_000 } else { 0 },
                tx_rate: if connected { 24_000 } else { 0 },
                gateways: vec![],
            });
        }
        self
    }
}
