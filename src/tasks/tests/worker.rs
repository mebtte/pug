use super::super::{runner::Outcome, units::ActiveUnits, worker as local_worker};
use super::*;
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};
use std::path::Path;

async fn admit(path: &Path) -> anyhow::Result<(Tasks, String, Task, Run)> {
    let db = Accounts::open(path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let task = tasks
        .save(&token, None, example(), &system::local_timezone(), None)
        .await?;
    let (run, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    Ok((tasks, token, task, run))
}

fn launch_failure() -> Outcome {
    Outcome {
        status: "failed".into(),
        exit_code: None,
        output: "launch failed".into(),
    }
}

async fn results(tasks: &Tasks) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT result,detail FROM history.audit_log
         WHERE category='tasks' AND actor='系统' AND action='执行脚本' ORDER BY id",
    )
    .fetch_all(&tasks.db)
    .await?)
}

#[tokio::test]
async fn restore_pending_deletion_preserves_a_live_worker_until_reconciled() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let (tasks, _, task, run) = admit(&path).await?;
    // A portable deletion marker may be restored onto a host still running
    // the same task. Its pending worker must be allowed to finish.
    sqlx::query("UPDATE main.task SET definition=NULL WHERE id=?")
        .bind(task.id)
        .execute(&tasks.db)
        .await?;
    tasks.db.close().await;

    let db = Accounts::open(&path, true).await?;
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let counts = || {
        sqlx::query_as::<_, (i64, i64, i64)>(
            "SELECT (SELECT COUNT(*) FROM main.task),
                (SELECT COUNT(*) FROM history.task_run),
                (SELECT COUNT(*) FROM history.task_worker)",
        )
    };
    assert_eq!(counts().fetch_one(&tasks.db).await?, (1, 1, 1));
    assert!(matches!(tasks.run(run.id).await, Err(Error::Missing)));
    tasks
        .reconcile(|| async {
            ActiveUnits::parse(&format!(
                "pug-worker-{}.service loaded active running",
                run.id
            ))
        })
        .await?;
    super::super::deletion::resume(&tasks.db).await?;
    assert_eq!(counts().fetch_one(&tasks.db).await?, (1, 1, 1));
    tasks.recover().await?;
    super::super::deletion::resume(&tasks.db).await?;
    assert_eq!(counts().fetch_one(&tasks.db).await?, (0, 0, 0));
    // An interrupted worker's audit survives deletion of the script and output.
    let audit = results(&tasks).await?;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0, "failure");
    assert!(audit[0].1.contains("运行中断"));
    Ok(())
}

#[tokio::test]
async fn restored_root_task_requires_a_current_grant_at_dispatch() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let granted = Tasks::new(
        db.pool(),
        &config::Tasks {
            users: vec!["root".into()],
        },
    );
    let mut definition = example();
    definition.user = "root".into();
    let zone = system::local_timezone();
    let task = granted.save(&token, None, definition, &zone, None).await?;

    // The portable definition survives removal of root from the host config.
    let revoked = Tasks::new(db.pool(), &config::Tasks::default());
    let manual = Trigger::Manual(&token, None);
    assert!(matches!(
        revoked.claim(task.id, &task.revision, manual).await,
        Err(Error::Invalid(_))
    ));
    sqlx::query("UPDATE task SET saved_minute=0")
        .execute(db.pool())
        .await?;
    let (run, launch) = loop {
        let now = system::unix_time() as i64;
        if let Some(claim) = revoked
            .claim(task.id, &task.revision, Trigger::Scheduled(now, None))
            .await?
        {
            break claim;
        }
        assert_ne!(now / 60, system::unix_time() as i64 / 60);
    };
    assert!(!launch);
    assert_eq!(run.status, "skipped");
    assert_eq!(revoked.get(task.id).await?.task, task.task);
    let skips: Vec<String> = sqlx::query_scalar(
        "SELECT detail FROM history.audit_log WHERE category='tasks'
         AND actor='调度器' AND action='跳过计划任务' AND result='failure'",
    )
    .fetch_all(db.pool())
    .await?;
    assert_eq!(skips.len(), 1);
    assert!(skips[0].contains("执行用户已不可用"));
    let pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM history.task_worker")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(pending, 0);
    Ok(())
}

#[tokio::test]
async fn one_worker_takes_the_snapshot_and_publishes_during_recovery() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let (tasks, token, task, run) = admit(&path).await?;
    let mut edited = example();
    edited.code = "echo changed".into();
    tasks
        .save(
            &token,
            Some((task.id, &task.revision)),
            edited,
            &task.timezone,
            None,
        )
        .await?;

    // Workers open only the host history file, even after a panel edit.
    let options = SqliteConnectOptions::new().filename(path.with_extension("task-runs.db"));
    let mut first = SqliteConnection::connect_with(&options).await?;
    let mut second = SqliteConnection::connect_with(&options).await?;
    let claims = tokio::join!(
        local_worker::take(&mut first, run.id),
        local_worker::take(&mut second, run.id),
    );
    let (mut worker, job) = match claims {
        (Ok(job), Err(_)) => (first, job),
        (Err(_), Ok(job)) => (second, job),
        _ => panic!("expected a single worker to take the snapshot"),
    };
    let (task_id, _, definition) = job;
    assert_eq!((task_id, definition), (task.id, example()));
    assert!(local_worker::take(&mut worker, run.id).await.is_err());
    tasks.finish(run.id, 0, &launch_failure()).await?;
    assert_eq!(tasks.run(run.id).await?.status, "running");

    // The worker finishes after recovery selects candidates but before systemd replies.
    let outcome = Outcome {
        status: "success".into(),
        output: "example\n".into(),
        exit_code: Some(0),
    };
    tasks
        .reconcile(|| async {
            local_worker::publish(&mut worker, run.id, 123, &outcome).await?;
            Ok(ActiveUnits::default())
        })
        .await?;
    let saved = tasks.run(run.id).await?;
    assert_eq!(saved.status, "success");
    assert_eq!(saved.output, Some(outcome.output));
    assert_eq!((saved.exit_code, saved.duration_ms), (Some(0), Some(123)));
    let audit = results(&tasks).await?;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0, "success");
    assert!(audit[0].1.contains("退出码 0"));
    assert!(!audit[0].1.contains("example"));
    Ok(())
}

#[tokio::test]
async fn restore_records_worker_timeout_once_while_panel_is_stopped() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let (tasks, _, task, run) = admit(&path).await?;
    tasks.db.close().await;

    let options = SqliteConnectOptions::new().filename(path.with_extension("task-runs.db"));
    let mut worker = SqliteConnection::connect_with(&options).await?;
    local_worker::take(&mut worker, run.id).await?;
    let outcome = Outcome {
        status: "timeout".into(),
        output: "private transcript".into(),
        exit_code: None,
    };
    for _ in 0..2 {
        local_worker::publish(&mut worker, run.id, 120000, &outcome).await?;
    }
    worker.close().await?;

    let db = Accounts::open(&path, true).await?;
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    tasks.recover().await?;
    let audit = results(&tasks).await?;
    assert_eq!(audit.len(), 1);
    assert_eq!(audit[0].0, "failure");
    let detail = &audit[0].1;
    assert!(detail.contains(&format!("任务 #{} 示例任务, 手动运行 #{}", task.id, run.id)));
    assert!(detail.contains("执行用户 pug-task"));
    assert!(detail.contains("运行超时"));
    assert!(!detail.contains("private transcript"));
    Ok(())
}

#[tokio::test]
async fn recovery_discards_the_script_only_after_both_units_disappear() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (tasks, token, task, first) = admit(&dir.path().join("pug.db")).await?;
    let pending = || sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM history.task_worker");
    tasks.finish(first.id, 0, &launch_failure()).await?;
    assert_eq!(tasks.run(first.id).await?.status, "failed");
    assert_eq!(pending().fetch_one(&tasks.db).await?, 0);
    let (run, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    for unit in [
        format!("pug-worker-{}", run.id),
        format!("pug-task-{}", task.id),
    ] {
        tasks
            .reconcile(|| async {
                ActiveUnits::parse(&format!("{unit}.service loaded active running"))
            })
            .await?;
        assert_eq!(tasks.run(run.id).await?.status, "running");
    }
    let result = tasks
        .reconcile(|| async { anyhow::bail!("probe failed") })
        .await;
    assert!(result.is_err());
    assert_eq!(tasks.run(run.id).await?.status, "running");
    assert_eq!(pending().fetch_one(&tasks.db).await?, 1);
    tasks
        .reconcile(|| async { Ok(ActiveUnits::default()) })
        .await?;
    assert_eq!(tasks.run(run.id).await?.status, "interrupted");
    assert_eq!(pending().fetch_one(&tasks.db).await?, 0);
    Ok(())
}
