use crate::network::{
    backend::Outcome,
    model::{AccessPoint, Security},
};

fn point(ssid: &str, security: Security, signal: u8, frequency: u32, rate: u32) -> AccessPoint {
    AccessPoint {
        ssid: ssid.into(),
        security,
        signal: Some(signal),
        frequency: Some(frequency),
        rate: Some(rate),
    }
}

pub(super) fn studio() -> AccessPoint {
    point("Pug-Studio", Security::Wpa, 89, 5180, 866)
}

pub(super) fn office() -> AccessPoint {
    point("Pug-Office", Security::Wpa, 48, 2437, 144)
}

pub(super) fn guest() -> AccessPoint {
    point("Pug-Guest", Security::Open, 62, 2412, 144)
}

pub(super) fn nearby() -> Vec<AccessPoint> {
    vec![
        studio(),
        point("Pug-Lab", Security::Sae, 78, 6115, 1200),
        guest(),
        office(),
        point("Pug-Enterprise", Security::Unsupported, 31, 5220, 433),
    ]
}

pub(super) fn connect(
    ssid: &str,
    security: Security,
    password: &str,
    hidden: bool,
) -> Outcome<AccessPoint> {
    // Hidden networks can supply their own SSID. Visible networks must match the scan.
    let point = match nearby().into_iter().find(|ap| ap.ssid == ssid) {
        Some(ap) if ap.security == security => ap,
        None if hidden => point(ssid, security, 71, 5200, 433),
        _ => return Err("请检查 Wi-Fi 名称和加密方式"),
    };
    if security != Security::Open && password != "pug-wifi" {
        return Err("模拟 Wi-Fi 密码错误, 请使用演示密码");
    }
    Ok(point)
}
