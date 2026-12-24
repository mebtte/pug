use std::collections::HashMap;
use tokio::time::{Duration, sleep, timeout};
use zbus::zvariant::{ObjectPath, Value};

use super::{BusResult, Card, Path, Properties, Security, profiles::WIFI};

pub(super) const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const FAILED: &str = "Wi-Fi 连接失败, 请检查密码, 信号和 IP 配置";
type Draft<'a> = HashMap<&'static str, HashMap<&'static str, Value<'a>>>;

impl Card {
    pub(super) async fn activate(&self, id: &str) -> Result<(), &'static str> {
        let (profile, _) = self.profile(id).await?;
        let args = (profile.path(), self.device.path(), ObjectPath::default());
        let active = self
            .manager
            .call("ActivateConnection", &args)
            .await
            .map_err(|_| FAILED)?;
        self.wait(&active).await.map_err(|_| FAILED)
    }

    pub(super) async fn connect(
        &self,
        ssid: &str,
        security: Security,
        password: &str,
        hidden: bool,
    ) -> Result<(), &'static str> {
        let draft = draft(&self.name, ssid, security, password, hidden)
            .ok_or("请选择开放网络或 WPA 个人网络")?;
        // Keep credentials in NM's memory during authentication. Persist only
        // after successful activation, discarding a rejected password on failure.
        let options = HashMap::from([("persist", Value::from("memory"))]);
        let args = (draft, self.device.path(), ObjectPath::default(), options);
        let (path, active, _): (Path, Path, Properties) = self
            .manager
            .call("AddAndActivateConnection2", &args)
            .await
            .map_err(|_| FAILED)?;
        let profile = self.connection(&path).await.map_err(|_| FAILED)?;
        if self.wait(&active).await.is_err() {
            let _ = profile.call::<_, _, ()>("Delete", &()).await;
            return Err(FAILED);
        }
        profile
            .call("Save", &())
            .await
            .map_err(|_| "已连接 Wi-Fi, 保存配置失败")
    }

    async fn wait(&self, path: &Path) -> BusResult<()> {
        // Monitor the returned activation object, independent of a previous
        // connection still completing its deactivation on this device.
        let active = self.bus.object(path, ACTIVE).await?;
        timeout(Duration::from_secs(40), async {
            loop {
                match active.get_property::<u32>("State").await? {
                    1 => sleep(Duration::from_millis(300)).await, // ACTIVATING
                    2 => return Ok(()),                           // ACTIVATED
                    _ => return Err(zbus::Error::InvalidReply),
                }
            }
        })
        .await
        .map_err(|_| zbus::Error::InvalidReply)?
    }
}

pub(super) fn draft<'a>(
    name: &'a str,
    ssid: &'a str,
    security: Security,
    password: &'a str,
    hidden: bool,
) -> Option<Draft<'a>> {
    let mut settings = HashMap::from([
        (
            "connection",
            HashMap::from([
                ("id", Value::from(ssid)),
                ("type", WIFI.into()),
                ("interface-name", name.into()),
                ("autoconnect", true.into()),
            ]),
        ),
        (
            WIFI,
            HashMap::from([
                ("ssid", ssid.as_bytes().into()),
                ("mode", "infrastructure".into()),
                ("hidden", hidden.into()),
            ]),
        ),
    ]);
    let key_management = match security {
        Security::Open => return Some(settings),
        Security::Wpa => "wpa-psk",
        Security::Sae => "sae",
        Security::Unsupported => return None,
    };
    settings.insert(
        "802-11-wireless-security",
        HashMap::from([
            ("key-mgmt", key_management.into()),
            ("psk", password.into()),
        ]),
    );
    Some(settings)
}
