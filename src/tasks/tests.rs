mod backup;
mod deletion;
mod history;
mod reboot;
mod worker;

use super::{claim::Trigger, *};
use crate::{auth::Accounts, config, system};

impl Tasks {
    // Simulate a cold host with neither live supervisors nor script units.
    async fn recover(&self) -> Result<()> {
        self.reconcile(|| async { Ok(units::ActiveUnits::default()) })
            .await
    }
}

fn example() -> Definition {
    Definition {
        action: None,
        directory: String::new(),
        filename: String::new(),
        name: "示例任务".into(),
        code: "echo example".into(),
        interpreter: "sh".into(),
        timeout: 2,
        user: "pug-task".into(),
        plans: vec![Plan {
            kind: "cron".into(),
            enabled: true,
            cron: "* * * * *".into(),
        }],
    }
}

#[tokio::test]
async fn admission_is_exclusive_and_uses_the_saved_revision() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let claim = || tasks.claim(task.id, &task.revision, Trigger::Manual(&token, None));
    let (a, b) = tokio::join!(claim(), claim());
    let run = match (a, b) {
        (Ok(Some((run, true))), Err(Error::Busy)) | (Err(Error::Busy), Ok(Some((run, true)))) => {
            let snapshot: sqlx::types::Json<Definition> =
                sqlx::query_scalar("SELECT definition FROM history.task_worker WHERE run_id=?")
                    .bind(run.id)
                    .fetch_one(db.pool())
                    .await?;
            assert_eq!(snapshot.0, example());
            run
        }
        _ => panic!("expected exactly one worker"),
    };
    assert!(matches!(
        tasks.delete(&token, task.id, &task.revision).await,
        Err(Error::Busy)
    ));
    // Simulate a tick for a revision that was saved before this minute.
    sqlx::query("UPDATE task SET saved_minute=0")
        .execute(db.pool())
        .await?;
    tasks.tick().await?;
    let history = tasks.history(Some(task.id)).await?;
    assert_eq!(history[0].status, "skipped");
    assert_eq!(tasks.get(task.id).await?.last.unwrap().id, run.id);
    assert_eq!(
        tasks.list(&zone, system::unix_time() as i64).await?[0]
            .last
            .as_ref()
            .unwrap()
            .id,
        run.id
    );
    tasks.recover().await?;
    assert_eq!(tasks.run(run.id).await?.status, "interrupted");
    let mut edits = example();
    edits.code = "echo changed".into();
    let updated = tasks
        .save(&token, Some((task.id, &task.revision)), edits, &zone, None)
        .await?;
    assert_ne!(task.revision, updated.revision);
    assert!(matches!(claim().await, Err(Error::Conflict)));
    disarm(db.pool()).await?;
    let after = tasks.get(task.id).await?;
    assert!(after.next.is_empty());
    assert!(!after.task.plans[0].enabled);
    assert_eq!(after.task.code, updated.task.code);
    assert_ne!(updated.revision, after.revision);
    db.logout(&token).await?;
    assert!(matches!(
        tasks.delete(&token, after.id, &after.revision).await,
        Err(Error::Expired)
    ));
    Ok(())
}

#[tokio::test]
async fn cli_reset_revokes_in_flight_task_writes_and_manual_runs() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;

    // The HTTP layer accepted the token before the CLI changed the account.
    let cli = Accounts::open(&path, false).await?;
    cli.reset(Some("next-admin"), None).await?;
    assert!(matches!(
        tasks
            .claim(task.id, &task.revision, Trigger::Manual(&token, None))
            .await,
        Err(Error::Expired)
    ));
    assert!(matches!(
        tasks.delete(&token, task.id, &task.revision).await,
        Err(Error::Expired)
    ));
    assert!(tasks.get(task.id).await?.last.is_none());
    Ok(())
}

#[tokio::test]
async fn manual_retries_and_scheduled_overlaps_return_one_worker() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let key = "00112233445566778899aabbccddeeff";
    let saved: i64 = sqlx::query_scalar("SELECT saved_minute FROM task")
        .fetch_one(db.pool())
        .await?;
    assert!(
        tasks
            .claim(
                task.id,
                &task.revision,
                Trigger::Scheduled(saved * 60, None)
            )
            .await?
            .is_none()
    );
    sqlx::query("UPDATE task SET saved_minute=0")
        .execute(db.pool())
        .await?;
    let manual = || tasks.claim(task.id, &task.revision, Trigger::Manual(&token, Some(key)));
    let (run, worker) = manual().await?.unwrap();
    assert!(worker);
    let outcome = runner::Outcome {
        status: "success".into(),
        output: "example".into(),
        exit_code: Some(0),
    };
    tasks.finish(run.id, 250, &outcome).await?;
    let (same, retry) = manual().await?.unwrap();
    assert!(!retry);
    assert!(same.output.is_none());
    assert_eq!(
        (same.id, same.exit_code, same.duration_ms),
        (run.id, Some(0), Some(250))
    );
    assert_eq!(tasks.run(run.id).await?.output.as_deref(), Some("example"));
    assert!(tasks.history(None).await?[0].output.is_none());
    let now = system::unix_time() as i64;
    let scheduled = |time| tasks.claim(task.id, &task.revision, Trigger::Scheduled(time, None));
    assert!(scheduled(now - 60).await?.is_none());
    let (run, worker) = scheduled(now).await?.unwrap();
    assert!(worker);
    tasks.finish(run.id, 250, &outcome).await?;
    assert!(scheduled(now).await?.is_none());
    assert_eq!(tasks.history(None).await?.len(), 2);
    let changed = tasks
        .save(
            &token,
            Some((task.id, &task.revision)),
            example(),
            &zone,
            None,
        )
        .await?;
    let edited: i64 = sqlx::query_scalar("SELECT saved_minute FROM task")
        .fetch_one(db.pool())
        .await?;
    assert!(edited >= saved && saved > 0);
    assert!(matches!(
        tasks
            .manual(
                token.clone(),
                task.id,
                changed.revision.clone(),
                Manual::Worker(Some(key.into()))
            )
            .await,
        Err(Error::Conflict)
    ));
    tasks.delete(&token, task.id, &changed.revision).await?;
    assert!(matches!(tasks.get(task.id).await, Err(Error::Missing)));
    assert!(tasks.history(Some(task.id)).await?.is_empty());
    assert!(matches!(tasks.run(same.id).await, Err(Error::Missing)));
    assert!(matches!(tasks.run(run.id).await, Err(Error::Missing)));
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "requires root and systemd in a disposable development VM"]
async fn scheduled_script_publishes_a_single_result() -> anyhow::Result<()> {
    check_scheduled_script("pug-task", "echo example", "example\n").await?;
    check_scheduled_script("root", "id -u; id -g", "0\n0\n").await
}

#[cfg(target_os = "linux")]
async fn check_scheduled_script(user: &str, code: &str, expected: &str) -> anyhow::Result<()> {
    use std::time::Duration;
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let config = config::Tasks {
        users: vec!["root".into()],
    };
    let tasks = Tasks::new(db.pool(), &config);
    let mut task = example();
    task.user = user.into();
    task.code = code.into();
    task.plans.push(task.plans[0].clone());
    let zone = system::local_timezone();
    let now = system::unix_time() as i64;
    assert!(schedule::due(&task.plans, &zone, now)?);
    assert_eq!(preview(&task.plans, &zone, now)?.len(), 3);
    let id = 20_000_000_000_i64 + i64::from(std::process::id());
    sqlx::query("INSERT INTO task(id,definition,saved_minute) VALUES (?,?,0)")
        .bind(id)
        .bind(sqlx::types::Json(task))
        .execute(db.pool())
        .await?;
    // This binary is the Rust test harness. Use the real worker against the
    // fixture history, keeping the installed CLI and production DB isolated.
    let base = tasks.get(id).await?.revision;
    let (claimed, _) = tasks
        .claim(id, &base, Trigger::Scheduled(now, None))
        .await?
        .unwrap();
    tokio::time::timeout(
        Duration::from_secs(25),
        super::worker::run(&dir.path().join("test.task-runs.db"), claimed.id),
    )
    .await??;
    let history = tasks.history(Some(id)).await?;
    assert_eq!(history.len(), 1);
    let run = tasks.run(history[0].id).await?;
    assert_eq!(run.trigger, "scheduled");
    assert_eq!(run.user, user);
    assert_eq!(run.status, "success", "{:?}", run.output);
    assert_eq!(run.exit_code, Some(0));
    assert_eq!(run.output.as_deref(), Some(expected));
    Ok(())
}
