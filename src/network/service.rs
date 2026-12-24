mod worker;

use super::{
    AccessPoint, Action, Backend, Device, Overview, Wifi,
    backend::{Host, Outcome, strongest},
    history,
    interfaces::Sampler,
    monitor::{Observation, State, event},
};
use crate::audit::{Actor, Category, Outcome::Info};
use sqlx::SqlitePool;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{sync::Mutex, time::timeout};

const STORAGE: &str = "保存 Wi-Fi 本机记录失败";
const BUSY: &str = "正在执行其他 Wi-Fi 操作, 请稍后重试";
#[derive(Default)]
struct Observers {
    generation: u64,
    cards: HashMap<String, Observation>,
}

#[derive(Clone)]
pub struct Network {
    pool: SqlitePool,
    audit: SqlitePool,
    host: Host,
    sampler: Arc<std::sync::Mutex<Sampler>>,
    // The two backends have global resources (radio switch and Netplan
    // generation). Serialize mutations and their before/after observations.
    observers: Arc<Mutex<Observers>>,
}

fn now() -> i64 {
    crate::system::unix_time() as i64
}

impl Network {
    pub fn new(pool: &SqlitePool) -> Self {
        Self {
            pool: pool.clone(),
            audit: pool.clone(),
            host: Host::System,
            sampler: Default::default(),
            observers: Default::default(),
        }
    }

    #[cfg(debug_assertions)]
    pub async fn simulated(path: &std::path::Path, audit: &SqlitePool) -> anyhow::Result<Self> {
        let (pool, sim) = super::simulation::Simulation::open(path).await?;
        Ok(Self {
            // Keep simulated profiles isolated while reporting events to the panel.
            pool,
            host: Host::Simulated(sim),
            ..Self::new(audit)
        })
    }

    pub async fn overview(&self) -> anyhow::Result<Overview> {
        let sampler = self.sampler.clone();
        let overview =
            tokio::task::spawn_blocking(move || sampler.lock().unwrap().sample()).await??;
        #[cfg(debug_assertions)]
        if let Host::Simulated(sim) = &self.host {
            return Ok(overview.with_radios(sim.names().iter().map(|name| sim.status(name))));
        }
        Ok(overview)
    }

    pub async fn devices(&self) -> anyhow::Result<Vec<Device>> {
        let mut result = vec![];
        // Bound concurrent helper processes on hosts with multiple radios.
        for names in self.host.names().chunks(4) {
            let mut pending = tokio::task::JoinSet::new();
            for name in names {
                let name = name.clone();
                let host = self.host.clone();
                pending.spawn(async move { host.status(&name).await });
            }
            while let Some(status) = pending.join_next().await {
                let wifi = status?;
                let reconnect = history::load(&self.pool, &wifi.name).await?.policy;
                result.push(Device {
                    wifi,
                    reconnect,
                    #[cfg(debug_assertions)]
                    simulated: matches!(self.host, Host::Simulated(_)),
                });
            }
        }
        result.sort_by(|a, b| a.wifi.name.cmp(&b.wifi.name));
        Ok(result)
    }

    pub async fn history(&self, name: Option<&str>, page: u32) -> anyhow::Result<history::History> {
        history::read(&self.pool, name, page, now()).await
    }

    pub fn has_device(&self, name: &str) -> bool {
        self.host.names().iter().any(|n| n == name)
    }

    async fn selected(&self, name: &str) -> Outcome<Wifi> {
        if !self.has_device(name) {
            return Err("请重新选择无线网卡");
        }
        let wifi = self.host.status(name).await;
        if wifi.issue.is_some() {
            return Err("无线网卡管理服务暂不可用, 请刷新后重试");
        }
        Ok(wifi)
    }

    pub async fn scan(&self, name: &str) -> Outcome<Vec<AccessPoint>> {
        let mut observers = timeout(Duration::from_secs(3), self.observers.lock())
            .await
            .map_err(|_| BUSY)?;
        observers.generation = observers.generation.wrapping_add(1);
        let wifi = self.selected(name).await?;
        if !wifi.enabled || wifi.blocked {
            return Err("请先开启 Wi-Fi");
        }
        timeout(Duration::from_secs(30), self.host.scan(&wifi))
            .await
            .map_err(|_| "扫描超时, 请重试")?
            .map(strongest)
    }

    pub async fn configure(&self, name: &str, enabled: bool, minutes: u8) -> Outcome<()> {
        if !(1..=60).contains(&minutes) {
            return Err("检查间隔为 1 至 60 分钟");
        }
        let mut observers = timeout(Duration::from_secs(3), self.observers.lock())
            .await
            .map_err(|_| BUSY)?;
        observers.generation = observers.generation.wrapping_add(1);
        let wifi = self.selected(name).await?;
        let mut state = history::load(&self.pool, name).await.map_err(|_| STORAGE)?;
        state.observe(&wifi);
        state.configure(enabled, minutes, now());
        history::save(&self.pool, name, &state, &[])
            .await
            .map_err(|_| STORAGE)
    }

    pub async fn change(
        &self,
        name: &str,
        action: &Action,
        target: &mut Option<String>,
    ) -> Outcome<()> {
        // Reject invalid changes before probing a device or recording any events.
        action.validate()?;
        let mut observers = timeout(Duration::from_secs(3), self.observers.lock())
            .await
            .map_err(|_| BUSY)?;
        observers.generation = observers.generation.wrapping_add(1);
        let wifi = self.selected(name).await?;
        // Resolve the profile under the mutation lock, before forget or
        // disconnect can remove its SSID. Keep it even when the backend fails.
        *target = match action {
            Action::Connect { ssid, .. } => Some(ssid.clone()),
            Action::Activate { id } | Action::Forget { id } | Action::EnableAutoConnect { id } => {
                wifi.saved
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.ssid.clone())
            }
            Action::Disconnect => wifi.current.as_ref().map(|p| p.ssid.clone()),
            Action::Radio { .. } => None,
        };
        let mut devices = vec![wifi];
        if devices[0].backend == Backend::NetworkManager
            && matches!(action, Action::Radio { enabled: false })
        {
            // NetworkManager's global switch can also soft-block radios owned
            // by networkd. Record which of those devices actually turned off.
            for other in self.host.names().into_iter().filter(|n| n != name) {
                let card = self.host.status(&other).await;
                if card.backend == Backend::NetworkManager
                    || (card.backend == Backend::Netplan && card.enabled)
                {
                    devices.push(card);
                }
            }
        }
        let mut tracked = vec![];
        for card in &devices {
            let observer = observers.cards.entry(card.name.clone()).or_default();
            let state = self.observe(card, observer).await.map_err(|_| STORAGE)?;
            tracked.push(state);
        }
        let result = self.execute(&devices[0], action).await;
        for (card, state) in devices.iter().zip(tracked) {
            let observer = observers.cards.get_mut(&card.name).unwrap();
            self.record(observer, state, card, action, result, false)
                .await
                .map_err(|_| STORAGE)?;
        }
        result
    }

    async fn observe(&self, wifi: &Wifi, observer: &mut Observation) -> anyhow::Result<State> {
        let mut state = history::load(&self.pool, &wifi.name).await?;
        let before = state.clone();
        state.observe(wifi);
        let events = observer.update(wifi, self.host.link(&wifi.name), now(), None);
        if state != before || !events.is_empty() {
            history::save(&self.pool, &wifi.name, &state, &events).await?;
            // Baselines and steady samples produce no events. Manual changes
            // and reconnect attempts are already attributed to their initiator.
            for event in events.iter().filter(|e| e.event == "disconnected") {
                let detail = format!("网卡 {}, 网络 {}, {}", wifi.name, event.ssid, event.reason);
                Actor::local("系统")
                    .record(
                        &self.audit,
                        Category::Network,
                        Info,
                        "Wi-Fi 连接中断",
                        &detail,
                    )
                    .await;
            }
        }
        Ok(state)
    }

    async fn record(
        &self,
        observer: &mut Observation,
        mut state: State,
        before: &Wifi,
        action: &Action,
        result: Outcome<()>,
        automatic: bool,
    ) -> anyhow::Result<()> {
        let name = &before.name;
        let after = self.host.status(name).await;
        let at = now();
        let reason = match action {
            _ if automatic => "Pug 自动重连",
            Action::Radio { enabled: false } => "手动关闭 Wi-Fi",
            Action::Radio { enabled: true } => "手动开启 Wi-Fi",
            Action::Disconnect => "手动断开",
            Action::Forget { .. } => "手动忘记网络",
            Action::EnableAutoConnect { .. } => "开启系统自动连接",
            _ if before.current.is_some() => "手动切换网络",
            _ => "手动连接",
        };
        let mut events = vec![];
        if after.issue.is_none() {
            state.observe(&after);
            events = observer.update(&after, self.host.link(name), at, Some(reason));
        }
        if automatic {
            state.attempted(at, result);
        } else if result.is_ok() {
            state.manual(action, before, &after, at);
        }
        if let Err(message) = result {
            let target = match action {
                Action::Connect { ssid, .. } => Some(ssid.as_str()),
                Action::Activate { id } => before
                    .saved
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.ssid.as_str()),
                _ => None,
            };
            if let Some(ssid) = target {
                events.push(event(at, ssid, "failed", &format!("{reason}, {message}")));
            }
        }
        history::save(&self.pool, name, &state, &events).await
    }

    async fn execute(&self, wifi: &Wifi, action: &Action) -> Outcome<()> {
        timeout(Duration::from_secs(90), self.host.change(wifi, action))
            .await
            .map_err(|_| "Wi-Fi 操作超时, 请刷新并核对当前状态")?
    }

    // Loss of signal is an external event. Manual disconnection would pause the policy.
    #[cfg(debug_assertions)]
    pub async fn drop_link(&self, name: &str) -> Outcome<()> {
        let Host::Simulated(sim) = &self.host else {
            return Err("请先开启 Wi-Fi 模拟模式");
        };
        let mut observers = timeout(Duration::from_secs(3), self.observers.lock())
            .await
            .map_err(|_| BUSY)?;
        observers.generation = observers.generation.wrapping_add(1);
        let wifi = self.selected(name).await?;
        let observer = observers.cards.entry(name.into()).or_default();
        let state = self.observe(&wifi, observer).await.map_err(|_| STORAGE)?;
        sim.drop_link(name).await?;
        let events = observer.update(&sim.status(name), None, now(), Some("模拟掉线"));
        history::save(&self.pool, name, &state, &events)
            .await
            .map_err(|_| STORAGE)
    }
}
