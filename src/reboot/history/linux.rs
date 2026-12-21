use std::{path::Path, process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

use super::{Record, events};

async fn query(program: &str, args: &[&str]) -> Option<String> {
    const MAX_BYTES: u64 = 128 * 1024;
    let mut child = Command::new(program)
        .args(args)
        .env_clear()
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()?;

    // Bound both the subprocess lifetime and memory even on damaged or huge logs.
    timeout(Duration::from_secs(3), async {
        let mut output = String::new();
        let count = child
            .stdout
            .take()?
            .take(MAX_BYTES + 1)
            .read_to_string(&mut output)
            .await
            .ok()?;
        if count as u64 > MAX_BYTES || !child.wait().await.ok()?.success() {
            return None;
        }
        Some(output)
    })
    .await
    .ok()?
}

async fn last(program: &str, flags: &[&str]) -> Vec<Record> {
    let mut args = flags.to_vec();
    args.extend([
        "-x",
        "-R",
        "--time-format",
        "iso",
        "-n",
        "30",
        "reboot",
        "shutdown",
    ]);
    events::last(&query(program, &args).await.unwrap_or_default())
}

pub(super) async fn read() -> Vec<Record> {
    let mut records = last("/usr/bin/last", &[]).await;
    if records.is_empty() && Path::new("/usr/bin/wtmpdb").is_file() {
        records = last("/usr/bin/wtmpdb", &["last"]).await;
    }
    if records.len() < events::LIMIT && Path::new("/var/log/wtmp.1").is_file() {
        records.extend(last("/usr/bin/last", &["-f", "/var/log/wtmp.1"]).await);
    }
    // Prefer one accounting source per timeline. Journal and wtmp timestamps for
    // the same event can differ. A journal ending alone is not a clean shutdown.
    if records.is_empty() {
        let args = [
            "--quiet",
            "--no-pager",
            "--system",
            "-n",
            "60",
            "--output=json",
            "--output-fields=MESSAGE_ID,UNIT",
            "_PID=1",
            &format!("MESSAGE_ID={}", events::STARTUP),
            "+",
            "_PID=1",
            "UNIT=shutdown.target",
            &format!("MESSAGE_ID={}", events::UNIT_STARTED),
        ];
        if let Some(output) = query("/usr/bin/journalctl", &args).await {
            records = events::journal(&output);
        }
    }
    events::latest(records)
}
