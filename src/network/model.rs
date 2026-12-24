use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Backend {
    NetworkManager,
    Netplan,
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Security {
    Open,
    Wpa,
    Sae,
    Unsupported,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessPoint {
    pub ssid: String,
    pub security: Security,
    pub signal: Option<u8>,
    pub frequency: Option<u32>,
    pub rate: Option<u32>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    pub id: String,
    pub ssid: String,
    pub auto_connect: bool,
    pub active: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wifi {
    pub name: String,
    pub backend: Backend,
    pub enabled: bool,
    pub blocked: bool,
    pub issue: Option<String>,
    pub current: Option<AccessPoint>,
    pub saved: Vec<Saved>,
}

#[derive(Serialize)]
pub struct Device {
    #[serde(flatten)]
    pub wifi: Wifi,
    pub reconnect: Reconnect,
    #[cfg(debug_assertions)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub simulated: bool,
}

// Keep secrets out of response types, Debug output and the local database.
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Radio {
        enabled: bool,
    },
    Disconnect,
    Activate {
        id: String,
    },
    Forget {
        id: String,
    },
    EnableAutoConnect {
        id: String,
    },
    Connect {
        ssid: String,
        security: Security,
        password: String,
        hidden: bool,
    },
}

impl Action {
    pub fn validate(&self) -> Result<(), &'static str> {
        let valid = match self {
            Self::Connect {
                ssid,
                security,
                password,
                ..
            } => {
                let valid_key = match security {
                    Security::Open => password.is_empty(),
                    Security::Wpa => {
                        (8..=63).contains(&password.len())
                            || (password.len() == 64
                                && password.bytes().all(|b| b.is_ascii_hexdigit()))
                    }
                    Security::Sae => (1..=63).contains(&password.len()),
                    Security::Unsupported => false,
                };
                valid_key && valid_ssid(ssid) && !password.chars().any(char::is_control)
            }
            Self::Activate { id } | Self::Forget { id } | Self::EnableAutoConnect { id } => {
                (1..=128).contains(&id.len()) && !id.chars().any(char::is_control)
            }
            _ => true,
        };
        valid
            .then_some(())
            .ok_or("请检查 Wi-Fi 名称, 加密方式和密码")
    }
}

pub fn valid_ssid(ssid: &str) -> bool {
    (1..=32).contains(&ssid.len()) && !ssid.chars().any(char::is_control)
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reconnect {
    pub enabled: bool,
    pub minutes: u8,
    pub paused: bool,
    pub last_check: Option<i64>,
    pub last_attempt: Option<i64>,
    pub result: Option<String>,
}

impl Default for Reconnect {
    fn default() -> Self {
        Self {
            enabled: false,
            minutes: 60,
            paused: false,
            last_check: None,
            last_attempt: None,
            result: None,
        }
    }
}
