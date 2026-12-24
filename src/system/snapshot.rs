use anyhow::Result;
use serde::Serialize;
use sysinfo::{Disks, System};

use super::{settings, traffic, unix_time};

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
    network: traffic::Network,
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

pub(super) struct Sampler {
    system: System,
    disks: Disks,
    traffic: traffic::Sampler,
}

impl Sampler {
    pub fn new(recorder: traffic::Recorder) -> Result<Self> {
        let mut system = System::new()?;
        system.refresh_cpu_usage();
        Ok(Self {
            system,
            disks: Disks::new()?,
            traffic: traffic::Sampler::new(recorder),
        })
    }

    pub fn snapshot(&mut self) -> Snapshot {
        // Refresh just the counters displayed in Pug, skipping process enumeration.
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        let disks = self.disks();
        let system = &self.system;
        let (hostname, timezone) = settings::identity();
        let time = unix_time();
        let network = self.traffic.sample(time, &timezone);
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
            time,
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
}
