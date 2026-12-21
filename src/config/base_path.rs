use serde::{Deserialize, Serialize};
use std::str::FromStr;

/// A literal path shared by the router, HTML base, cookies and CLI health checks.
/// The leading and trailing slashes let every caller append relative paths.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(try_from = "String")]
pub struct BasePath(String);

impl Default for BasePath {
    fn default() -> Self {
        Self("/".into())
    }
}

impl BasePath {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for BasePath {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl FromStr for BasePath {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value == "/" {
            return Ok(Self::default());
        }
        let path = value.strip_suffix('/').unwrap_or(value);
        // Restrict each segment to unreserved URL characters. The browser, reverse
        // proxy and Axum must all see the exact same path, including on redirects.
        let valid = path.strip_prefix('/').is_some_and(|rest| {
            rest.split('/').all(|part| {
                !matches!(part, "" | "." | "..")
                    && part.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~')
                    })
            })
        });
        if !valid {
            return Err("Invalid http.base_path. Use / or an absolute path such as /admin/pug/ with letters, digits, -, _, . or ~ in each segment".into());
        }
        Ok(Self(format!("{path}/")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn toml_and_cli_share_canonical_paths() {
        for (input, expected) in [
            ("/", "/"),
            ("/pug", "/pug/"),
            ("/ops/pug-2.0_~A/", "/ops/pug-2.0_~A/"),
        ] {
            assert_eq!(input.parse::<BasePath>().unwrap().as_str(), expected);
            let cfg = Config::parse(&format!("[http]\nbase_path='{input}'")).unwrap();
            let encoded = toml::to_string(&cfg).unwrap();
            assert_eq!(
                Config::parse(&encoded).unwrap().http.base_path.as_str(),
                expected
            );
        }
    }

    #[test]
    fn ambiguous_paths_and_template_metacharacters_are_rejected() {
        for input in [
            "",
            "pug",
            "//",
            "//example.org/",
            "/a//",
            "/a//b",
            "/./",
            "/a/../b",
            "/%2F",
            "/ops?x",
            "/p#q",
            "/:key",
            "/{*tail}",
            "/a\\b",
            "/a b",
            "/a;path",
            "/a\"b",
            "/a\r\n",
            "https://example.org/",
        ] {
            assert!(input.parse::<BasePath>().is_err(), "{input:?}");
        }
    }
}
