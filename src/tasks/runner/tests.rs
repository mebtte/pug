use super::*;

const PASSWD: &str = "\
root:x:0:0:root:/root:/bin/bash
alias:x:0:1:alias:/root:/bin/bash
admin:x:0:0:admin:/root:/bin/bash
shared:x:101:0:test:/srv:/usr/sbin/nologin
deploy:x:1234:2345:test:/home/deploy:/bin/bash
123:x:123:123:numeric:/srv:/bin/bash";

#[test]
fn only_valid_local_accounts_or_the_reserved_dynamic_name() -> Result<()> {
    for name in ["alias", "admin", "shared", "missing", "123", "--uid=0", ""] {
        assert!(Identity::resolve(name, PASSWD).is_err(), "{name}");
    }
    assert_eq!(
        Identity::resolve("deploy", PASSWD)?,
        Identity::Local {
            uid: 1234,
            gid: 2345
        }
    );
    assert_eq!(Identity::resolve("pug-task", PASSWD)?, Identity::Dynamic);
    let collision = "pug-task:x:0:0::/root:/bin/bash";
    assert!(Identity::resolve("pug-task", collision).is_err());
    assert!(identity::allowed(&[], collision).is_empty());
    assert_eq!(
        identity::allowed(&["pug-task".into()], PASSWD),
        ["pug-task"]
    );
    Ok(())
}

#[test]
fn root_requires_explicit_permission_and_matching_local_ids() -> Result<()> {
    let configured = [
        "missing", "root", "deploy", "admin", "alias", "shared", "0", "root",
    ]
    .map(String::from);
    assert_eq!(identity::allowed(&[], PASSWD), ["pug-task"]);
    assert_eq!(
        identity::allowed(&configured, PASSWD),
        ["root", "deploy", "pug-task"]
    );
    assert_eq!(
        identity::allowed(&["deploy".into(), "root".into()], PASSWD),
        ["deploy", "root", "pug-task"]
    );
    for passwd in ["", "root:x:0:1::/:", "root:x:1:0::/:", "root:x:1:1::/:"] {
        assert!(Identity::resolve("root", passwd).is_err());
        assert_eq!(identity::allowed(&configured, passwd), ["pug-task"]);
    }
    let root = Identity::resolve("root", PASSWD)?;
    let cmd = service(1, "sh", root, Duration::from_secs(60))?;
    let args = cmd.as_std().get_args().collect::<Vec<_>>();
    for required in [
        "--uid=0",
        "--gid=0",
        "--property=WorkingDirectory=~",
        "--property=NoNewPrivileges=yes",
    ] {
        assert!(args.iter().any(|s| *s == required), "{required}");
    }
    Ok(())
}

#[test]
fn unit_uses_fixed_commands_and_revalidated_ids() -> Result<()> {
    let duration = Duration::from_secs(120);
    assert!(service(4, "bash -c", Identity::Dynamic, duration).is_err());
    assert!(service(0, "sh", Identity::Dynamic, duration).is_err());
    let cmd = service(4, "python3", Identity::resolve("deploy", PASSWD)?, duration)?;
    let args = cmd
        .as_std()
        .get_args()
        .map(|a| a.to_str().unwrap())
        .collect::<Vec<_>>();
    for required in [
        "--uid=1234",
        "--gid=2345",
        "--unit=pug-task-4.service",
        "--property=RuntimeMaxSec=120s",
        "--property=KillMode=control-group",
        "--property=NoNewPrivileges=yes",
        "--property=WorkingDirectory=~",
    ] {
        assert!(args.contains(&required));
    }
    assert!(args.ends_with(&["--", "/bin/sh", "-c", launcher("python3")?]));
    assert!(!args.contains(&"--property=DynamicUser=yes"));
    assert!(!args.iter().any(|s| s.contains("/opt/pug")));
    Ok(())
}

#[test]
fn restore_uses_host_local_task_directory() -> Result<()> {
    let cmd = service(1, "sh", Identity::Dynamic, Duration::from_secs(60))?;
    let args = cmd.as_std().get_args().collect::<Vec<_>>();
    for required in [
        "--property=DynamicUser=yes",
        "--property=StateDirectory=pug-task",
        "--working-directory=/var/lib/pug-task",
        "--setenv=HOME=/var/lib/pug-task",
    ] {
        assert!(args.iter().any(|s| *s == required), "{required}");
    }
    assert!(
        !args
            .iter()
            .any(|s| s.to_string_lossy().contains("/opt/pug"))
    );
    Ok(())
}

#[tokio::test]
async fn output_is_drained_and_bounded_at_utf8_boundaries() -> Result<()> {
    const LIMIT: usize = 32 * 1024;
    for data in [
        vec![b'a'; LIMIT],
        vec![0xff; LIMIT],
        "文字".repeat(LIMIT).into_bytes(),
    ] {
        let mut reader = &data[..];
        let mut kept = Vec::new();
        output::drain(&mut reader, &mut kept).await?;
        assert!(reader.is_empty() && kept.len() <= LIMIT + 1);
        let text = output::text(kept);
        assert!(text.len() <= LIMIT);
        assert_eq!(text.ends_with("[输出已截断]"), data[0] != b'a');
    }
    Ok(())
}

#[tokio::test]
async fn script_stdin_merged_output_and_exit_code() -> Result<()> {
    for shell in ["sh", "bash"] {
        let input = script_input("cat\r\necho done\r\necho err >&2\r\nexit 7")?;
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", launcher(shell)?]);
        let result = capture(cmd, input, Duration::from_secs(5)).await?;
        assert_eq!(result.status, "failed");
        assert_eq!(result.exit_code, Some(7), "{}", result.output);
        assert_eq!(result.output, "done\nerr\n");
    }
    Ok(())
}

#[tokio::test]
async fn large_output_does_not_block_the_child() -> Result<()> {
    let input = script_input("printf '%262144s' 'x' >&2\nexit 0")?;
    let limit = Duration::from_secs(5);
    let result = timeout(limit, capture(Command::new("/bin/sh"), input, limit)).await??;
    assert_eq!(result.status, "success");
    assert_eq!(result.exit_code, Some(0));
    assert!(result.output.ends_with("[输出已截断]"));
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "requires root and systemd in a disposable development VM"]
async fn systemd_runner_smoke() -> Result<()> {
    let id = 10_000_000_000 + i64::from(std::process::id());
    let mut task = Definition {
        action: None,
        directory: String::new(),
        filename: String::new(),
        name: "runner smoke test".into(),
        code: r#"set -eu
test "$(id -u)" != 0
test "$HOME" = /var/lib/pug-task
test . -ef "$HOME"
test ! -r /opt/pug/config.toml
test ! -r /opt/pug/data/pug.db
echo ready > .runner-smoke
cat .runner-smoke
cat
echo done >&2"#
            .into(),
        user: "pug-task".into(),
        timeout: 1,
        interpreter: "bash".into(),
        plans: vec![],
    };
    let result = execute(id, &task).await?;
    assert_eq!(result.status, "success", "{}", result.output);
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.output.trim(), "ready\ndone");

    task.interpreter = "sh".into();
    task.code = "set -e\ntest \"$(cat .runner-smoke)\" = ready\ncat\necho done\nexit 7".into();
    let result = execute(id + 2, &task).await?;
    assert_eq!(result.status, "failed", "{}", result.output);
    assert_eq!(result.exit_code, Some(7), "{}", result.output);
    assert_eq!(result.output.trim(), "done");

    task.interpreter = "python3".into();
    task.code = "import sys\nassert sys.stdin.read() == ''\nprint('python ready')".into();
    let result = execute(id + 3, &task).await?;
    assert_eq!(result.status, "success", "{}", result.output);
    assert_eq!(result.exit_code, Some(0));
    assert_eq!(result.output.trim(), "python ready");

    let limit = Duration::from_secs(1);
    let cmd = service(id + 1, "sh", Identity::Dynamic, limit)?;
    let result = capture(cmd, script_input("echo started\nsleep 60 & wait")?, limit).await?;
    assert_eq!(result.status, "timeout", "{}", result.output);
    assert_eq!(result.exit_code, None);
    assert!(result.output.contains("started"));
    Ok(())
}
