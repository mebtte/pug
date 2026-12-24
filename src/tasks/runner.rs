mod identity;
mod output;

use std::{
    fs::File,
    io::{Seek, Write},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use tokio::{net::unix::pipe, process::Command, time::timeout};

use super::Definition;
use identity::Identity;
pub(crate) use identity::users;

pub(crate) struct Outcome {
    pub status: String,
    pub exit_code: Option<i32>,
    pub output: String,
}

fn launcher(interpreter: &str) -> Result<&'static str> {
    // systemd-run transports the anonymous script on stdin. Move it to fd 3
    // before exec so that a command reading stdin cannot consume script lines.
    // Only these fixed launchers enter the unit's command line.
    match interpreter {
        "bash" => Ok("exec /bin/bash --noprofile --norc /dev/fd/3 3<&0 </dev/null"),
        "sh" => Ok("exec /bin/sh /dev/fd/3 3<&0 </dev/null"),
        "python3" => Ok("exec /usr/bin/python3 /dev/fd/3 3<&0 </dev/null"),
        _ => bail!("请选择有效的脚本解释器"),
    }
}

fn service(id: i64, interpreter: &str, identity: Identity, limit: Duration) -> Result<Command> {
    ensure!(id > 0, "任务编号无效");
    let mut cmd = Command::new("/usr/bin/systemd-run");
    // Use the same unit for scheduled and manual runs. systemd also enforces
    // exclusivity if an earlier run outlives a restart of the panel.
    cmd.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .arg(format!("--unit=pug-task-{id}.service"))
        .arg(format!("--property=RuntimeMaxSec={}s", limit.as_secs()))
        .args([
            "--pipe",
            "--wait",
            "--quiet",
            "--collect",
            "--no-ask-password",
            "--service-type=exec",
            "--property=TimeoutStartSec=15s",
            "--property=TimeoutStopSec=5s",
            "--property=KillMode=control-group",
            "--property=NoNewPrivileges=yes",
            "--property=PrivateTmp=yes",
            "--property=UMask=0077",
            "--setenv=LANG=C.UTF-8",
        ]);
    let launch = launcher(interpreter)?;
    let command = match identity {
        Identity::Dynamic => format!("{}{launch}", identity::CHECK_DYNAMIC),
        Identity::Local { .. } => launch.to_owned(),
    };
    identity.apply(&mut cmd);
    cmd.args(["--", "/bin/sh", "-c", &command]);
    Ok(cmd)
}

fn script_input(code: &str) -> Result<File> {
    // Pass the complete script on an anonymous descriptor. Script text stays
    // out of arguments, unit metadata and systemd's variable expansion.
    let mut input = tempfile::tempfile()?;
    input.write_all(code.replace("\r\n", "\n").as_bytes())?;
    input.rewind()?;
    #[cfg(target_os = "linux")]
    let input = {
        use std::os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, PermissionsExt},
        };
        // Linux checks permissions again when the interpreter opens /dev/fd/3.
        // Require an unlinked inode before granting read access, then pass the
        // service only a read-only descriptor and drop our original writer.
        ensure!(input.metadata()?.nlink() == 0, "脚本文件仍有目录链接");
        input.set_permissions(std::fs::Permissions::from_mode(0o444))?;
        File::open(format!("/proc/self/fd/{}", input.as_raw_fd()))?
    };
    Ok(input)
}

async fn capture(mut command: Command, input: File, limit: Duration) -> Result<Outcome> {
    let (sender, mut receiver) = pipe::pipe()?;
    let writer = sender.into_blocking_fd()?;
    let start = Instant::now();
    let mut child = command
        .kill_on_drop(true)
        .stdin(input)
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()
        .context("启动任务执行器失败")?;
    // Close the parent's copies of both write ends so the reader observes EOF.
    drop(command);
    let mut bytes = Vec::new();
    let wait = async {
        let (status, ()) =
            tokio::try_join!(child.wait(), output::drain(&mut receiver, &mut bytes))?;
        Ok::<_, std::io::Error>(status)
    };
    // systemd stops the entire cgroup at RuntimeMaxSec. Bound the extra wait for
    // startup, graceful shutdown, and any leaked descriptors independently.
    let result = timeout(limit + Duration::from_secs(30), wait).await;
    let (status, exit_code) = match result {
        Ok(Err(error)) => return Err(error.into()),
        Ok(Ok(status)) if status.success() => ("success", Some(0)),
        // RuntimeMaxSec maps to systemd-run's generic failure, while specific
        // script exit codes remain useful even near the timeout boundary.
        Ok(Ok(status)) if status.code() != Some(1) || start.elapsed() < limit => {
            ("failed", status.code())
        }
        _ => ("timeout", None),
    };
    Ok(Outcome {
        status: status.into(),
        exit_code,
        output: output::text(bytes),
    })
}

pub(crate) async fn execute(task_id: i64, task: &Definition) -> Result<Outcome> {
    ensure!(task.action.is_none(), "脚本执行器仅接受自定义脚本");
    ensure!(
        (1..=1440).contains(&task.timeout),
        "超时时间应为 1 到 1440 分钟"
    );
    let limit = Duration::from_secs(task.timeout as u64 * 60);
    let user = task.user.clone();
    let code = task.code.clone();
    let (identity, input) = tokio::task::spawn_blocking(move || {
        let passwd = std::fs::read_to_string("/etc/passwd").context("读取执行用户失败")?;
        let identity = Identity::resolve(&user, &passwd)?;
        Ok::<_, anyhow::Error>((identity, script_input(&code).context("准备脚本失败")?))
    })
    .await??;
    capture(
        service(task_id, &task.interpreter, identity, limit)?,
        input,
        limit,
    )
    .await
}

#[cfg(test)]
mod tests;
