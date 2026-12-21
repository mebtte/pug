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
    /// Install Pug and start the service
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
    /// Run in the foreground
    Serve,
    #[command(hide = true)]
    ScheduledReboot,
    /// Start the service
    Start,
    /// Stop the service
    Stop,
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
    /// Install the latest signed release
    #[command(hide = !crate::update::ENABLED)]
    Update,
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
    fn options_are_validated() {
        <Cli as clap::CommandFactory>::command().debug_assert();
        assert!(Cli::try_parse_from(["pug", "install", "--port", "0"]).is_err());
        assert!(Cli::try_parse_from(["pug", "install", "--host", "::1"]).is_ok());
        assert!(Cli::try_parse_from(["pug", "install", "--base-path", "/ops/pug/"]).is_ok());
        assert!(Cli::try_parse_from(["pug", "install", "--base-path", "/../"]).is_err());
        assert!(Cli::try_parse_from(["pug", "logs", "-f", "-n", "10"]).is_ok());
        assert!(Cli::try_parse_from(["pug", "config", "check"]).is_ok());
    }
}
