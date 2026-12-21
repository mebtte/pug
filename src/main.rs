mod auth;
mod cli;
mod config;
mod http;
mod reboot;
mod system;
mod update;

const VERSION: &str = match option_env!("PUG_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    cli::run().await
}
