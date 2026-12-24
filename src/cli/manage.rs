use anyhow::{Context, Result, ensure};
use std::process::Command;

pub fn address(http: &crate::config::Http) -> String {
    format!("http://{}{}", http.addr(), http.base_path.as_str())
}

pub fn systemctl(args: &[&str]) -> Result<()> {
    let status = Command::new("/usr/bin/systemctl")
        .args(args)
        .status()
        .context("Cannot run systemctl")?;
    ensure!(status.success(), "systemctl {} failed", args.join(" "));
    Ok(())
}

pub fn status() -> Result<()> {
    println!(
        "Pug {}\nProgram: {}\nData directory: {}\nConfig: {}",
        crate::VERSION,
        super::BIN,
        super::ROOT,
        super::CONFIG
    );
    if let Ok(config) = super::config() {
        println!("Listen: {}", address(&config.http));
    }
    systemctl(&["status", "pug.service", "--no-pager", "--lines=0"])
}

pub fn logs(lines: u32, follow: bool) -> Result<()> {
    let mut command = Command::new("/usr/bin/journalctl");
    command.args(["--no-pager", "-u", "pug.service", "-n", &lines.to_string()]);
    if follow {
        command.arg("-f");
    }
    ensure!(command.status()?.success(), "Cannot read service logs");
    Ok(())
}
