use super::{
    Properties, Security,
    activation::draft,
    points::access_point,
    profiles::{Settings, WIFI, describe, with_auto_connect},
};
use zbus::zvariant::{LE, Value, serialized::Context, to_bytes};

#[test]
fn scan_distinguishes_personal_security_from_enterprise_and_legacy() {
    let mut ap = Properties::from([
        (
            "Ssid".into(),
            Value::from("Cafe: 新".as_bytes()).try_into().unwrap(),
        ),
        ("WpaFlags".into(), 0u32.into()),
        ("Frequency".into(), 5180u32.into()),
        ("Strength".into(), 75u8.into()),
    ]);
    for (flags, rsn, security) in [
        (0u32, 0u32, Security::Open),
        (1, 0x500, Security::Wpa),
        (1, 0x400, Security::Sae),
        (1, 0x200, Security::Unsupported),
        (1, 0, Security::Unsupported),
    ] {
        ap.insert("Flags".into(), flags.into());
        ap.insert("RsnFlags".into(), rsn.into());
        let point = access_point(&ap).unwrap();
        assert!(point.security == security);
        assert_eq!(
            (point.ssid.as_str(), point.frequency, point.signal),
            ("Cafe: 新", Some(5180), Some(75))
        );
    }
    ap.insert("Ssid".into(), Value::from(vec![0xffu8]).try_into().unwrap());
    assert!(access_point(&ap).is_none());
}

#[test]
fn restore_lists_only_host_profiles_matching_the_current_adapter() {
    let entry = draft("wlan2", "家", Security::Sae, "passphrase", true).unwrap();
    let wire = to_bytes(Context::new_dbus(LE, 0), &entry).unwrap();
    let (mut fields, _): (Settings, _) = wire.deserialize().unwrap();
    let wifi = fields.get_mut(WIFI).unwrap();
    assert!(bool::try_from(&wifi["hidden"]).unwrap());
    wifi.insert(
        "mac-address".into(),
        Value::from(vec![2u8, 3, 4, 5, 6, 7]).try_into().unwrap(),
    );
    fields
        .get_mut("connection")
        .unwrap()
        .insert("uuid".into(), Value::from("target").try_into().unwrap());
    assert_eq!(
        <&str>::try_from(&fields["802-11-wireless-security"]["key-mgmt"]).unwrap(),
        "sae"
    );
    let mac = "02:03:04:05:06:07";
    assert!(describe(&fields, "wlan2", "02:03:04:05:06:08").is_none());
    assert!(describe(&fields, "wlan0", mac).is_none());
    let saved = describe(&fields, "wlan2", mac).unwrap();
    assert_eq!(
        (saved.id.as_str(), saved.ssid.as_str(), saved.auto_connect),
        ("target", "家", true)
    );
    assert!(
        !serde_json::to_string(&saved)
            .unwrap()
            .contains("passphrase")
    );
    fields
        .get_mut(WIFI)
        .unwrap()
        .insert("mode".into(), Value::from("ap").try_into().unwrap());
    assert!(describe(&fields, "wlan2", mac).is_none());
}

#[test]
fn restore_reads_the_host_setting_and_enables_only_auto_connect() {
    let entry = draft("wlan0", "Cafe", Security::Open, "", false).unwrap();
    let wire = to_bytes(Context::new_dbus(LE, 0), &entry).unwrap();
    let (mut fields, _): (Settings, _) = wire.deserialize().unwrap();
    let general = fields.get_mut("connection").unwrap();
    assert!(bool::try_from(&general["autoconnect"]).unwrap());
    general.insert("uuid".into(), Value::from("target").try_into().unwrap());
    general.insert("autoconnect-priority".into(), 20i32.into());
    let expected = fields.clone();

    // A profile created outside Pug can explicitly disable system auto-connect.
    let saved = |settings: &Settings| describe(settings, "wlan0", "").unwrap();
    fields
        .get_mut("connection")
        .unwrap()
        .insert("autoconnect".into(), false.into());
    assert!(!saved(&fields).auto_connect);
    let updated = with_auto_connect(fields).unwrap();
    assert_eq!(updated, expected);
    assert!(saved(&updated).auto_connect);
}
