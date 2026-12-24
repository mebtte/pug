use super::{Action, Backend, Saved, Wifi, history::Event, interfaces::Link, model::Reconnect};
use serde::{Deserialize, Serialize};

// A saved profile is identified by the backend's stable ID as well as SSID.
// This prevents reconnecting to a similarly named network after a service change.
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
struct Target {
    backend: Backend,
    id: String,
    ssid: String,
}

#[derive(Default, Serialize, Deserialize, PartialEq, Eq, Clone)]
pub(super) struct State {
    pub policy: Reconnect,
    target: Option<Target>,
    next: i64,
}

impl State {
    pub fn configure(&mut self, enabled: bool, minutes: u8, now: i64) {
        self.policy.enabled = enabled;
        self.policy.minutes = minutes;
        self.schedule(now);
    }

    fn schedule(&mut self, now: i64) {
        self.next = now + i64::from(self.policy.minutes) * 60;
    }

    pub fn observe(&mut self, wifi: &Wifi) {
        if let Some(current) = &wifi.current {
            self.target = wifi
                .saved
                .iter()
                .find(|p| p.active && p.ssid == current.ssid)
                .map(|p| Target {
                    backend: wifi.backend,
                    id: p.id.clone(),
                    ssid: p.ssid.clone(),
                });
        } else if self.target.as_ref().is_some_and(|t| {
            t.backend == wifi.backend
                && !wifi.saved.iter().any(|p| p.id == t.id && p.ssid == t.ssid)
        }) {
            self.target = None;
        }
    }

    pub fn pause(&mut self, paused: bool, now: i64) {
        self.policy.paused = paused;
        self.schedule(now);
    }

    pub fn manual(&mut self, action: &Action, before: &Wifi, after: &Wifi, now: i64) {
        match action {
            Action::Radio { enabled: false }
                if before.backend == Backend::NetworkManager
                    || (after.issue.is_none() && !after.enabled) =>
            {
                self.pause(true, now)
            }
            Action::Disconnect => self.pause(true, now),
            Action::Forget { id } if before.saved.iter().any(|p| p.active && p.id == *id) => {
                self.pause(true, now)
            }
            Action::Activate { .. } | Action::Connect { .. } => self.pause(false, now),
            _ => {}
        }
    }

    pub fn check<'a>(&mut self, wifi: &'a Wifi, now: i64) -> Option<&'a Saved> {
        let period = i64::from(self.policy.minutes) * 60;
        if !self.policy.enabled
            || self.policy.paused
            || wifi.issue.is_some()
            || (now < self.next && self.next <= now + period)
        {
            return None;
        }
        // Reserve one attempt per interval even if association times out.
        self.policy.last_check = Some(now);
        self.schedule(now);
        if !wifi.enabled
            || wifi.blocked
            || wifi.current.is_some()
            || wifi.saved.iter().any(|p| p.active)
        {
            return None;
        }
        let t = self.target.as_ref()?;
        wifi.saved.iter().find(|p| {
            p.id == t.id && p.ssid == t.ssid && t.backend == wifi.backend && p.auto_connect
        })
    }

    pub fn attempted(&mut self, now: i64, result: Result<(), &str>) {
        self.policy.last_attempt = Some(now);
        self.policy.result = Some(result.err().unwrap_or("已连接").into());
        self.schedule(now);
    }
}

// Observations are process-local. Startup establishes a baseline, never a
// synthetic connection event. A carrier drop between two samples is observable.
#[derive(Default)]
pub(super) struct Observation {
    known: bool,
    current: Option<String>,
    pub link: Option<Link>,
}

impl Observation {
    pub fn update(
        &mut self,
        wifi: &Wifi,
        link: Option<Link>,
        now: i64,
        reason: Option<&str>,
    ) -> Vec<Event> {
        let next = wifi.current.as_ref().map(|p| p.ssid.clone());
        let mut events = vec![];
        let dropped = link
            .zip(self.link)
            .is_some_and(|(new, old)| new.drops > old.drops);
        if self.known && (next != self.current || dropped) {
            if let Some(old) = &self.current {
                events.push(event(
                    now,
                    old,
                    "disconnected",
                    reason.unwrap_or(if wifi.blocked || !wifi.enabled {
                        "无线网络已关闭"
                    } else {
                        "连接中断, 原因未知"
                    }),
                ));
            }
            if let Some(ssid) = &next {
                events.push(event(
                    now,
                    ssid,
                    "connected",
                    reason.unwrap_or("系统连接, 触发原因未知"),
                ));
            }
        }
        self.known = true;
        self.link = link;
        self.current = next;
        events
    }
}

pub(super) fn event(time: i64, ssid: &str, kind: &str, reason: &str) -> Event {
    Event {
        id: 0,
        time,
        name: String::new(),
        ssid: ssid.into(),
        event: kind.into(),
        reason: reason.into(),
    }
}
