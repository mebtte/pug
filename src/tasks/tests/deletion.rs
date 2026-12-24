use super::*;

const REQUEST: &str = "00112233445566778899aabbccddeeff";

async fn record(tasks: &Tasks, token: &str, task: &Task) -> anyhow::Result<i64> {
    let (run, launch) = tasks
        .claim(
            task.id,
            &task.revision,
            Trigger::Manual(token, Some(REQUEST)),
        )
        .await?
        .unwrap();
    assert!(launch);
    let outcome = runner::Outcome {
        status: "success".into(),
        exit_code: Some(0),
        output: "private output".into(),
    };
    tasks.finish(run.id, 1, &outcome).await?;
    Ok(run.id)
}

#[tokio::test]
async fn restore_retries_only_the_marker_after_history_is_gone() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let config = config::Tasks::default();
    let tasks = Tasks::new(db.pool(), &config);
    let zone = system::local_timezone();
    let task = tasks
        .save(&token, None, example(), &zone, Some(REQUEST))
        .await?;
    record(&tasks, &token, &task).await?;
    // Simulate a failure of the last write, after the local commit.
    sqlx::query(
        "CREATE TRIGGER keep_marker BEFORE DELETE ON task
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
    )
    .execute(db.pool())
    .await?;
    tasks.delete(&token, task.id, &task.revision).await?;
    db.close().await;

    let db = Accounts::open(&file, true).await?;
    let tasks = Tasks::new(db.pool(), &config);
    let pending: (i64, i64) = sqlx::query_as(
        "SELECT id,(SELECT count(*) FROM history.task_run) FROM main.task
         WHERE definition IS NULL AND request_id IS NULL",
    )
    .fetch_one(db.pool())
    .await?;
    assert_eq!(pending, (task.id, 0));
    assert!(matches!(
        tasks
            .claim(task.id, &task.revision, Trigger::Manual(&token, None))
            .await,
        Err(Error::Missing)
    ));
    assert!(matches!(
        tasks
            .save(
                &token,
                Some((task.id, &task.revision)),
                example(),
                &zone,
                None
            )
            .await,
        Err(Error::Missing)
    ));
    tasks.tick().await?;
    disarm(db.pool()).await?;
    let replacement = tasks
        .save(&token, None, example(), &zone, Some(REQUEST))
        .await?;
    assert_ne!(replacement.id, task.id);
    let run = record(&tasks, &token, &replacement).await?;
    sqlx::query("DROP TRIGGER keep_marker")
        .execute(db.pool())
        .await?;
    db.close().await;

    for _ in 0..2 {
        let db = Accounts::open(&file, true).await?;
        let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM main.task")
            .fetch_all(db.pool())
            .await?;
        assert_eq!(ids, [replacement.id]);
        let tasks = Tasks::new(db.pool(), &config);
        assert_eq!(tasks.run(run).await?.task_id, replacement.id);
        db.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn restore_reused_task_number_keeps_each_volumes_history_separate() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let first = dir.path().join("first.db");
    let other = dir.path().join("other.db");
    let history = dir.path().join("task-runs.db");
    let sessions = dir.path().join("sessions.db");
    let config = config::Tasks::default();
    let zone = system::local_timezone();
    // Fork before creating the task. Both copies will allocate the same ID
    // with identical credentials, definition, revision number and request ID.
    let db = Accounts::with_local(&first, &history, &sessions).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    sqlx::query("VACUUM main INTO ?")
        .bind(other.to_str().unwrap())
        .execute(db.pool())
        .await?;
    let tasks = Tasks::new(db.pool(), &config);
    let original = tasks.save(&token, None, example(), &zone, None).await?;
    let kept = record(&tasks, &token, &original).await?;
    db.close().await;

    let db = Accounts::with_local(&other, &history, &sessions).await?;
    let tasks = Tasks::new(db.pool(), &config);
    let duplicate = tasks.save(&token, None, example(), &zone, None).await?;
    assert_eq!(duplicate.id, original.id);
    assert_ne!(duplicate.revision, original.revision);
    assert!(duplicate.last.is_none());
    assert!(tasks.list(&zone, 0).await?[0].last.is_none());
    assert!(tasks.history(None).await?.is_empty());
    assert!(tasks.manual_result(duplicate.id, REQUEST).await?.is_none());
    assert!(matches!(tasks.run(kept).await, Err(Error::Missing)));
    assert!(matches!(
        tasks.delete(&token, duplicate.id, &original.revision).await,
        Err(Error::Conflict)
    ));
    let removed = record(&tasks, &token, &duplicate).await?;
    assert_ne!(kept, removed);
    // The other volume's busy unit blocks a conflicting launch, while
    // deletion only checks workers belonging to this exact task.
    sqlx::query("UPDATE history.task_run SET status='running' WHERE id=?")
        .bind(kept)
        .execute(db.pool())
        .await?;
    assert!(matches!(
        tasks
            .claim(
                duplicate.id,
                &duplicate.revision,
                Trigger::Manual(&token, None)
            )
            .await,
        Err(Error::Busy)
    ));
    sqlx::query(
        "CREATE TRIGGER history.block_cleanup BEFORE DELETE ON task_run
         BEGIN SELECT RAISE(ABORT, 'injected failure'); END",
    )
    .execute(db.pool())
    .await?;
    tasks
        .delete(&token, duplicate.id, &duplicate.revision)
        .await?;
    sqlx::query("UPDATE history.task_run SET status='success' WHERE id=?")
        .bind(kept)
        .execute(db.pool())
        .await?;
    sqlx::query("DROP TRIGGER history.block_cleanup")
        .execute(db.pool())
        .await?;
    db.close().await;

    // An empty target can acknowledge the copied marker independently.
    let fresh = dir.path().join("fresh.db");
    // Finish the stopped-host checkpoint before copying just the main file.
    Accounts::prepare_backup(&other).await?;
    std::fs::copy(&other, &fresh)?;
    Accounts::restore(&fresh).await?;
    let db = Accounts::open(&fresh, true).await?;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM task")
            .fetch_one(db.pool())
            .await?,
        0
    );
    db.close().await;
    let db = Accounts::with_local(&other, &history, &sessions).await?;
    let runs: Vec<i64> = sqlx::query_scalar("SELECT id FROM history.task_run")
        .fetch_all(db.pool())
        .await?;
    assert_eq!(runs, [kept]);
    db.close().await;
    let db = Accounts::with_local(&first, &history, &sessions).await?;
    let tasks = Tasks::new(db.pool(), &config);
    assert_eq!(
        tasks.run(kept).await?.output.as_deref(),
        Some("private output")
    );
    assert_eq!(tasks.get(original.id).await?.last.unwrap().id, kept);
    db.close().await;
    Ok(())
}
