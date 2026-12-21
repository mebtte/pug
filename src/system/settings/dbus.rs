use anyhow::{Context, Result};
use zbus::{Connection, proxy::CacheProperties};

use super::Settings;

#[zbus::proxy(
    interface = "org.freedesktop.hostname1",
    default_service = "org.freedesktop.hostname1",
    default_path = "/org/freedesktop/hostname1"
)]
trait Host {
    #[zbus(property)]
    fn hostname(&self) -> zbus::Result<String>;
    fn set_static_hostname(&self, hostname: &str, interactive: bool) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.timedate1",
    default_service = "org.freedesktop.timedate1",
    default_path = "/org/freedesktop/timedate1"
)]
trait Clock {
    #[zbus(property)]
    fn timezone(&self) -> zbus::Result<String>;
    fn list_timezones(&self) -> zbus::Result<Vec<String>>;
    fn set_timezone(&self, timezone: &str, interactive: bool) -> zbus::Result<()>;
}

pub(super) struct Machine {
    host: HostProxy<'static>,
    clock: ClockProxy<'static>,
}

impl Machine {
    pub(super) async fn connect() -> Result<Self> {
        let bus = Connection::system()
            .await
            .context("Cannot connect to system D-Bus")?;
        // Read back the actual properties even if change signals are still in flight.
        let host = HostProxy::builder(&bus)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        let clock = ClockProxy::builder(&bus)
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        Ok(Self { host, clock })
    }
}

impl super::Backend for Machine {
    fn lock_changes(&self) -> Result<Option<std::fs::File>> {
        crate::cli::lock::maintenance().map(Some)
    }

    async fn settings(&mut self) -> Result<Settings> {
        let (hostname, timezone, zones) = tokio::try_join!(
            self.host.hostname(),
            self.clock.timezone(),
            self.clock.list_timezones(),
        )?;
        Ok(Settings::new(hostname, timezone, zones))
    }

    async fn set_host(&mut self, name: &str) -> Result<()> {
        self.host.set_static_hostname(name, false).await?;
        Ok(())
    }

    async fn set_zone(&mut self, zone: &str) -> Result<()> {
        self.clock.set_timezone(zone, false).await?;
        Ok(())
    }
}
