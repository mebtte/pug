use std::time::Instant;

use anyhow::Result;
use serde::Serialize;
use sysinfo::{Disks, Networks, System};

use super::{settings, unix_time};

#[derive(Serialize)]
pub struct Snapshot {
    hostname: String,
    os: String,
    kernel: String,
    arch: String,
    uptime: u64,
    time: u64,
    timezone: String,
    cpu: Cpu,
    memory: Memory,
    swap: Swap,
    disks: Vec<Disk>,
    network: Network,
}

#[derive(Serialize)]
struct Cpu {
    model: String,
    cores: usize,
    usage: f32,
    load: [f64; 3],
}

#[derive(Serialize)]
struct Memory {
    total: u64,
    available: u64,
    used: u64,
}

#[derive(Serialize)]
struct Swap {
    total: u64,
    used: u64,
}

#[derive(Serialize)]
struct Disk {
    mount: String,
    total: u64,
    used: u64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Network {
    rx: u64,
    tx: u64,
    rx_rate: u64,
    tx_rate: u64,
}

pub(super) struct Sampler {
    system: System,
    disks: Disks,
    networks: Networks,
    last_read: Instant,
}

impl Sampler {
    pub fn new() -> Result<Self> {
        let mut system = System::new()?;
        system.refresh_cpu_usage();
        Ok(Self {
            system,
            disks: Disks::new()?,
            networks: Networks::new_with_refreshed_list()?,
            last_read: Instant::now(),
        })
    }

    pub fn snapshot(&mut self) -> Snapshot {
        // Refresh just the counters displayed in Pug, skipping process enumeration.
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        let network = self.network();
        let disks = self.disks();
        let system = &self.system;
        let (hostname, timezone) = settings::identity();
        let model = system
            .cpus()
            .first()
            .map(|cpu| cpu.brand().trim())
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(System::cpu_arch);
        let load = System::load_average()
            .map(|avg| [avg.one, avg.five, avg.fifteen])
            .unwrap_or_default();

        Snapshot {
            hostname,
            os: System::long_os_version().unwrap_or_default(),
            kernel: System::kernel_version().unwrap_or_default(),
            arch: System::cpu_arch(),
            uptime: System::uptime().unwrap_or_default(),
            time: unix_time(),
            timezone,
            cpu: Cpu {
                model,
                cores: system.cpus().len(),
                usage: system.global_cpu_usage(),
                load,
            },
            memory: Memory {
                total: system.total_memory(),
                available: system.available_memory(),
                used: system.used_memory(),
            },
            swap: Swap {
                total: system.total_swap(),
                used: system.used_swap(),
            },
            disks,
            network,
        }
    }

    fn disks(&mut self) -> Vec<Disk> {
        self.disks.refresh(true);
        let mut disks: Vec<_> = self
            .disks
            .iter()
            .filter(|disk| disk.total_space() > 0)
            .map(|disk| Disk {
                mount: disk.mount_point().to_string_lossy().into_owned(),
                total: disk.total_space(),
                used: disk.total_space().saturating_sub(disk.available_space()),
            })
            .collect();
        disks.sort_by(|left, right| left.mount.cmp(&right.mount));
        disks
    }

    fn network(&mut self) -> Network {
        self.networks.refresh(true);
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_read).as_secs_f64();
        self.last_read = now;
        let mut data = Network::default();
        let (mut rx, mut tx) = (0, 0);
        for (name, interface) in &self.networks {
            if matches!(name.to_str(), Some("lo" | "lo0")) {
                continue;
            }
            data.rx += interface.total_received();
            data.tx += interface.total_transmitted();
            // Per-interface deltas avoid spikes when an interface disappears.
            rx += interface.received();
            tx += interface.transmitted();
        }
        data.rx_rate = (rx as f64 / elapsed).round() as u64;
        data.tx_rate = (tx as f64 / elapsed).round() as u64;
        data
    }
}
