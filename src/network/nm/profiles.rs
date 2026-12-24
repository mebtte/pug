use super::activation::ACTIVE;
use super::{BusResult, Card, Object, Path, Properties, Saved, ssid};
use std::collections::HashMap;

const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const INTERFACE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
pub(super) const WIFI: &str = "802-11-wireless";
pub(super) type Settings = HashMap<String, Properties>;

impl Card {
    async fn settings(&self) -> BusResult<Object> {
        self.bus
            .object("/org/freedesktop/NetworkManager/Settings", SETTINGS)
            .await
    }

    pub(super) async fn connection(&self, path: &Path) -> BusResult<Object> {
        self.bus.object(path, INTERFACE).await
    }

    async fn permanent_address(&self) -> BusResult<String> {
        self.wireless.get_property("PermHwAddress").await
    }

    async fn active_id(&self) -> BusResult<Option<String>> {
        let path: Path = self.device.get_property("ActiveConnection").await?;
        if path.as_str() == "/" {
            return Ok(None);
        }
        let active = self.bus.object(&path, ACTIVE).await?;
        active.get_property("Uuid").await.map(Some)
    }

    pub(super) async fn saved(&self) -> BusResult<Vec<Saved>> {
        // AvailableConnections omits out-of-range networks and depends on radio state.
        let paths: Vec<Path> = self.settings().await?.call("ListConnections", &()).await?;
        let mac = self.permanent_address().await?;
        let active = self.active_id().await?;
        let mut networks = Vec::new();
        for path in paths {
            let object = self.connection(&path).await?;
            if let Ok(settings) = object.call("GetSettings", &()).await
                && let Some(mut saved) = describe(&settings, &self.name, &mac)
            {
                saved.active = active.as_ref() == Some(&saved.id);
                networks.push(saved);
            }
        }
        Ok(networks)
    }

    pub(super) async fn profile(&self, id: &str) -> Result<(Object, Settings), &'static str> {
        self.resolve(id)
            .await
            .map_err(|_| "请刷新已保存的 Wi-Fi 列表后重试")
    }

    async fn resolve(&self, id: &str) -> BusResult<(Object, Settings)> {
        // Validate the same predicates as the list for every client-supplied UUID.
        let path: Path = self
            .settings()
            .await?
            .call("GetConnectionByUuid", &(id,))
            .await?;
        let object = self.connection(&path).await?;
        let settings = object.call("GetSettings", &()).await?;
        let mac = self.permanent_address().await?;
        if describe(&settings, &self.name, &mac).is_none_or(|saved| saved.id != id) {
            return Err(zbus::Error::InvalidField);
        }
        Ok((object, settings))
    }

    pub(super) async fn forget(&self, id: &str) -> Result<(), &'static str> {
        let (object, _) = self.profile(id).await?;
        object
            .call("Delete", &())
            .await
            .map_err(|_| "删除 Wi-Fi 配置失败, 请检查 NetworkManager")
    }

    pub(super) async fn enable_auto_connect(&self, id: &str) -> Result<(), &'static str> {
        let (object, settings) = self.profile(id).await?;
        object
            .call("Update", &(with_auto_connect(settings)?,))
            .await
            .map_err(|_| "保存 Wi-Fi 自动连接设置失败")
    }
}

pub(super) fn with_auto_connect(mut settings: Settings) -> Result<Settings, &'static str> {
    // GetSettings omits secrets. NM preserves its stored keys when Update
    // contains only non-secret fields. Keep other fields (static IP, DNS, etc.).
    settings
        .get_mut("connection")
        .ok_or("Wi-Fi 配置异常")?
        .insert("autoconnect".into(), true.into());
    Ok(settings)
}

pub(super) fn describe(settings: &Settings, name: &str, mac: &str) -> Option<Saved> {
    let general = settings.get("connection")?;
    let wifi = settings.get(WIFI)?;
    if <&str>::try_from(general.get("type")?).ok()? != WIFI
        || general
            .get("interface-name")
            .is_some_and(|v| <&str>::try_from(v).ok() != Some(name))
        || wifi
            .get("mode")
            .is_some_and(|v| <&str>::try_from(v).ok() != Some("infrastructure"))
    {
        return None;
    }
    if let Some(bound) = wifi.get("mac-address") {
        let bytes = Vec::<u8>::try_from(bound.clone()).ok()?;
        let address = mac.split(':').map(|s| u8::from_str_radix(s, 16).ok());
        if !address.eq(bytes.into_iter().map(Some)) {
            return None;
        }
    }
    Some(Saved {
        id: String::try_from(general.get("uuid")?.clone()).ok()?,
        ssid: ssid(wifi.get("ssid")?)?,
        auto_connect: general
            .get("autoconnect")
            .and_then(|v| bool::try_from(v).ok())
            .unwrap_or(true),
        active: false,
    })
}
