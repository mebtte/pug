use super::super::worker as supervisor;
use super::*;
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::path::{Path, PathBuf};

fn backup(directory: &Path) -> Definition {
    Definition {
        name: "备份 Pug".into(),
        action: Some(Action::Backup),
        directory: directory.display().to_string(),
        plans: example().plans,
        ..Definition::default()
    }
}

// Drive a standalone worker through its local history connection. Only the
// archive operation is replaced so the tests never touch a real installation.
async fn perform(
    file: &Path,
    id: i64,
    expected: &Definition,
    archive: impl AsyncFnOnce(&str, &str, &str) -> anyhow::Result<PathBuf>,
) -> anyhow::Result<()> {
    let options = SqliteConnectOptions::new().filename(file.with_extension("task-runs.db"));
    let mut db = SqliteConnection::connect_with(&options).await?;
    let (task_id, task_key, snapshot) = supervisor::take(&mut db, id).await?;
    assert_eq!(&snapshot, expected);
    assert!(supervisor::take(&mut db, id).await.is_err());
    let outcome = supervisor::execute(task_id, &task_key, &snapshot, archive).await?;
    supervisor::publish(&mut db, id, 123, &outcome).await?;
    db.close().await?;
    Ok(())
}

#[tokio::test]
async fn manual_backup_freezes_the_destination_and_deduplicates_retries() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let file = root.join("pug.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let mut tasks = Tasks::new(db.pool(), &config::Tasks::default());
    tasks.reboot = || panic!("backup attempted a reboot");
    let zone = system::local_timezone();
    let mut definition = backup(&root);
    definition.filename = "test.tar.gz".into();
    let saved = tasks.save(&token, None, definition, &zone, None).await?;
    let expected_key: String = sqlx::query_scalar("SELECT task_key FROM task WHERE id=?")
        .bind(saved.id)
        .fetch_one(db.pool())
        .await?;
    let key = "b".repeat(32);
    let (run, launch) = tasks
        .claim(
            saved.id,
            &saved.revision,
            Trigger::Manual(&token, Some(&key)),
        )
        .await?
        .unwrap();
    assert!(launch);
    assert_eq!(run.action, Some(Action::Backup));
    let retry = tasks
        .manual(
            token.clone(),
            saved.id,
            saved.revision.clone(),
            Manual::Worker(Some(key)),
        )
        .await?;
    assert_eq!(retry.id, run.id);

    // The scheduler sees a backup already in progress, so no systemd worker
    // will start on the development host.
    sqlx::query("UPDATE task SET saved_minute=0")
        .execute(db.pool())
        .await?;
    let now = system::unix_time() as i64;
    tasks.tick_at(now).await?;
    if system::unix_time() as i64 / 60 != now / 60 && tasks.history(None).await?.len() == 1 {
        tasks.tick().await?;
    }
    let history = tasks.history(None).await?;
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].status, "skipped");
    assert_eq!(history[0].action, Some(Action::Backup));
    let other = root.join("new");
    std::fs::create_dir(&other)?;
    let mut replacement = backup(&other);
    replacement.filename = "new.tar.gz".into();
    tasks
        .save(
            &token,
            Some((saved.id, &saved.revision)),
            replacement,
            &zone,
            None,
        )
        .await?;
    perform(
        &file,
        run.id,
        &saved.task,
        async |directory, task_key, filename| {
            assert_eq!(task_key, expected_key);
            assert_eq!(filename, "test.tar.gz");
            Ok(Path::new(directory).join(filename))
        },
    )
    .await?;
    let finished = tasks.run(run.id).await?;
    assert_eq!(finished.status, "success");
    assert!(
        finished
            .output
            .unwrap()
            .contains(root.join("test.tar.gz").to_str().unwrap())
    );
    let detail: String = sqlx::query_scalar(
        "SELECT detail FROM history.audit_log WHERE action='备份 Pug' AND result='success'",
    )
    .fetch_one(db.pool())
    .await?;
    assert!(detail.contains("手动运行"));
    assert!(!detail.contains("系统已受理") && !detail.contains("test.tar.gz"));
    let edit: String =
        sqlx::query_scalar("SELECT detail FROM history.audit_log WHERE action='修改任务'")
            .fetch_one(db.pool())
            .await?;
    assert!(edit.contains("文件名") && !edit.contains("new.tar.gz"));
    Ok(())
}

#[tokio::test]
async fn restore_backup_plans_survive_a_missing_destination() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().canonicalize()?;
    let mount = tempfile::tempdir_in(&root)?;
    let file = root.join("pug.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password.clone()).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let first = tasks.save(&token, None, backup(&root), &zone, None).await?;
    let original_key: String = sqlx::query_scalar("SELECT task_key FROM task WHERE id=?")
        .bind(first.id)
        .fetch_one(db.pool())
        .await?;
    let mut edited = backup(mount.path());
    edited.filename = "每晚备份.tar.gz".into();
    edited.plans.push(Plan {
        enabled: false,
        ..edited.plans[0].clone()
    });
    let saved = tasks
        .save(
            &token,
            Some((first.id, &first.revision)),
            edited,
            &zone,
            None,
        )
        .await?;
    // A manual backup with automatic naming keeps its task key across hosts.
    let mut automatic = backup(&root);
    automatic.plans.clear();
    let auto_saved = tasks.save(&token, None, automatic, &zone, None).await?;
    let auto_key: String = sqlx::query_scalar("SELECT task_key FROM task WHERE id=?")
        .bind(auto_saved.id)
        .fetch_one(db.pool())
        .await?;
    let deleted = tasks.save(&token, None, backup(&root), &zone, None).await?;
    tasks.delete(&token, deleted.id, &deleted.revision).await?;
    db.close().await;
    Accounts::prepare_backup(&file).await?;
    let dest = root.join("target.db");
    std::fs::copy(&file, &dest)?;
    mount.close()?;
    Accounts::restore(&dest).await?;
    let db = Accounts::open(&dest, true).await?;
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    assert!(matches!(tasks.get(deleted.id).await, Err(Error::Missing)));
    let restored = tasks.get(saved.id).await?;
    assert_eq!(restored.task, saved.task);
    assert!(restored.last.is_none());
    sqlx::query("UPDATE task SET saved_minute=0")
        .execute(db.pool())
        .await?;
    let (run, launch) = loop {
        let now = system::unix_time() as i64;
        let trigger = Trigger::Scheduled(now, Some(Action::Backup));
        if let Some(result) = tasks.claim(saved.id, &restored.revision, trigger).await? {
            break result;
        }
        assert_ne!(now / 60, system::unix_time() as i64 / 60);
    };
    assert!(launch);
    perform(
        &dest,
        run.id,
        &saved.task,
        async |directory, task_key, filename| {
            assert_eq!(task_key, original_key);
            assert_eq!(filename, "每晚备份.tar.gz");
            crate::backup::validate_directory(directory).map_err(anyhow::Error::msg)?;
            panic!("unexpected mount")
        },
    )
    .await?;
    let failed = tasks.run(run.id).await?;
    assert_eq!(failed.trigger, "scheduled");
    assert_eq!(failed.status, "failed");
    assert!(failed.output.unwrap().contains("备份失败"));
    let token = db.login(&name, password).await?.unwrap();
    let automatic = tasks.get(auto_saved.id).await?;
    assert_eq!(automatic.task, auto_saved.task);
    let (manual, launch) = tasks
        .claim(
            automatic.id,
            &automatic.revision,
            Trigger::Manual(&token, None),
        )
        .await?
        .unwrap();
    assert!(launch);
    perform(
        &dest,
        manual.id,
        &automatic.task,
        async |directory, task_key, filename| {
            assert_eq!(task_key, auto_key);
            assert!(filename.is_empty());
            Ok(Path::new(directory).join(format!("pug-task-{task_key}.tar.gz")))
        },
    )
    .await?;
    let mut disabled = restored.task;
    disabled.plans[0].enabled = false;
    let paused = tasks
        .save(
            &token,
            Some((saved.id, &restored.revision)),
            disabled,
            &zone,
            None,
        )
        .await?;
    assert!(paused.next.is_empty());
    let repaired = tasks
        .save(
            &token,
            Some((saved.id, &paused.revision)),
            backup(&root),
            &zone,
            None,
        )
        .await?;
    assert_eq!(repaired.task, backup(&root));
    Ok(())
}

#[tokio::test]
async fn backup_worker_rechecks_snapshot_and_distinguishes_busy() -> anyhow::Result<()> {
    let mut task = backup(Path::new("/srv"));
    let key = "a".repeat(32);
    let skipped = supervisor::execute(1, &key, &task, async |_, _, _| {
        Err(crate::cli::lock::Busy.into())
    })
    .await?;
    assert_eq!(skipped.status, "skipped");
    task.user = "root".into();
    let mut unsafe_name = backup(Path::new("/srv"));
    unsafe_name.filename = "../other.tar.gz".into();
    for invalid in [
        task,
        unsafe_name,
        Definition::reboot("重启".into(), vec![]),
        backup(Path::new("/opt/pug")),
    ] {
        assert!(
            supervisor::execute(1, &key, &invalid, async |_, _, _| panic!("invalid backup"))
                .await
                .is_err()
        );
    }
    Ok(())
}
