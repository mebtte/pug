use super::{AccessPoint, Action, Backend, Wifi, interfaces, model::valid_ssid};

pub(super) type Outcome<T> = Result<T, &'static str>;
const UNSUPPORTED: &str = "当前系统未提供可用的 Wi-Fi 管理服务";

#[derive(Clone, Default)]
pub(super) enum Host {
    #[default]
    System,
    #[cfg(debug_assertions)]
    Simulated(super::simulation::Simulation),
}

impl Host {
    pub fn names(&self) -> Vec<String> {
        #[cfg(debug_assertions)]
        if let Self::Simulated(sim) = self {
            return sim.names();
        }
        interfaces::wireless()
    }

    pub fn link(&self, name: &str) -> Option<interfaces::Link> {
        #[cfg(debug_assertions)]
        if let Self::Simulated(_) = self {
            return None;
        }
        interfaces::link(name)
    }

    pub async fn status(&self, name: &str) -> Wifi {
        #[cfg(debug_assertions)]
        if let Self::Simulated(sim) = self {
            return sim.status(name);
        }
        let read = async {
            #[cfg(target_os = "linux")]
            {
                if let Some(status) = super::nm::status(name).await {
                    return status;
                }
                super::netplan::status(name).await
            }
            #[cfg(not(target_os = "linux"))]
            Err(UNSUPPORTED)
        };
        tokio::time::timeout(std::time::Duration::from_secs(8), read)
            .await
            .unwrap_or(Err("读取无线网卡状态超时"))
            .unwrap_or_else(|msg| Wifi {
                name: name.into(),
                backend: Backend::Unavailable,
                enabled: false,
                blocked: false,
                issue: Some(msg.into()),
                current: None,
                saved: vec![],
            })
    }

    pub async fn scan(&self, wifi: &Wifi) -> Outcome<Vec<AccessPoint>> {
        #[cfg(debug_assertions)]
        if let Self::Simulated(sim) = self {
            return Ok(sim.scan());
        }
        match wifi.backend {
            #[cfg(target_os = "linux")]
            Backend::NetworkManager => super::nm::scan(&wifi.name).await,
            #[cfg(target_os = "linux")]
            Backend::Netplan => super::netplan::scan(&wifi.name).await,
            _ => Err(UNSUPPORTED),
        }
    }

    pub async fn change(&self, wifi: &Wifi, action: &Action) -> Outcome<()> {
        #[cfg(debug_assertions)]
        if let Self::Simulated(sim) = self {
            return sim.change(&wifi.name, action).await;
        }
        let _guard = crate::cli::lock::maintenance().map_err(|_| "主机正在维护, 请稍后重试")?;
        #[cfg(not(target_os = "linux"))]
        let _ = action;
        match wifi.backend {
            #[cfg(target_os = "linux")]
            Backend::NetworkManager => super::nm::change(&wifi.name, action).await,
            #[cfg(target_os = "linux")]
            Backend::Netplan => super::netplan::change(&wifi.name, action).await,
            _ => Err(UNSUPPORTED),
        }
    }
}

pub(super) fn strongest(mut points: Vec<AccessPoint>) -> Vec<AccessPoint> {
    points.sort_by_key(|p| std::cmp::Reverse(p.signal));
    let mut seen = std::collections::HashSet::new();
    points.retain(|p| valid_ssid(&p.ssid) && seen.insert((p.ssid.clone(), p.security)));
    points
}
