use super::super::{fresh, paths};
use crate::{
    auth::Accounts,
    config::Config,
    system,
    tasks::{Definition, Error, Tasks, schedule::Plan},
};
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::fs;

fn task(code: &str, enabled: bool) -> Definition {
    Definition {
        name: "backup".into(),
        action: None,
        directory: String::new(),
        filename: String::new(),
        code: code.into(),
        interpreter: "sh".into(),
        user: "pug-task".into(),
        timeout: 5,
        plans: vec![Plan {
            kind: "daily".into(),
            cron: "15 3 * * *".into(),
            enabled,
        }],
    }
}

// Audit the portable schema on both hosts, independently of attached databases.
async fn check_portable_tables(db: &Accounts) -> Result<()> {
    let tables: Vec<String> =
        sqlx::query_scalar("SELECT name FROM main.sqlite_schema WHERE type='table' ORDER BY name")
            .fetch_all(db.pool())
            .await?;
    assert_eq!(
        tables,
        [
            "_sqlx_migrations",
            "administrator",
            "sqlite_sequence",
            "task"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn restore_portable_data_after_account_and_task_changes() -> Result<()> {
    let source = tempfile::tempdir()?;
    let root = source.path();
    paths::private_dir(&root.join("data"))?;
    let config = root.join("config.toml");
    paths::create(
        &config,
        b"[http]\nport = 18500\nbase_path = \"/ops/\"\n[tasks]\nusers = [\"root\"]\n",
        0o600,
    )?;
    let local = root.join("local");
    paths::private_dir(&local)?;
    for name in ["bin", "backup", "cache"] {
        paths::private_dir(&root.join(name))?;
        fs::write(root.join(name).join("pug"), "host-only")?;
    }
    let db = Accounts::with_local(
        &root.join("data/pug.db"),
        &local.join("task-runs.db"),
        &local.join("sessions.db"),
    )
    .await?;
    let (_, password) = db.initialize().await?.unwrap();
    db.reset(Some("operator"), None).await?;
    let token = db.login("operator", password.clone()).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &Config::load(&config)?.tasks);
    let zone = system::local_timezone();
    let reboot = Definition::reboot(
        "重启主机".into(),
        vec![
            Plan {
                kind: "week".into(),
                cron: "30 4 * * 0".into(),
                enabled: true,
            },
            Plan {
                kind: "daily".into(),
                cron: "15 3 * * *".into(),
                enabled: false,
            },
        ],
    );
    let preset = tasks.save(&token, None, reboot, &zone, None).await?;
    let first = tasks
        .save(&token, None, task("echo before", false), &zone, None)
        .await?;
    let edit = Some((first.id, first.revision.as_str()));
    let mut updated = task("echo after", true);
    updated.user = "root".into();
    let saved = tasks.save(&token, edit, updated, &zone, None).await?;
    let disabled = tasks
        .save(&token, None, task("echo paused", false), &zone, None)
        .await?;
    let removed = tasks
        .save(&token, None, task("echo obsolete", false), &zone, None)
        .await?;
    tasks.delete(&token, removed.id, &removed.revision).await?;

    sqlx::query(
        "INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status,output)
         SELECT id,task_key,'backup','root',?,'manual',unixepoch(),'success','source-only output'
         FROM main.task WHERE id=?",
    )
    .bind(&saved.revision)
    .bind(saved.id)
    .execute(db.pool())
    .await?;
    assert_eq!(tasks.history(None).await?.len(), 1);
    check_portable_tables(&db).await?;
    db.close().await;
    Accounts::prepare_backup(&root.join("data/pug.db")).await?;
    // Inspect an actual stopped backup, including all hidden entries.
    let target = tempfile::tempdir()?;
    let dest = target.path().join("pug");
    assert!(fresh(&dest)?);
    let output = tempfile::tempdir()?;
    let archive = crate::backup::backup_for_restore(root, &output.path().canonicalize()?).await?;
    let extracted = std::process::Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(target.path())
        .status()?;
    assert!(extracted.success());
    source.close()?;
    let files = |path: &std::path::Path| -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(path)? {
            names.push(entry?.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        Ok(names)
    };
    assert_eq!(files(&dest)?, ["config.toml", "data"]);
    assert_eq!(files(&dest.join("data"))?, ["pug.db"]);
    let digest = Sha256::digest(token.as_bytes());
    let bytes = fs::read(dest.join("data/pug.db"))?;
    for secret in [&digest[..], b"source-only output"] {
        assert!(!bytes.windows(secret.len()).any(|b| b == secret));
    }
    assert!(!fresh(&dest)?);
    let config = Config::load(&dest.join("config.toml"))?;
    assert_eq!(config.http.port, 18500);
    assert_eq!(config.http.base_path.as_str(), "/ops/");
    assert_eq!(config.tasks.users, ["root"]);
    let file = dest.join("data/pug.db");
    Accounts::restore(&file).await?;
    let other_host = dest.join("local");
    paths::private_dir(&other_host)?;
    let restored = Accounts::with_local(
        &file,
        &other_host.join("task-runs.db"),
        &other_host.join("sessions.db"),
    )
    .await?;
    check_portable_tables(&restored).await?;
    assert_eq!(restored.session(&token).await?, None);
    assert_eq!(restored.username().await?, "operator");
    assert!(restored.login("operator", password).await?.is_some());
    let tasks = Tasks::new(restored.pool(), &config.tasks);
    assert_eq!(tasks.users(), ["root", "pug-task"]);
    let reboot = tasks.get(preset.id).await?;
    assert_eq!(reboot.task, preset.task);
    assert_eq!(reboot.revision, preset.revision);
    assert_eq!(reboot.next.len(), 3);
    let current = tasks.get(first.id).await?;
    let mut expected = task("echo after", true);
    expected.user = "root".into();
    assert_eq!(current.task, expected);
    assert_eq!(current.revision, saved.revision);
    assert!(!current.next.is_empty());
    assert_eq!(
        tasks.get(disabled.id).await?.task,
        task("echo paused", false)
    );
    assert!(tasks.history(None).await?.is_empty());
    assert!(matches!(tasks.get(removed.id).await, Err(Error::Missing)));
    restored.close().await;
    Ok(())
}
