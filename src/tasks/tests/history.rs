use super::*;

// Populate complete minutes in one statement so the next real claim can cross the limit.
async fn seed_runs(tasks: &Tasks, id: i64, count: i64, status: &str) -> anyhow::Result<i64> {
    let rows = sqlx::query(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?)
         INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status)
         SELECT id,task_key,'history','pug-task','old','scheduled',n*60,? FROM seq,main.task WHERE id=?",
    )
    .bind(count)
    .bind(status)
    .bind(id)
    .execute(&tasks.db)
    .await?;
    Ok(rows.last_insert_rowid())
}

async fn check_history(tasks: &Tasks, id: i64, expected: Vec<i64>) -> anyhow::Result<()> {
    // Verify physical retention independently of the history endpoint's LIMIT.
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM history.task_run WHERE task_id=?")
        .bind(id)
        .fetch_one(&tasks.db)
        .await?;
    assert_eq!(count, 100);
    let history = tasks.history(Some(id)).await?;
    assert_eq!(history.iter().map(|r| r.id).collect::<Vec<_>>(), expected);
    Ok(())
}

#[tokio::test]
async fn claims_keep_100_runs_per_task_including_active_workers() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let other = tasks.save(&token, None, example(), &zone, None).await?;
    let (active, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    let skipped = seed_runs(&tasks, task.id, 99, "skipped").await?;
    seed_runs(&tasks, other.id, 100, "success").await?;
    let (run, _) = tasks
        .claim(other.id, &other.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    check_history(&tasks, task.id, (active.id..=skipped).rev().collect()).await?;
    let expected = (run.id - 99..=run.id).rev().collect::<Vec<_>>();
    check_history(&tasks, other.id, expected.clone()).await?;

    // The hundredth overlap evicts the oldest skip while the worker keeps its slot.
    sqlx::query("UPDATE task SET saved_minute=0 WHERE id=?")
        .bind(task.id)
        .execute(db.pool())
        .await?;
    let overlap = loop {
        let now = system::unix_time() as i64;
        if let Some((run, _)) = tasks
            .claim(task.id, &task.revision, Trigger::Scheduled(now, None))
            .await?
        {
            break run;
        }
        // A tick that crosses a minute boundary must use the new minute.
        assert_ne!(now / 60, system::unix_time() as i64 / 60);
    };
    assert_eq!(overlap.status, "skipped");
    assert_eq!(tasks.run(active.id).await?.status, "running");
    let mut kept = vec![overlap.id];
    kept.extend((active.id + 2..=skipped).rev());
    kept.push(active.id);
    check_history(&tasks, task.id, kept).await?;
    check_history(&tasks, other.id, expected).await?;
    let history = tasks.history(None).await?;
    assert_eq!(history.len(), 30);
    assert_eq!((history[0].id, history[1].id), (overlap.id, run.id));
    Ok(())
}

#[tokio::test]
async fn manual_result_lookup_stays_read_only_when_the_original_run_expires() -> anyhow::Result<()>
{
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let task = tasks
        .save(&token, None, example(), &system::local_timezone(), None)
        .await?;
    let key = "0123456789abcdef0123456789abcdef";
    let outcome = runner::Outcome {
        status: "success".into(),
        exit_code: Some(0),
        output: "ready".into(),
    };
    let (first, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, Some(key)))
        .await?
        .unwrap();
    tasks.finish(first.id, 1, &outcome).await?;
    seed_runs(&tasks, task.id, 99, "success").await?;
    assert_eq!(
        tasks.manual_result(task.id, key).await?.unwrap().id,
        first.id
    );

    // The next claim evicts the original ID. Repeated reads must leave the
    // same 100 records and no queued worker.
    let (last, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    tasks.finish(last.id, 1, &outcome).await?;
    for _ in 0..2 {
        assert!(tasks.manual_result(task.id, key).await?.is_none());
    }
    check_history(&tasks, task.id, (first.id + 1..=last.id).rev().collect()).await?;
    let pending: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM history.task_worker")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(pending, 0);
    Ok(())
}

#[tokio::test]
async fn failed_deletion_marker_preserves_task_and_history() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let run = seed_runs(&tasks, task.id, 1, "success").await?;
    // Fail the first commit before the cleanup can touch local history.
    sqlx::query(
        "CREATE TRIGGER block_delete BEFORE UPDATE OF definition ON task WHEN NEW.definition IS NULL
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
    )
    .execute(db.pool())
    .await?;
    assert!(matches!(
        tasks.delete(&token, task.id, &task.revision).await,
        Err(Error::Database(_))
    ));
    assert_eq!(tasks.get(task.id).await?.last.unwrap().id, run);
    assert_eq!(tasks.run(run).await?.status, "success");
    Ok(())
}

#[tokio::test]
async fn restart_preserves_history_and_keeps_deleted_runs_absent() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let other = tasks.save(&token, None, example(), &zone, None).await?;
    let deleted = tasks.save(&token, None, example(), &zone, None).await?;
    let latest = seed_runs(&tasks, task.id, 100, "success").await?;
    let second = seed_runs(&tasks, other.id, 100, "success").await?;
    let removed = seed_runs(&tasks, deleted.id, 100, "failed").await?;
    tasks.delete(&token, deleted.id, &deleted.revision).await?;
    assert!(tasks.history(Some(deleted.id)).await?.is_empty());
    db.close().await;

    for _ in 0..2 {
        let db = Accounts::open(&file, true).await?;
        let tasks = Tasks::new(db.pool(), &config);
        tasks.recover().await?;
        for (id, last) in [(task.id, latest), (other.id, second)] {
            check_history(&tasks, id, (last - 99..=last).rev().collect()).await?;
        }
        assert!(tasks.history(Some(deleted.id)).await?.is_empty());
        assert!(matches!(tasks.run(removed).await, Err(Error::Missing)));
        assert!(matches!(tasks.get(deleted.id).await, Err(Error::Missing)));
        db.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn restart_preserves_transcripts_and_interrupts_unfinished_runs_once() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let claim = || tasks.claim(task.id, &task.revision, Trigger::Manual(&token, None));
    let (run, _) = claim().await?.unwrap();
    let outcome = runner::Outcome {
        status: "success".into(),
        exit_code: Some(0),
        output: "检查完成\n".into(),
    };
    tasks.finish(run.id, 123, &outcome).await?;

    let other = tasks.save(&token, None, example(), &zone, None).await?;
    let (active, _) = tasks
        .claim(other.id, &other.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    db.close().await;

    let db = Accounts::open(&file, true).await?;
    let tasks = Tasks::new(db.pool(), &config);
    tasks.recover().await?;
    tasks.recover().await?;
    assert_eq!(tasks.get(task.id).await?.task, example());
    let saved = tasks.run(run.id).await?;
    assert_eq!(saved.output, Some(outcome.output));
    assert_eq!(saved.duration_ms, Some(123));
    assert_eq!(saved.exit_code, Some(0));
    assert_eq!(tasks.run(active.id).await?.status, "interrupted");
    assert_eq!(tasks.history(None).await?.len(), 2);
    assert_eq!(tasks.get(other.id).await?.task, example());
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn restore_keeps_task_definitions_and_starts_a_new_history() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let other_host = tempfile::tempdir()?;
    let target = other_host.path().join("pug.db");
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password.clone()).await?.unwrap();
    let config = config::Tasks::default();
    let source = Tasks::new(db.pool(), &config);
    let zone = system::local_timezone();
    let task = source.save(&token, None, example(), &zone, None).await?;
    let request = "00112233445566778899aabbccddeeff";
    let mut originals = Vec::new();
    for (status, exit_code, output) in [
        ("success", Some(0), "old result"),
        ("failed", Some(1), "old error"),
        ("running", None, ""),
    ] {
        let key = (status == "success").then_some(request);
        let (run, _) = source
            .claim(task.id, &task.revision, Trigger::Manual(&token, key))
            .await?
            .unwrap();
        if exit_code.is_some() {
            let result = runner::Outcome {
                status: status.into(),
                exit_code,
                output: output.into(),
            };
            source.finish(run.id, 123, &result).await?;
        }
        originals.push((run.id, status, output));
    }
    // Back up only the portable database while the source still has a running job.
    let portable_count = || {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM main.sqlite_schema WHERE name IN ('task_run','task_worker')",
        )
    };
    assert_eq!(portable_count().fetch_one(db.pool()).await?, 0);
    sqlx::query("VACUUM main INTO ?")
        .bind(target.to_str().unwrap())
        .execute(db.pool())
        .await?;

    Accounts::restore(&target).await?;
    let copy = Accounts::open(&target, true).await?;
    let restored = Tasks::new(copy.pool(), &config);
    restored.recover().await?;
    let saved = restored.get(task.id).await?;
    assert_eq!(saved.task, example());
    assert!(saved.last.is_none());
    assert!(restored.history(None).await?.is_empty());
    for (id, status, output) in originals {
        assert!(matches!(restored.run(id).await, Err(Error::Missing)));
        let old = source.run(id).await?;
        assert_eq!(old.status, status);
        assert_eq!(old.output.as_deref(), Some(output));
    }

    let token = copy.login(&name, password).await?.unwrap();
    let (run, worker) = restored
        .claim(saved.id, &saved.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    assert!(worker);
    let result = runner::Outcome {
        status: "success".into(),
        exit_code: Some(0),
        output: "new result".into(),
    };
    restored.finish(run.id, 42, &result).await?;
    assert_eq!(restored.history(Some(saved.id)).await?.len(), 1);
    assert_eq!(restored.run(run.id).await?.output, Some(result.output));
    // The restored host can reuse a numeric run ID. Requests belong to the source host.
    assert_eq!(
        source.manual_result(task.id, request).await?.unwrap().id,
        run.id
    );
    assert!(restored.manual_result(saved.id, request).await?.is_none());
    assert_eq!(portable_count().fetch_one(copy.pool()).await?, 0);
    assert_eq!(source.history(Some(task.id)).await?.len(), 3);
    copy.close().await;
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn restore_manual_tasks_wait_for_an_explicit_run() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password.clone()).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let mut manual = example();
    manual.plans.clear();
    let task = tasks
        .save(&token, None, manual, &system::local_timezone(), None)
        .await?;
    // Exercise both serialized forms in the same scheduler tick.
    sqlx::query("INSERT INTO task(definition) SELECT json_remove(definition,'$.plans') FROM task")
        .execute(db.pool())
        .await?;
    sqlx::query("UPDATE task SET saved_minute=0")
        .execute(db.pool())
        .await?;
    db.close().await;

    let other_host = tempfile::tempdir()?;
    let target = other_host.path().join("pug.db");
    Accounts::prepare_backup(&path).await?;
    std::fs::copy(&path, &target)?;
    Accounts::restore(&target).await?;
    let db = Accounts::open(&target, true).await?;
    let token = db.login(&name, password).await?.unwrap();
    let restored = Tasks::new(db.pool(), &config);
    restored.tick().await?;
    assert!(restored.history(None).await?.is_empty());
    let items = restored
        .list(&system::local_timezone(), system::unix_time() as i64)
        .await?;
    assert_eq!(items.len(), 2);
    for item in items {
        assert_eq!(restored.get(item.id).await?.task, task.task);
        assert!(item.next.is_empty());
        let (run, launch) = restored
            .claim(item.id, &item.revision, Trigger::Manual(&token, None))
            .await?
            .unwrap();
        assert!(launch);
        assert_eq!(run.trigger, "manual");
        assert!(restored.get(item.id).await?.next.is_empty());
    }
    Ok(())
}
