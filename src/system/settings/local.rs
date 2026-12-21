use anyhow::{Result, bail};

use super::{Backend, Settings};

pub(super) struct Machine;

impl Machine {
    pub(super) async fn connect() -> Result<Self> {
        Ok(Self)
    }
}

impl Backend for Machine {
    async fn settings(&mut self) -> Result<Settings> {
        let table = tokio::fs::read_to_string("/usr/share/zoneinfo/zone.tab").await?;
        let mut timezones: Vec<_> = table
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split('\t').nth(2).map(str::to_owned))
            .collect();
        timezones.push("UTC".into());
        Ok(Settings::new(
            sysinfo::System::host_name().unwrap_or_default(),
            super::super::local_timezone(),
            timezones,
        ))
    }

    async fn set_host(&mut self, _: &str) -> Result<()> {
        bail!("Changing system settings requires Ubuntu")
    }

    async fn set_zone(&mut self, _: &str) -> Result<()> {
        bail!("Changing system settings requires Ubuntu")
    }
}
