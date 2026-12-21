mod paths;
use super::{
    Accounts, CONFIG, DATABASE, ROOT, config, lock,
    manage::{address, systemctl},
    prompt,
};
use crate::{VERSION, config::BasePath, update};
use anyhow::{Context, Result, ensure};
pub use paths::check_root;
use paths::{BIN, LINK, SERVICE, UNIT};
use std::{
    fs,
    net::{IpAddr, TcpListener},
    os::unix::fs::symlink,
    path::Path,
};

pub async fn install(
    host: Option<IpAddr>,
    port: Option<u16>,
    base_path: Option<BasePath>,
) -> Result<()> {
    ensure!(
        Path::new("/run/systemd/system").is_dir(),
        "A running systemd system is required"
    );
    ensure!(
        Path::new("/run/dbus/system_bus_socket").exists(),
        "The system D-Bus is required"
    );
    let _lock = lock::maintenance()?;
    let fresh = paths::prepare()?;
    if Path::new(BIN).exists() {
        paths::verify_installed()?;
        println!("Pug is already installed.");
        // The download invoking install may be a different release.
        let status = std::process::Command::new(BIN).arg("status").status()?;
        ensure!(status.success(), "Check the installed service status");
        return Ok(());
    }
    let mut changes = Changes::default();
    if let Err(error) = changes.apply(host, port, base_path).await {
        changes.undo(fresh)?;
        return Err(error).context("Installation failed. Changes have been rolled back");
    }
    Ok(())
}

// Preserve the annotated template while applying first-install overrides.
fn initial_config(host: Option<IpAddr>, port: Option<u16>, base_path: Option<BasePath>) -> String {
    let base_path = base_path.unwrap_or_default();
    let path = toml::Value::String(base_path.as_str().to_owned());
    crate::config::TEMPLATE
        .replace(
            "127.0.0.1",
            &host.unwrap_or(IpAddr::from([127, 0, 0, 1])).to_string(),
        )
        .replace("port = 9527", &format!("port = {}", port.unwrap_or(9527)))
        .replace("base_path = \"/\"", &format!("base_path = {path}"))
}

#[derive(Default)]
struct Changes {
    config: bool,
    binary: bool,
    unit: bool,
    link: bool,
    enabled: bool,
    dirs: Vec<&'static str>,
}

impl Changes {
    async fn apply(
        &mut self,
        host: Option<IpAddr>,
        port: Option<u16>,
        base_path: Option<BasePath>,
    ) -> Result<()> {
        paths::preflight()?;
        if !Path::new(CONFIG).try_exists()? {
            let text = initial_config(host, port, base_path);
            paths::create(Path::new(CONFIG), text.as_bytes(), 0o600)?;
            self.config = true;
        } else {
            ensure!(
                host.is_none() && port.is_none() && base_path.is_none(),
                "Edit the existing /opt/pug/config.toml to change HTTP settings"
            );
        }
        let cfg = config()?;
        cfg.proxy.client()?;
        let addr = cfg.http.addr();
        drop(TcpListener::bind(addr).with_context(|| format!("Cannot listen on {addr}"))?);
        println!("Installing Pug {VERSION} in {ROOT}...");
        for dir in ["data", "backup", "cache"] {
            let exists = Path::new(ROOT).join(dir).try_exists()?;
            paths::private_dir(dir)?;
            if !exists {
                self.dirs.push(dir)
            }
        }
        let db = Accounts::open(Path::new(DATABASE), true).await?;
        let account = db.initialize().await?;
        db.close().await;
        paths::copy_binary()?;
        self.binary = true;
        fs::create_dir_all("/usr/local/bin")?;
        symlink(BIN, LINK)?;
        self.link = true;
        paths::create(Path::new(UNIT), SERVICE.as_bytes(), 0o644)?;
        self.unit = true;
        systemctl(&["daemon-reload"])?;
        self.enabled = true;
        systemctl(&["enable", "--now", "pug.service"])?;
        update::wait_ready(&cfg.http, VERSION).await?;
        println!("Pug is ready.\nAddress: {}", address(&cfg.http));
        if let Some((username, password)) = account {
            println!(
                "Username: {username}\nPassword: {password}\nSave these credentials now. They are shown only once."
            );
        } else {
            println!("Using your existing administrator account.");
        }
        Ok(())
    }

    // Undo only paths created by this attempt. Retained user data belongs to prior installs.
    fn undo(self, fresh: bool) -> Result<()> {
        if self.enabled {
            systemctl(&["disable", "--now", "pug.service"])?;
        }
        if self.unit {
            fs::remove_file(UNIT)?;
            systemctl(&["daemon-reload"])?;
        }
        if self.link {
            fs::remove_file(LINK)?;
        }
        if self.binary {
            fs::remove_file(BIN)?;
        }
        if self.config {
            fs::remove_file(CONFIG)?;
        }
        for dir in self.dirs {
            fs::remove_dir_all(Path::new(ROOT).join(dir))?;
        }
        if fresh {
            clean_root()?;
        }
        Ok(())
    }
}

fn clean_root() -> Result<()> {
    // A user may have put unrelated files here. Restrict cleanup to Pug's paths.
    let legacy_lock = Path::new(ROOT).join(".maintenance.lock");
    if legacy_lock.try_exists()? {
        fs::remove_file(legacy_lock)?;
    }
    fs::remove_file(Path::new(ROOT).join(".pug-install"))?;
    match fs::remove_dir(ROOT) {
        Err(e) if e.kind() == std::io::ErrorKind::DirectoryNotEmpty => {
            println!("Kept extra files in {ROOT}.")
        }
        other => other?,
    }
    Ok(())
}

pub fn uninstall(purge: bool) -> Result<()> {
    let installed = Path::new(BIN).try_exists()?;
    if installed {
        paths::verify_installed()?;
    }
    if purge {
        println!(
            "Delete Pug configuration, accounts and backups?\n{CONFIG}\n{ROOT}/data\n{ROOT}/backup\n{ROOT}/cache"
        );
        if !matches!(
            prompt::line("Continue? [y/N] ")?
                .to_ascii_lowercase()
                .as_str(),
            "y" | "yes"
        ) {
            return Ok(());
        }
    }
    if installed {
        systemctl(&["stop", "pug.service"])?;
    }
    let _service = lock::service()?;
    crate::reboot::disarm(purge)?;
    if installed {
        systemctl(&["disable", "pug.service"])?;
        fs::remove_file(UNIT)?;
        systemctl(&["daemon-reload"])?;
        fs::remove_file(LINK)?;
        fs::remove_file(BIN)?;
    }
    for name in ["cache", "backup"] {
        let dir = Path::new(ROOT).join(name);
        if dir.try_exists()? {
            fs::remove_dir_all(dir)?;
        }
    }
    if purge {
        fs::remove_file(CONFIG)?;
        fs::remove_dir_all(Path::new(ROOT).join("data"))?;
        clean_root()?;
        println!("Pug and its data have been removed.");
    } else {
        println!("Pug uninstalled. Configuration and data remain in {ROOT}.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn installed_address_matches_the_generated_config() -> Result<()> {
        let default: Config = toml::from_str(&initial_config(None, None, None))?;
        assert_eq!(address(&default.http), "http://127.0.0.1:9527/");
        let text = initial_config(
            Some("::1".parse()?),
            Some(18180),
            Some("/admin/pug".parse().unwrap()),
        );
        let cfg: Config = toml::from_str(&text)?;
        assert_eq!(address(&cfg.http), "http://[::1]:18180/admin/pug/");
        Ok(())
    }
}
