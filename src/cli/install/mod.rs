mod changes;
mod data;
mod legacy;
pub(crate) mod local;
mod paths;
mod program;
mod uninstall;

use super::{Accounts, BIN, CONFIG, DATABASE, ROOT, config, lock, manage::address};
use crate::{VERSION, config::BasePath, update};
use anyhow::{Context, Result, ensure};
use changes::Changes;
pub use data::check_root;
pub(crate) use legacy::active as legacy_active;
pub use paths::{check_dir, check_file, private_dir};
use program::Program;
use std::{
    net::{IpAddr, TcpListener},
    os::unix::process::CommandExt,
    path::Path,
    process::Command,
};
use tokio::signal::unix::{SignalKind, signal};
pub use uninstall::uninstall;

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
    let root = Path::new(ROOT);
    let fresh = data::fresh(root)?;
    let program = Program::inspect()?;
    ensure!(
        !fresh || program.absent(),
        "Restore {ROOT} before repairing Pug"
    );
    // A second download might be a different release. Let the installed build
    // repair its own resources without replacing it or changing its schema.
    if program.binary && std::env::current_exe()? != Path::new(BIN).canonicalize()? {
        return Err(Command::new(BIN)
            .args(std::env::args_os().skip(1))
            .exec()
            .into());
    }
    ensure!(
        fresh || (host.is_none() && port.is_none() && base_path.is_none()),
        "Edit the existing {CONFIG} to change HTTP settings"
    );
    let initial = fresh.then(|| initial_config(host, port, base_path));
    // A failed fresh restore removes its new history database on rollback.
    // Let the new service hand jobs to systemd only after installation commits.
    let migrating = program.legacy;
    let _pause = (program.absent() || migrating)
        .then(lock::pause_launches)
        .transpose()?;
    // Keep the one-time switch and its rollback alive across Ctrl+C and SSH
    // disconnects, as the regular updater does during a program replacement.
    let _signals = if migrating {
        crate::tasks::ensure_idle().await?;
        Some((
            signal(SignalKind::interrupt())?,
            signal(SignalKind::hangup())?,
        ))
    } else {
        None
    };
    let mut changes = Changes::default();
    if let Err(error) = apply(&mut changes, program, initial).await {
        changes
            .undo()
            .with_context(|| format!("Installation failed: {error:#}. Rollback failed"))?;
        return Err(error).context("Installation failed");
    }
    if migrating {
        // The service now owns the new copies. Cleanup must never roll it back.
        if let Err(error) = legacy::finish() {
            eprintln!("Warning: Pug is installed, check the old installation files: {error:#}");
        }
    }
    Ok(())
}

async fn apply(changes: &mut Changes, program: Program, initial: Option<String>) -> Result<()> {
    let root = Path::new(ROOT);
    if let Some(text) = &initial {
        changes.dir(root, false)?;
        changes.create(Path::new(CONFIG), text.as_bytes(), 0o600)?;
    }
    let cfg = config()?;
    cfg.proxy.client()?;

    let enabled = program.unit && program::service_state("is-enabled")?;
    let mut running = program::service_state("is-active")?;
    ensure!(!running || program.unit, "Another pug.service is active");
    if running && !program.binary {
        changes.stop_for_repair()?;
        running = false;
    }
    // Exclude foreground servers while restoring data. Release the service
    // lock before systemd starts Pug, keeping the maintenance lock throughout.
    let service = if !running {
        let lock = lock::service()?;
        let addr = cfg.http.addr();
        drop(
            TcpListener::bind(addr)
                .with_context(|| format!("Cannot listen on {addr}. Check {CONFIG}"))?,
        );
        Some(lock)
    } else {
        None
    };
    changes.dir(&root.join("data"), true)?;
    let account = if initial.is_some() {
        changes.new_database(Path::new(DATABASE));
        let db = Accounts::portable(Path::new(DATABASE), true).await?;
        let account = db.initialize().await?;
        db.close().await;
        account
    } else {
        if !program.binary {
            println!(
                "Restoring {ROOT}. Enabled schedules will use the system timezone ({}).",
                crate::system::local_timezone()
            );
            Accounts::restore(Path::new(DATABASE)).await?;
        }
        None
    };
    if program.legacy {
        legacy::stage(changes)?;
    } else if program.absent() {
        // A fresh restore or reinstall starts with empty local databases.
        // Repairs preserve the host's sessions and task history.
        crate::tasks::ensure_idle().await?;
        local::purge()?;
        changes.new_local_databases();
    }
    changes.install_program(&program)?;
    paths::allow_cli(root)?;
    drop(service);
    changes.start(running, enabled)?;
    update::wait_ready(&cfg.http, VERSION).await?;

    println!("Pug {VERSION} is ready.\nAddress: {}", address(&cfg.http));
    if let Some((username, password)) = account {
        println!(
            "Username: {username}\nPassword: {password}\nSave these credentials now. They are shown only once."
        );
    } else {
        println!("Using your existing administrator account.");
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
