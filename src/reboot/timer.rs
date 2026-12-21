use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use tempfile::NamedTempFile;

use super::{Plan, plan};

const SERVICE: &str = "pug-reboot.service";
const TIMER: &str = "pug-reboot.timer";
const HEADER: &str = "# Managed by Pug. Edit schedules in the panel.\n";
const UNITS: &str = "/etc/systemd/system";

fn systemctl(args: &[&str]) -> Result<()> {
    let result = Command::new("/usr/bin/systemctl").args(args).output()?;
    ensure!(
        result.status.success(),
        "systemctl {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

pub fn write(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let parent = path.parent().context("Invalid destination")?;
    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(data)?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Unit {
    Missing,
    Managed,
    Foreign,
}

fn inspect(path: &Path) -> Result<Unit> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Unit::Missing),
        Err(e) => Err(e.into()),
        Ok(meta) if meta.is_file() && fs::read(path)?.starts_with(HEADER.as_bytes()) => {
            Ok(Unit::Managed)
        }
        Ok(_) => Ok(Unit::Foreign),
    }
}

fn timer(lines: &[String]) -> String {
    format!(
        "{HEADER}[Unit]\nDescription=Pug scheduled reboot\n\n[Timer]\n{}\nAccuracySec=1s\nPersistent=false\nUnit={SERVICE}\n\n[Install]\nWantedBy=timers.target\n",
        lines.join("\n")
    )
}

pub fn remove() -> Result<()> {
    let service = Path::new(UNITS).join(SERVICE);
    let timer_file = Path::new(UNITS).join(TIMER);
    let has_service = inspect(&service)? == Unit::Managed;
    let has_timer = inspect(&timer_file)? == Unit::Managed;
    if has_timer {
        systemctl(&["disable", "--now", TIMER])?;
        fs::remove_file(&timer_file)?;
    }
    if has_service {
        systemctl(&["stop", SERVICE])?;
        fs::remove_file(&service)?;
    }
    if has_service || has_timer {
        systemctl(&["daemon-reload"])?;
    }
    Ok(())
}

pub fn sync(plans: &[Plan]) -> Result<()> {
    let lines = plan::calendar(plans)?;
    if lines.is_empty() {
        return remove();
    }
    let service = Path::new(UNITS).join(SERVICE);
    let timer_file = Path::new(UNITS).join(TIMER);
    for path in [&service, &timer_file] {
        ensure!(
            inspect(path)? != Unit::Foreign,
            "Unexpected file at {}",
            path.display()
        );
    }

    let unit = format!(
        "{HEADER}[Unit]\nDescription=Pug scheduled reboot\n\n[Service]\nType=oneshot\nExecStart=/opt/pug/pug scheduled-reboot\n"
    );
    write(&service, unit.as_bytes(), 0o644)?;
    write(&timer_file, timer(&lines).as_bytes(), 0o644)?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", TIMER])?;
    systemctl(&["restart", TIMER])?;
    systemctl(&["is-active", "--quiet", TIMER])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_units_are_never_claimed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(TIMER);
        assert_eq!(inspect(&path)?, Unit::Missing);
        write(&path, b"[Unit]", 0o644)?;
        assert_eq!(inspect(&path)?, Unit::Foreign);
        let text = timer(&["OnCalendar=Tue *-*-* 04:00:00".into()]);
        write(&path, text.as_bytes(), 0o644)?;
        assert_eq!(inspect(&path)?, Unit::Managed);
        let link = dir.path().join(SERVICE);
        std::os::unix::fs::symlink(&path, &link)?;
        assert_eq!(inspect(&link)?, Unit::Foreign);
        assert!(text.contains("Persistent=false"));
        Ok(())
    }
}
