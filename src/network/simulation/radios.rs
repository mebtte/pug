mod points;
#[cfg(test)]
mod tests;

use crate::network::{
    backend::Outcome,
    model::{AccessPoint, Action, Backend, Saved, Wifi},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Radios {
    cards: [Card; 2],
}

#[derive(Clone, Serialize, Deserialize)]
struct Card {
    name: String,
    backend: Backend,
    enabled: bool,
    active: Option<String>,
    profiles: Vec<Profile>,
}

// A single profile ID drives both the current access point and the saved list.
#[derive(Clone, Serialize, Deserialize)]
struct Profile {
    id: String,
    point: AccessPoint,
    auto_connect: bool,
}

impl Profile {
    fn new(point: AccessPoint, auto_connect: bool) -> Self {
        Self {
            id: format!("sim-{:016x}", rand::random::<u64>()),
            point,
            auto_connect,
        }
    }
}

impl Default for Radios {
    fn default() -> Self {
        let studio = Profile::new(points::studio(), true);
        Self {
            cards: [
                Card {
                    name: "sim0".into(),
                    backend: Backend::NetworkManager,
                    enabled: true,
                    active: Some(studio.id.clone()),
                    profiles: vec![studio, Profile::new(points::office(), false)],
                },
                Card {
                    name: "sim1".into(),
                    backend: Backend::Netplan,
                    enabled: true,
                    active: None,
                    profiles: vec![Profile::new(points::guest(), true)],
                },
            ],
        }
    }
}

impl Radios {
    pub(super) fn names(&self) -> Vec<String> {
        self.cards.iter().map(|c| c.name.clone()).collect()
    }

    pub(super) fn status(&self, name: &str) -> Option<Wifi> {
        let card = self.cards.iter().find(|c| c.name == name)?;
        let active = |p: &Profile| card.active.as_ref() == Some(&p.id);
        Some(Wifi {
            name: name.into(),
            backend: card.backend,
            enabled: self.cards[0].enabled && card.enabled,
            blocked: false,
            issue: None,
            current: card
                .profiles
                .iter()
                .find(|p| active(p))
                .map(|p| p.point.clone()),
            saved: card
                .profiles
                .iter()
                .map(|p| Saved {
                    id: p.id.clone(),
                    ssid: p.point.ssid.clone(),
                    auto_connect: p.auto_connect,
                    active: active(p),
                })
                .collect(),
        })
    }

    pub(super) fn scan(&self) -> Vec<AccessPoint> {
        points::nearby()
    }

    pub(super) fn drop_link(&mut self, name: &str) -> Outcome<()> {
        let card = self.selected(name)?;
        card.active.take().ok_or("当前未连接 Wi-Fi")?;
        Ok(())
    }

    fn selected(&mut self, name: &str) -> Outcome<&mut Card> {
        self.cards
            .iter_mut()
            .find(|c| c.name == name)
            .ok_or("请选择模拟无线网卡")
    }

    pub(super) fn change(&mut self, name: &str, action: &Action) -> Outcome<()> {
        action.validate()?;
        let global = self.cards[0].enabled;
        let card = self.selected(name)?;
        let index = |id: &str| {
            card.profiles
                .iter()
                .position(|p| p.id == id)
                .ok_or("请刷新已保存的 Wi-Fi 列表后重试")
        };
        match action {
            Action::Radio { enabled } => {
                // The global switch drops both links, preserving the Netplan card's own switch.
                let manager = card.backend == Backend::NetworkManager;
                if *enabled && !manager && !global {
                    return Err("请先在 sim0 开启全局 Wi-Fi");
                }
                card.enabled = *enabled;
                if !enabled {
                    card.active = None;
                    if manager {
                        self.cards[1].active = None;
                    }
                }
            }
            Action::Forget { id } => {
                let position = index(id)?;
                card.profiles.remove(position);
                if card.active.as_ref() == Some(id) {
                    card.active = None;
                }
            }
            Action::EnableAutoConnect { id } => {
                if card.backend != Backend::NetworkManager {
                    return Err("Netplan 已保存的网络均已开启自动连接");
                }
                let position = index(id)?;
                card.profiles[position].auto_connect = true;
            }
            _ if !global || !card.enabled => return Err("请先开启 Wi-Fi"),
            Action::Disconnect => return self.drop_link(name),
            Action::Activate { id } => {
                index(id)?;
                card.active = Some(id.clone());
            }
            Action::Connect {
                ssid,
                security,
                password,
                hidden,
            } => {
                if card.profiles.iter().any(|p| p.point.ssid == *ssid) {
                    return Err("请从已保存网络中选择");
                }
                let point = points::connect(ssid, *security, password, *hidden)?;
                let profile = Profile::new(point, true);
                card.active = Some(profile.id.clone());
                card.profiles.push(profile);
            }
        }
        Ok(())
    }
}
