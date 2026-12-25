mod args;
mod audit;
mod install;
pub(crate) mod lock;
mod manage;
mod prompt;

use std::path::Path;

use anyhow::{Result, ensure};
use args::{Cli, Command};
use clap::{CommandFactory, Parser};

use crate::{auth::Accounts, config::Config, http, update};

pub(crate) use install::{check_dir, check_file, check_root, legacy_active, private_dir};
pub(crate) const ROOT: &str = "/opt/pug";
pub(crate) const PROGRAM: &str = "/opt/pug/bin";
pub(crate) const BIN: &str = "/opt/pug/bin/pug";
pub(crate) const CACHE: &str = "/opt/pug/cache";
pub(crate) const BACKUP: &str = "/opt/pug/backup";
pub(crate) const LEGACY_PROGRAM: &str = "/usr/local/lib/pug";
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
    if matches!(
        command,
        Command::CheckUpdate | Command::Update { .. } | Command::UpdateWorker { .. }
    ) {
        update::require_enabled()?;
    }
    match command {
        Command::Logs { .. } | Command::Status => {}
        #[cfg(debug_assertions)]
        Command::Preview { .. } => {}
        _ => require_root()?,
    }
    // Hold the same maintenance lock until the event has been written. A
    // concurrent purge or reinstall must not replace the host's history.
    let _maintenance = match command {
        Command::Install { .. }
        | Command::Uninstall { .. }
        | Command::Start
        | Command::Restart
        | Command::Stop
        | Command::Backup { .. }
        | Command::Username
        | Command::ResetUsername
        | Command::ResetPassword
        | Command::Update { .. }
        | Command::UpdateWorker { .. }
        | Command::Rollback => Some(lock::maintenance()?),
        _ => None,
    };
    let result = execute(&command).await;
    audit::record(&command, &result).await;
    result.map(drop)
}

// A completed update or rollback returns the newly active version.
async fn execute(command: &Command) -> Result<Option<String>> {
    match command {
        Command::Install {
            host,
            port,
            base_path,
        } => install::install(*host, *port, base_path.clone()).await?,
        Command::Logs { lines, follow } => manage::logs(*lines, *follow)?,
        Command::Status => manage::status()?,
        Command::Backup { destination } => {
            let archive = crate::backup::command(destination).await?;
            println!("{}", archive.display());
        }
        Command::Uninstall { purge } => {
            install::check_root(Path::new(ROOT))?;
            install::uninstall(*purge).await?;
        }
        Command::TaskWorker { run_id } => {
            let history = install::local::worker_history()?;
            crate::tasks::run_worker(&history, *run_id).await?;
        }
        #[cfg(debug_assertions)]
        Command::Preview { wifi } => http::preview::run(*wifi).await?,
        Command::Serve => {
            let _service = lock::service()?;
            install::check_root(Path::new(ROOT))?;
            let cfg = config()?;
            tracing_subscriber::fmt()
                .with_max_level(cfg.log.level.parse::<tracing::Level>()?)
                .with_ansi(false)
                .init();
            ensure!(Path::new(DATABASE).is_file(), "Run pug install first");
            let (history, sessions) = install::local::prepare()?;
            let db = Accounts::with_local(Path::new(DATABASE), &history, &sessions).await?;
            db.username().await?;
            http::serve(cfg, db).await?;
        }
        Command::Start | Command::Restart | Command::Stop => {
            install::check_root(Path::new(ROOT))?;
            if matches!(command, Command::Stop) {
                manage::systemctl(&["stop", "pug.service"])?;
                // Keep the main database idle through its final checkpoint.
                let _service = lock::service()?;
                Accounts::prepare_backup(Path::new(DATABASE)).await?;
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
            install::check_root(Path::new(ROOT))?;
            let db = if matches!(command, Command::Username) {
                Accounts::portable(Path::new(DATABASE), false).await?
            } else {
                let (_, sessions) = install::local::prepare()?;
                Accounts::for_reset(Path::new(DATABASE), &sessions).await?
            };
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
        Command::UpdateWorker { id, version } => {
            let job = update::web::Job::new(id, version)?;
            install::check_root(Path::new(ROOT))?;
            return job.run(config()?).await;
        }
        Command::Update { .. } | Command::Rollback => {
            install::check_root(Path::new(ROOT))?;
            let cfg = config()?;
            return if let Command::Update { version } = command {
                update::install(&cfg.proxy.client()?, &cfg.http, version.as_deref()).await
            } else {
                update::rollback(&cfg.http).await
            };
        }
    }
    Ok(None)
}
