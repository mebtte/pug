use clap::{Parser, Subcommand};
use std::net::IpAddr;

#[derive(Parser)]
#[command(name="pug",version=crate::VERSION,about="A lightweight Linux management panel",arg_required_else_help=true)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Install or repair Pug, restoring data and schedules from an extracted backup
    Install {
        /// Listening IP address (default 127.0.0.1)
        #[arg(long)]
        host: Option<IpAddr>,
        /// Listening port (default 9527)
        #[arg(long,value_parser=clap::value_parser!(u16).range(1..))]
        port: Option<u16>,
        /// Panel and API base path (default /)
        #[arg(long)]
        base_path: Option<crate::config::BasePath>,
    },
    /// Uninstall Pug, keeping configuration and data by default
    Uninstall {
        /// Also delete Pug configuration, accounts, and data after confirmation
        #[arg(long)]
        purge: bool,
    },
    /// Start the local macOS development API
    #[cfg(debug_assertions)]
    #[command(hide = true)]
    Preview {
        /// Use isolated simulated wireless adapters
        #[arg(long)]
        wifi: bool,
    },
    /// Run in the foreground
    Serve,
    #[command(hide = true)]
    TaskWorker {
        #[arg(value_parser = clap::value_parser!(i64).range(1..))]
        run_id: i64,
    },
    /// Start the service
    Start,
    /// Stop the service
    Stop,
    /// Back up Pug online to an existing directory or a new .tar.gz file
    Backup {
        /// Output directory (default: current directory) or archive filename
        #[arg(default_value = ".")]
        destination: std::path::PathBuf,
    },
    /// Validate configuration and restart the service
    Restart,
    /// Show service status
    Status,
    /// Show service logs
    Logs {
        /// Continue streaming new entries
        #[arg(short, long)]
        follow: bool,
        /// Number of recent entries
        #[arg(short = 'n', long, default_value_t = 100)]
        lines: u32,
    },
    /// Show or validate the configuration
    Config {
        #[command(subcommand)]
        action: Option<ConfigAction>,
    },
    /// Show the administrator username
    Username,
    /// Change the administrator username
    ResetUsername,
    /// Reset the administrator password
    ResetPassword,
    /// Check GitHub Releases for updates
    #[command(hide = !crate::update::ENABLED)]
    CheckUpdate,
    /// Verify and install a newer GitHub release
    #[command(hide = !crate::update::ENABLED)]
    Update {
        /// Target version in x.y.z format (default: latest release)
        version: Option<String>,
    },
    // Invoked by the transient update service after panel confirmation.
    #[command(hide = true)]
    UpdateWorker { id: String, version: String },
    /// Restore the previous executable
    Rollback,
}

#[derive(Subcommand)]
pub enum ConfigAction {
    /// Validate the configuration
    Check,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staged_executable_reports_the_release_version() {
        // The updater probes a private copy before renaming it to pug.
        let Err(output) = Cli::try_parse_from(["next", "--version"]) else {
            panic!("expected version output");
        };
        assert_eq!(output.kind(), clap::error::ErrorKind::DisplayVersion);
        assert_eq!(output.to_string(), format!("pug {}\n", crate::VERSION));
    }

    #[test]
    fn options_are_validated() {
        <Cli as clap::CommandFactory>::command().debug_assert();
        assert!(Cli::try_parse_from(["pug", "install", "--port", "0"]).is_err());
        assert!(Cli::try_parse_from(["pug", "install", "--host", "::1"]).is_ok());
        assert!(Cli::try_parse_from(["pug", "install", "--base-path", "/ops/pug/"]).is_ok());
        assert!(Cli::try_parse_from(["pug", "install", "--base-path", "/../"]).is_err());
        assert!(Cli::try_parse_from(["pug", "logs", "-f", "-n", "10"]).is_ok());
        for args in [
            vec!["pug", "backup"],
            vec!["pug", "backup", "/mnt/backups"],
            vec!["pug", "backup", "/mnt/my backups/pug.tar.gz"],
        ] {
            assert!(matches!(
                Cli::try_parse_from(args).unwrap().command,
                Command::Backup { .. }
            ));
        }
        assert!(Cli::try_parse_from(["pug", "backup", "one", "two"]).is_err());
        assert!(Cli::try_parse_from(["pug", "config", "check"]).is_ok());
        assert!(Cli::try_parse_from(["pug", "update"]).is_ok());
        assert!(matches!(
            Cli::try_parse_from(["pug", "update", "1.2.3"]).unwrap().command,
            Command::Update { version: Some(tag) } if tag == "1.2.3"
        ));
        assert!(Cli::try_parse_from(["pug", "task-worker", "17"]).is_ok());
        assert!(Cli::try_parse_from(["pug", "task-worker", "0"]).is_err());
        assert!(Cli::try_parse_from(["pug", "task-worker", "17", "extra"]).is_err());
    }
}
