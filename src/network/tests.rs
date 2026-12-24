use super::{
    AccessPoint, Action, Backend, Saved, Wifi,
    backend::strongest,
    history, interfaces,
    model::Security,
    monitor::{Observation, State, event},
    routes,
};
use crate::auth::Accounts;
use serde_json::json;
use std::fs;

fn ap(ssid: &str, signal: u8) -> AccessPoint {
    AccessPoint {
        ssid: ssid.into(),
        security: Security::Wpa,
        signal: Some(signal),
        frequency: Some(2437),
        rate: Some(144),
    }
}

fn card() -> Wifi {
    Wifi {
        name: "wlan0".into(),
        backend: Backend::Netplan,
        enabled: true,
        blocked: false,
        issue: None,
        current: Some(ap("lab", 80)),
        saved: vec![Saved {
            id: "42".into(),
            ssid: "lab".into(),
            auto_connect: true,
            active: true,
        }],
    }
}

#[test]
fn restore_interface_types_gateways_and_dns_follow_the_host() -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path();
    assert_eq!(interfaces::kind(path), "virtual");
    fs::create_dir(path.join("device"))?;
    fs::write(path.join("type"), "1\n")?;
    assert_eq!(interfaces::kind(path), "ethernet");
    fs::create_dir(path.join("phy80211"))?;
    assert_eq!(interfaces::kind(path), "wifi");
    let gateways = routes::defaults(
        "eth0 00000000 0101A8C0 0003 0 0 0 00000000\neth1 00000000 0101A8C0 0003 0 0 0 00000080",
        "00000000000000000000000000000000 00 0 00 fe800000000000000000000000000001 0 0 0 00000003 wlan0\n0 00 0 00 0 0 0 0 00200201 lo",
    );
    assert_eq!(gateways.len(), 2);
    assert_eq!(gateways["eth0"], ["192.168.1.1"]);
    assert_eq!(gateways["wlan0"], ["fe80::1"]);
    assert_eq!(
        routes::dns(
            "# ignored\nnameserver 10.2.3.4\nnameserver fe80::1%wlan0\nnameserver 10.2.3.4 # repeat"
        ),
        ["10.2.3.4", "fe80::1%wlan0"]
    );
    Ok(())
}

#[test]
fn scan_retains_strongest_per_security_and_checks_credential_bytes() {
    let mut open = ap("lab", 77);
    open.security = Security::Open;
    let list = strongest(vec![ap("lab", 10), ap("", 99), open, ap("lab", 42)]);
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].signal, Some(77));
    assert_eq!(list[1].signal, Some(42));
    let valid = |ssid: &str, password: &str, kind: &str| {
        serde_json::from_value::<Action>(json!({
            "action":"connect","ssid":ssid,"password":password,"security":kind,"hidden":true
        }))
        .unwrap()
        .validate()
        .is_ok()
    };
    assert!(valid("  lab ", &"f".repeat(64), "wpa"));
    assert!(valid("测试", "test-key", "wpa"));
    assert!(!valid(&"测".repeat(11), "test-key", "wpa"));
    assert!(!valid("x\n", "test-key", "wpa"));
    assert!(!valid("lab", "secret", "open"));
    assert!(!valid("lab", &"k".repeat(64), "wpa"));
}

#[test]
fn restore_system_auto_connect_is_required_independently_of_pug_reconnect() {
    let mut input = json!({
        "action":"connect", "ssid":"lab", "security":"open", "password":"", "hidden":false
    });
    let action = serde_json::from_value::<Action>(input.clone()).unwrap();
    assert!(action.validate().is_ok());
    assert_eq!(serde_json::to_value(action).unwrap(), input);
    for enabled in [false, true] {
        input["autoConnect"] = json!(enabled);
        assert!(serde_json::from_value::<Action>(input.clone()).is_err());
    }
    let enable = json!({"action":"enableAutoConnect", "id":"42"});
    assert!(
        serde_json::from_value::<Action>(enable)
            .unwrap()
            .validate()
            .is_ok()
    );
    let mut state = State::default();
    let mut wifi = card();
    state.observe(&wifi);
    wifi.current = None;
    wifi.saved[0].active = false;
    for enabled in [true, false] {
        state.configure(enabled, 5, 0);
        assert_eq!(state.check(&wifi, 300).is_some(), enabled);
    }
}

#[test]
fn reconnect_only_when_due_and_allowed_on_the_same_device() {
    let mut state = State::default();
    let mut wifi = card();
    state.observe(&wifi);
    wifi.current = None;
    wifi.saved[0].active = false;
    assert!(state.check(&wifi, 0).is_none());
    assert_eq!(state.policy.minutes, 60);
    state.configure(true, 60, 0);
    assert!(state.check(&wifi, 3599).is_none());
    assert_eq!(state.check(&wifi, 3600).unwrap().id, "42");
    state.attempted(3610, Err("连接失败"));
    assert!(state.check(&wifi, 7209).is_none());
    state.pause(true, 7210);
    assert!(state.check(&wifi, 14000).is_none());
    state.pause(false, 14000);
    wifi.saved[0].auto_connect = false;
    assert!(state.check(&wifi, 17600).is_none());
    wifi.saved[0].auto_connect = true;
    wifi.blocked = true;
    assert!(state.check(&wifi, 21200).is_none());
    wifi.blocked = false;
    wifi.backend = Backend::NetworkManager;
    assert!(state.check(&wifi, 24800).is_none());
    wifi.backend = Backend::Netplan;
    assert_eq!(state.check(&wifi, 28400).unwrap().ssid, "lab");
    wifi.saved.clear();
    state.observe(&wifi);
    assert!(state.check(&wifi, 32000).is_none());
}

#[test]
fn manual_disconnect_and_global_radio_changes_pause_affected_cards() {
    let mut state = State::default();
    let wifi = card();
    let off = Action::Radio { enabled: false };
    state.manual(&off, &wifi, &wifi, 1);
    assert!(!state.policy.paused);
    let mut disabled = wifi.clone();
    disabled.enabled = false;
    disabled.current = None;
    state.manual(&off, &wifi, &disabled, 2);
    assert!(state.policy.paused);
    state.manual(&Action::Radio { enabled: true }, &disabled, &wifi, 3);
    assert!(state.policy.paused);
    let connect = Action::Activate { id: "42".into() };
    state.manual(&connect, &disabled, &wifi, 4);
    assert!(!state.policy.paused);
    state.manual(&Action::Disconnect, &wifi, &disabled, 5);
    assert!(state.policy.paused);
    state.manual(&connect, &disabled, &wifi, 6);
    state.manual(&Action::Forget { id: "other".into() }, &wifi, &wifi, 7);
    assert!(!state.policy.paused);
    state.manual(&Action::Forget { id: "42".into() }, &wifi, &disabled, 8);
    assert!(state.policy.paused);
}

#[test]
fn connection_events_are_independent_of_reconnect_timer() {
    let mut observer = Observation::default();
    let link = |drops| {
        Some(interfaces::Link {
            drops,
            changes: drops * 2,
        })
    };
    let mut wifi = card();
    assert!(observer.update(&wifi, link(1), 1, None).is_empty());
    assert!(observer.update(&wifi, link(1), 2, None).is_empty());
    let events = observer.update(&wifi, link(2), 3, None);
    assert_eq!(events[0].event, "disconnected");
    assert_eq!(events[1].event, "connected");
    wifi.current = Some(ap("new", 90));
    let events = observer.update(&wifi, link(3), 4, Some("手动操作"));
    assert_eq!(events[0].ssid, "lab");
    assert_eq!(events[1].ssid, "new");
    assert_eq!(events[1].reason, "手动操作");
    wifi.current = None;
    assert_eq!(observer.update(&wifi, link(4), 5, None).len(), 1);
    assert!(observer.update(&wifi, link(4), 6, None).is_empty());
}

#[tokio::test]
async fn restore_keeps_wifi_history_and_policy_only_on_the_origin() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let origin = dir.path().join("pug.db");
    let backup = dir.path().join("backup.db");
    let db = Accounts::open(&origin, true).await?;
    db.initialize().await?;
    let now = 4_000_000;
    let mut state = State::default();
    state.configure(true, 15, now);
    state.observe(&card());
    state.pause(true, now);
    let events: Vec<_> = (0..25)
        .map(|i| event(now + i, "private-network", "connected", "自动连接"))
        .collect();
    history::save(db.pool(), "wlan0", &state, &events).await?;
    history::save(
        db.pool(),
        "wlan1",
        &State::default(),
        &[
            event(now, "test", "failed", "连接失败"),
            event(1, "old", "failed", "过期"),
        ],
    )
    .await?;
    history::prune(db.pool(), now).await?;
    db.close().await;
    Accounts::prepare_backup(&origin).await?;
    fs::copy(&origin, &backup)?;
    assert!(
        !fs::read(&backup)?
            .windows(15)
            .any(|bytes| bytes == b"private-network")
    );
    let db = Accounts::open(&origin, true).await?;
    assert!(history::load(db.pool(), "wlan0").await? == state);
    let page = history::read(db.pool(), None, 1, now).await?;
    assert_eq!(page.names, ["wlan0", "wlan1"]);
    assert_eq!(page.total, 26);
    assert_eq!(page.items.len(), 20);
    assert_eq!(page.items[0].time, now + 24);
    let page = history::read(db.pool(), Some("wlan0"), 2, now).await?;
    assert_eq!(page.items.len(), 5);
    assert_eq!(page.total, 25);
    db.close().await;
    Accounts::restore(&backup).await?;
    let target = Accounts::open(&backup, true).await?;
    assert!(history::load(target.pool(), "wlan0").await? == State::default());
    assert_eq!(history::read(target.pool(), None, 1, now).await?.total, 0);
    target.close().await;
    Ok(())
}
