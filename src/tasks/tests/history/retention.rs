use super::*;

const REQUEST: &str = "0123456789abcdef0123456789abcdef";
const WINDOW: i64 = 90 * 86_400;

async fn complete(
    tasks: &Tasks,
    token: &str,
    task: &Task,
    key: Option<&str>,
) -> anyhow::Result<i64> {
    let (run, launch) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(token, key))
        .await?
        .unwrap();
    assert!(launch);
    let result = runner::Outcome {
        status: "success".into(),
        exit_code: Some(0),
        output: format!("result {}", run.id),
    };
    tasks.finish(run.id, 1, &result).await?;
    Ok(run.id)
}

#[tokio::test]
async fn restart_keeps_outputs_beyond_the_first_hundred_runs() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let task = tasks
        .save(&token, None, example(), &system::local_timezone(), None)
        .await?;
    let first = complete(&tasks, &token, &task, Some(REQUEST)).await?;
    sqlx::query("UPDATE history.task_run SET started_at=unixepoch()-89*86400 WHERE id=?")
        .bind(first)
        .execute(db.pool())
        .await?;
    // Exercise the actual claim path that used to evict the oldest result.
    for _ in 0..100 {
        complete(&tasks, &token, &task, None).await?;
    }
    db.close().await;

    let db = Accounts::open(&file, true).await?;
    let tasks = Tasks::new(db.pool(), &config);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM history.task_run")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(count, 101);
    assert_eq!(tasks.history(None).await?.len(), 30);
    assert_eq!(
        tasks.manual_result(task.id, REQUEST).await?.unwrap().id,
        first
    );
    assert_eq!(
        tasks.run(first).await?.output,
        Some(format!("result {first}"))
    );
    Ok(())
}

#[tokio::test]
async fn expired_results_are_hidden_before_cleanup_and_pruned_on_restart() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let zone = system::local_timezone();
    let task = tasks.save(&token, None, example(), &zone, None).await?;
    let old = complete(&tasks, &token, &task, Some(REQUEST)).await?;
    let now = system::unix_time() as i64;
    let age = |id| {
        sqlx::query("UPDATE history.task_run SET started_at=? WHERE id=?")
            .bind(now - WINDOW - 1)
            .bind(id)
    };
    age(old).execute(db.pool()).await?;
    assert!(tasks.history(None).await?.is_empty());
    assert!(tasks.history(Some(task.id)).await?.is_empty());
    assert!(matches!(tasks.run(old).await, Err(Error::Missing)));
    assert!(tasks.get(task.id).await?.last.is_none());
    assert!(tasks.list(&zone, now).await?[0].last.is_none());
    for _ in 0..2 {
        assert!(tasks.manual_result(task.id, REQUEST).await?.is_none());
    }
    // The expired request ID still reserves its slot until physical cleanup.
    assert!(
        tasks
            .claim(
                task.id,
                &task.revision,
                Trigger::Manual(&token, Some(REQUEST))
            )
            .await?
            .is_none()
    );
    let counts = || {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT (SELECT count(*) FROM history.task_run), (SELECT count(*) FROM history.task_worker)",
        )
    };
    assert_eq!(counts().fetch_one(db.pool()).await?, (1, 0));
    let (active, _) = tasks
        .claim(task.id, &task.revision, Trigger::Manual(&token, None))
        .await?
        .unwrap();
    age(active.id).execute(db.pool()).await?;
    assert_eq!(counts().fetch_one(db.pool()).await?, (2, 1));
    db.close().await;

    // The worker still needs its snapshot, even after a large clock jump.
    for _ in 0..2 {
        let db = Accounts::open(&file, true).await?;
        let tasks = Tasks::new(db.pool(), &config);
        assert_eq!(counts().fetch_one(db.pool()).await?, (1, 1));
        assert_eq!(tasks.run(active.id).await?.status, "running");
        assert_eq!(tasks.get(task.id).await?.last.unwrap().id, active.id);
        assert_eq!(tasks.history(Some(task.id)).await?[0].id, active.id);
        db.close().await;
    }
    Ok(())
}
