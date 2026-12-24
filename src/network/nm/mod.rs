mod activation;
mod points;
mod profiles;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use zbus::{
    Connection, Proxy, Result as BusResult,
    fdo::DBusProxy,
    names::OwnedUniqueName,
    proxy::{Builder, CacheProperties},
    zvariant::{OwnedObjectPath as Path, OwnedValue},
};

use super::{AccessPoint, Action, Backend, Saved, Security, Wifi};

type Properties = HashMap<String, OwnedValue>;
type Object = Proxy<'static>;
const SERVICE: &str = "org.freedesktop.NetworkManager";
const UNAVAILABLE: &str = "请检查 NetworkManager 服务和无线网卡状态";

struct Bus {
    connection: Connection,
    owner: OwnedUniqueName,
}

impl Bus {
    async fn object(&self, path: &str, interface: &'static str) -> BusResult<Object> {
        // Keep a single daemon generation for each operation. Object paths can be
        // reused after a restart, and probing a networkd host must leave NM idle.
        Builder::<Object>::new(&self.connection)
            .destination(self.owner.clone())?
            .path(path.to_owned())?
            .interface(interface)?
            .cache_properties(CacheProperties::No)
            .build()
            .await
    }
}

struct Card {
    name: String,
    bus: Bus,
    manager: Object,
    device: Object,
    wireless: Object,
}

impl Card {
    async fn open(name: &str) -> BusResult<Self> {
        let connection = Connection::system().await?;
        let owner = DBusProxy::new(&connection)
            .await?
            .get_name_owner(SERVICE.try_into()?)
            .await?;
        let bus = Bus { connection, owner };
        let manager = bus
            .object("/org/freedesktop/NetworkManager", SERVICE)
            .await?;
        let path: Path = manager.call("GetDeviceByIpIface", &(name,)).await?;
        let device = bus
            .object(&path, "org.freedesktop.NetworkManager.Device")
            .await?;
        if device.get_property::<u32>("DeviceType").await? != 2
            || !device.get_property::<bool>("Managed").await?
        {
            return Err(zbus::Error::InterfaceNotFound);
        }
        let wireless = bus
            .object(&path, "org.freedesktop.NetworkManager.Device.Wireless")
            .await?;
        Ok(Self {
            name: name.into(),
            bus,
            manager,
            device,
            wireless,
        })
    }

    async fn status(&self) -> BusResult<Wifi> {
        let enabled = self.manager.get_property::<bool>("WirelessEnabled").await?;
        let blocked = !self
            .manager
            .get_property::<bool>("WirelessHardwareEnabled")
            .await?;
        // ActiveAccessPoint may already be set while authenticating, even
        // for a rejected password. Publish only a fully activated connection.
        let current =
            if enabled && !blocked && self.device.get_property::<u32>("State").await? == 100 {
                self.current().await?
            } else {
                None
            };
        Ok(Wifi {
            name: self.name.clone(),
            backend: Backend::NetworkManager,
            enabled,
            blocked,
            issue: None,
            current,
            saved: self.saved().await?,
        })
    }
}

// None means the selected device is outside NetworkManager's control.
// Keep the probed D-Bus owner through the subsequent status read.
pub(super) async fn status(name: &str) -> Option<Result<Wifi, &'static str>> {
    let card = Card::open(name).await.ok()?;
    Some(card.status().await.map_err(|_| UNAVAILABLE))
}

pub(super) async fn scan(name: &str) -> Result<Vec<AccessPoint>, &'static str> {
    let card = Card::open(name).await.map_err(|_| UNAVAILABLE)?;
    card.scan()
        .await
        .map_err(|_| "扫描失败, 请确认已开启 Wi-Fi 并稍后重试")
}

pub(super) async fn change(name: &str, action: &Action) -> Result<(), &'static str> {
    let card = Card::open(name).await.map_err(|_| UNAVAILABLE)?;
    // Return only controlled messages. D-Bus errors can contain input values.
    match action {
        Action::Radio { enabled } => card
            .manager
            .set_property("WirelessEnabled", *enabled)
            .await
            .map_err(|_| "请检查主机的无线开关和 NetworkManager 服务"),
        Action::Disconnect => card
            .device
            .call("Disconnect", &())
            .await
            .map_err(|_| "断开 Wi-Fi 失败, 请刷新后重试"),
        Action::Connect {
            ssid,
            security,
            password,
            hidden,
        } => card.connect(ssid, *security, password, *hidden).await,
        Action::Activate { id } => card.activate(id).await,
        Action::Forget { id } => card.forget(id).await,
        Action::EnableAutoConnect { id } => card.enable_auto_connect(id).await,
    }
}

fn ssid(value: &OwnedValue) -> Option<String> {
    // Lossy decoding would make distinct byte sequences address the same network.
    let bytes = Vec::<u8>::try_from(value.clone()).ok()?;
    String::from_utf8(bytes)
        .ok()
        .filter(|s| super::model::valid_ssid(s))
}
