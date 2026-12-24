use std::{
    env, fs,
    net::{IpAddr, SocketAddr},
    path::Path,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use ipnet::IpNet;
use reqwest::{Client, NoProxy, Proxy, Url};
use serde::{Deserialize, Serialize};

mod base_path;
pub use base_path::BasePath;

pub const TEMPLATE: &str = include_str!("../config.example.toml");

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub http: Http,
    pub proxy: Proxies,
    pub tasks: Tasks,
    pub log: Log,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Tasks {
    pub users: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Http {
    pub host: IpAddr,
    pub port: u16,
    pub base_path: BasePath,
    pub trusted_proxies: Vec<String>,
}

impl Default for Http {
    fn default() -> Self {
        Self {
            host: IpAddr::from([127, 0, 0, 1]),
            port: 9527,
            base_path: BasePath::default(),
            trusted_proxies: Vec::new(),
        }
    }
}

impl Http {
    pub fn addr(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }

    pub fn trusted_networks(&self) -> Result<Vec<IpNet>> {
        self.trusted_proxies
            .iter()
            .map(|s| {
                s.parse::<IpNet>()
                    .or_else(|_| s.parse::<IpAddr>().map(IpNet::from))
                    .with_context(|| format!("Invalid trusted proxy address: {s}"))
            })
            .collect()
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Proxies {
    pub http: String,
    pub https: String,
    pub no_proxy: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Log {
    pub level: String,
}

impl Default for Log {
    fn default() -> Self {
        Self {
            level: "info".to_owned(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let contents =
            fs::read_to_string(path).with_context(|| format!("Cannot read {}", path.display()))?;
        Self::parse(&contents)
            .with_context(|| format!("Invalid configuration in {}", path.display()))
    }

    fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text)?;
        ensure!(config.http.port > 0, "http.port must be in 1..=65535");
        config.http.trusted_networks()?;
        config
            .log
            .level
            .parse::<tracing::Level>()
            .context("Invalid log.level")?;
        config.proxy.validate()?;
        Ok(config)
    }
}

impl Proxies {
    fn validate(&self) -> Result<()> {
        for (name, value) in [("http", &self.http), ("https", &self.https)] {
            if !value.is_empty() {
                ensure!(
                    Url::parse(value).is_ok_and(|url| url.has_host()
                        && matches!(url.scheme(), "http" | "https" | "socks5" | "socks5h")),
                    "Invalid proxy.{name} URL"
                );
            }
        }
        Ok(())
    }

    // reqwest switches off automatic discovery as soon as a manual proxy is added.
    // Resolve each field independently so a TOML override preserves the other two.
    fn resolved(&self, read: impl Fn(&str) -> Option<String>) -> Self {
        let field = |v: &str, key: &str| {
            if v.is_empty() {
                read(key)
                    .or_else(|| read(&key.to_ascii_lowercase()))
                    .unwrap_or_default()
            } else {
                v.to_owned()
            }
        };
        Self {
            http: field(&self.http, "HTTP_PROXY"),
            https: field(&self.https, "HTTPS_PROXY"),
            no_proxy: field(&self.no_proxy, "NO_PROXY"),
        }
    }

    pub fn client(&self) -> Result<Client> {
        let proxy = self.resolved(|key| env::var(key).ok());
        proxy.validate()?;
        let skip = NoProxy::from_string(&proxy.no_proxy);
        let mut builder = Client::builder()
            .no_proxy()
            .user_agent(format!("pug/{}", crate::VERSION))
            .connect_timeout(Duration::from_secs(10))
            .read_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(300));
        if !proxy.http.is_empty() {
            builder = builder.proxy(Proxy::http(proxy.http)?.no_proxy(skip.clone()));
        }
        if !proxy.https.is_empty() {
            builder = builder.proxy(Proxy::https(proxy.https)?.no_proxy(skip));
        }
        Ok(builder.build()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_and_validation() {
        for input in ["", TEMPLATE, "[http]\ntrusted_proxies=['::1','10.0.0.0/8']"] {
            let cfg = Config::parse(input).unwrap();
            assert_eq!(cfg.http.addr().to_string(), "127.0.0.1:9527");
            assert_eq!(cfg.http.base_path.as_str(), "/");
        }
        for input in [
            "[http]\nport=0",
            "[http]\nbase_path='/../admin/'",
            "[http]\nprot=42",
            "[http]\ntrusted_proxies=['invalid']",
            "[proxy]\nhttps='invalid'",
            "[log]\nlevel='verbose'",
        ] {
            assert!(Config::parse(input).is_err());
        }
    }

    #[test]
    fn proxy_precedence_is_per_field() {
        let cfg = Config::parse("[proxy]\nhttps='http://localhost:7890'").unwrap();
        let p = cfg.proxy.resolved(|key| Some(key.to_owned()));
        assert_eq!(p.http, "HTTP_PROXY");
        assert_eq!(p.https, "http://localhost:7890");
        assert_eq!(p.no_proxy, "NO_PROXY");
    }
}
