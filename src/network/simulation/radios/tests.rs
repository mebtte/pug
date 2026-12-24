use super::*;
use crate::network::model::Security;

fn connect(ssid: &str, password: &str, hidden: bool) -> Action {
    Action::Connect {
        ssid: ssid.into(),
        security: Security::Sae,
        password: password.into(),
        hidden,
    }
}

#[test]
fn restore_hidden_profiles_without_credentials_or_forgotten_networks() -> Outcome<()> {
    let mut radios = Radios::default();
    assert_eq!(radios.names(), ["sim0", "sim1"]);
    let initial = serde_json::to_string(&radios).unwrap();
    for invalid in [
        connect("Pug-Lab", "bad-password", false),
        connect("Pug-Guest", "pug-wifi", true),
        connect("Hidden", "pug-wifi", false),
    ] {
        assert!(radios.change("sim0", &invalid).is_err());
        assert_eq!(serde_json::to_string(&radios).unwrap(), initial);
    }
    radios.change("sim0", &connect("Hidden", "pug-wifi", true))?;
    assert!(!radios.scan().iter().any(|ap| ap.ssid == "Hidden"));
    let status = radios.status("sim0").unwrap();
    let id = status.saved.iter().find(|p| p.active).unwrap().id.clone();
    assert_eq!(status.current.unwrap().ssid, "Hidden");
    radios.drop_link("sim0")?;
    let snapshot = serde_json::to_string(&radios).unwrap();
    assert!(!snapshot.contains("pug-wifi"));
    let mut restored: Radios = serde_json::from_str(&snapshot).unwrap();
    let activate = Action::Activate { id: id.clone() };
    assert!(restored.change("sim1", &activate).is_err());
    restored.change("sim0", &activate)?;
    let point = restored.status("sim0").unwrap().current.unwrap();
    assert!(point.security == Security::Sae);
    restored.change("sim0", &Action::Forget { id })?;
    let mut restored: Radios =
        serde_json::from_str(&serde_json::to_string(&restored).unwrap()).unwrap();
    assert!(restored.status("sim0").unwrap().current.is_none());
    assert!(restored.change("sim0", &activate).is_err());
    Ok(())
}

#[test]
fn global_switch_drops_both_links_and_respects_independent_radio_settings() -> Outcome<()> {
    let mut radios = Radios::default();
    let off = Action::Radio { enabled: false };
    let on = Action::Radio { enabled: true };
    let id = radios.status("sim1").unwrap().saved[0].id.clone();
    let activate = Action::Activate { id };
    radios.change("sim1", &activate)?;
    radios.change("sim0", &off)?;
    for name in radios.names() {
        let card = radios.status(&name).unwrap();
        assert!(!card.enabled && card.current.is_none());
        assert!(card.saved.iter().all(|p| !p.active));
    }
    assert!(radios.change("sim1", &activate).is_err());
    assert!(radios.change("sim1", &on).is_err());
    radios.change("sim0", &on)?;
    assert!(radios.status("sim1").unwrap().enabled);
    radios.change("sim1", &off)?;
    radios.change("sim0", &off)?;
    radios.change("sim0", &on)?;
    assert!(!radios.status("sim1").unwrap().enabled);
    assert!(radios.change("wlan0", &off).is_err());
    Ok(())
}

#[test]
fn restore_manual_profile_setting_and_open_connection_independently() -> Outcome<()> {
    let mut radios = Radios::default();
    let manual = radios
        .status("sim0")
        .unwrap()
        .saved
        .into_iter()
        .find(|p| !p.auto_connect)
        .unwrap();
    radios.change(
        "sim0",
        &Action::EnableAutoConnect {
            id: manual.id.clone(),
        },
    )?;
    radios.change(
        "sim0",
        &Action::Connect {
            ssid: "Pug-Guest".into(),
            security: Security::Open,
            password: String::new(),
            hidden: false,
        },
    )?;
    let snapshot = serde_json::to_vec(&radios).unwrap();
    let restored: Radios = serde_json::from_slice(&snapshot).unwrap();
    let card = restored.status("sim0").unwrap();
    assert_eq!(card.current.unwrap().ssid, "Pug-Guest");
    assert_eq!(card.saved.iter().filter(|p| p.active).count(), 1);
    assert!(
        card.saved
            .iter()
            .any(|p| p.id == manual.id && p.auto_connect && !p.active)
    );
    assert!(restored.status("sim1").unwrap().current.is_none());
    Ok(())
}
