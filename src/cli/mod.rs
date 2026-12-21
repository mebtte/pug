mod args;
mod install;
pub(crate) mod lock;
mod manage;
mod prompt;

use std::path::Path;

use anyhow::{Result, ensure};
use args::{Cli, Command};
use clap::{CommandFactory, Parser};

use crate::{auth::Accounts, config::Config, http, update};

pub(crate) const ROOT: &str = "/opt/pug";
const CONFIG: &str = "/opt/pug/config.toml";
const DATABASE: &str = "/opt/pug/data/pug.db";

fn require_root() -> Result<()> {
    ensure!(
        cfg!(target_os = "linux"),
        "This command requires Ubuntu Linux"
    );
    // Only read the effective identity. All privileged state lives in root-owned paths.
    ensure!(
        unsafe { libc::geteuid() } == 0,
        "Run this command as root (sudo pug ...)"
    );
    Ok(())
}

fn config() -> Result<Config> {
    Config::load(Path::new(CONFIG))
}

pub async fn run() -> Result<()> {
    if std::env::args_os().len() == 1 {
        Cli::command().print_help()?;
        return Ok(());
    }
    let command = Cli::parse().command;
    if matches!(command, Command::CheckUpdate | Command::Update) {
        update::require_enabled()?;
    }
    if !matches!(command, Command::Logs { .. } | Command::Status) {
        require_root()?;
    }
    match command {
        Command::Install {
            host,
            port,
            base_path,
        } => install::install(host, port, base_path).await?,
        Command::Logs { lines, follow } => manage::logs(lines, follow)?,
        Command::Status => manage::status()?,
        Command::Uninstall { purge } => {
            let _lock = lock::maintenance()?;
            install::check_root(Path::new(ROOT))?;
            install::uninstall(purge)?;
        }
        Command::ScheduledReboot => crate::reboot::run_due()?,
        Command::Serve => {
            let _service = lock::service()?;
            install::check_root(Path::new(ROOT))?;
            let cfg = config()?;
            tracing_subscriber::fmt()
                .with_max_level(cfg.log.level.parse::<tracing::Level>()?)
                .with_ansi(false)
                .init();
            ensure!(Path::new(DATABASE).is_file(), "Run pug install first");
            let db = Accounts::open(Path::new(DATABASE), true).await?;
            db.username().await?;
            http::serve(cfg, db).await?;
        }
        Command::Start | Command::Restart | Command::Stop => {
            let _lock = lock::maintenance()?;
            install::check_root(Path::new(ROOT))?;
            if matches!(command, Command::Stop) {
                manage::systemctl(&["stop", "pug.service"])?;
            } else {
                let cfg = config()?;
                cfg.proxy.client()?;
                let verb = if matches!(command, Command::Start) {
                    "start"
                } else {
                    "restart"
                };
                manage::systemctl(&[verb, "pug.service"])?;
                update::wait_ready(&cfg.http, crate::VERSION).await?;
            }
        }
        Command::Config { action } => {
            let cfg = config()?;
            if action.is_some() {
                cfg.proxy.client()?;
                println!("Configuration is valid.");
            } else {
                println!("{}", toml::to_string_pretty(&cfg)?);
            }
        }
        Command::Username | Command::ResetUsername | Command::ResetPassword => {
            let _lock = lock::maintenance()?;
            install::check_root(Path::new(ROOT))?;
            let db = Accounts::open(Path::new(DATABASE), false).await?;
            match command {
                Command::Username => println!("{}", db.username().await?),
                Command::ResetUsername => prompt::reset_username(&db).await?,
                _ => prompt::reset_password(&db).await?,
            }
        }
        Command::CheckUpdate => {
            let result = update::check(&config()?.proxy.client()?).await?;
            let notes: String = result
                .notes
                .chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect();
            println!(
                "Current version: {}\nLatest version:  {}\n{}\n{}",
                crate::VERSION,
                result.version,
                result.url,
                notes
            );
        }
        Command::Update | Command::Rollback => {
            let _lock = lock::maintenance()?;
            install::check_root(Path::new(ROOT))?;
            let cfg = config()?;
            if matches!(command, Command::Update) {
                update::install(&cfg.proxy.client()?, &cfg.http).await?;
            } else {
                update::rollback(&cfg.http).await?;
            }
        }
    }
    Ok(())
}
