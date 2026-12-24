use tokio::time::{Duration, sleep, timeout};

use super::{AccessPoint, BusResult, Card, Path, Properties, Security, ssid};

impl Card {
    async fn point(&self, path: &Path) -> BusResult<Option<AccessPoint>> {
        let object = self
            .bus
            .object(path, "org.freedesktop.DBus.Properties")
            .await?;
        let fields: Properties = object
            .call("GetAll", &("org.freedesktop.NetworkManager.AccessPoint",))
            .await?;
        Ok(access_point(&fields))
    }

    pub(super) async fn current(&self) -> BusResult<Option<AccessPoint>> {
        let path: Path = self.wireless.get_property("ActiveAccessPoint").await?;
        if path.as_str() == "/" {
            return Ok(None);
        }
        let mut current = self.point(&path).await?;
        if let Some(ap) = &mut current {
            // Bitrate belongs to this station. An AP's MaxBitrate is its advertised limit.
            let kbps: u32 = self.wireless.get_property("Bitrate").await?;
            ap.rate = (kbps > 0).then(|| kbps.div_ceil(1000));
        }
        Ok(current)
    }

    pub(super) async fn scan(&self) -> BusResult<Vec<AccessPoint>> {
        let before: i64 = self.wireless.get_property("LastScan").await?;
        self.wireless
            .call::<_, _, ()>("RequestScan", &(Properties::new(),))
            .await?;
        // RequestScan acknowledges scheduling. The next LastScan value indicates completion.
        timeout(Duration::from_secs(14), async {
            while self.wireless.get_property::<i64>("LastScan").await? == before {
                sleep(Duration::from_millis(250)).await;
            }
            Ok::<_, zbus::Error>(())
        })
        .await
        .map_err(|_| zbus::Error::InvalidReply)??;
        let paths: Vec<Path> = self.wireless.get_property("AccessPoints").await?;
        let mut points = Vec::new();
        for path in paths {
            // Individual AP objects can disappear while enumerating the scan.
            if let Ok(Some(ap)) = self.point(&path).await {
                points.push(ap);
            }
        }
        Ok(points)
    }
}

pub(super) fn access_point(fields: &Properties) -> Option<AccessPoint> {
    let get = |key: &str| u32::try_from(fields.get(key)?).ok();
    let flags = get("Flags")?;
    let key_mgmt = get("WpaFlags")? | get("RsnFlags")?;
    // NM80211ApSecurityFlags. Mixed WPA2/WPA3 networks accept a WPA-PSK profile.
    let security = if key_mgmt & 0x100 != 0 {
        Security::Wpa
    } else if key_mgmt & 0x400 != 0 {
        Security::Sae
    } else if key_mgmt == 0 && flags & 1 == 0 {
        Security::Open
    } else {
        Security::Unsupported
    };
    Some(AccessPoint {
        ssid: ssid(fields.get("Ssid")?)?,
        security,
        frequency: get("Frequency").filter(|f| *f > 0),
        signal: fields
            .get("Strength")
            .and_then(|v| u8::try_from(v).ok())
            .filter(|s| *s <= 100),
        rate: None,
    })
}
