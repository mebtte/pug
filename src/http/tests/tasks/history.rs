use super::*;

#[tokio::test]
async fn restore_task_history_pages_only_visible_runs_before_the_cursor() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("test.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    // Interleave two identically named tasks with a common timestamp. The
    // oldest output must survive a restart and remain accessible by run ID.
    seed_pair(&db).await?;
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<244)
         INSERT INTO history.task_run(id,task_id,task_key,name,user,revision,trigger,started_at,status,output)
         SELECT n,t.id,t.task_key,'原任务','pug-task','old','manual',unixepoch()-89*86400,'success','log '||n
         FROM seq JOIN main.task t ON t.id=1+n%2",
    )
    .execute(db.pool())
    .await?;
    db.close().await;
    let db = Accounts::open(&file, true).await?;
    // Exclude a run that expired between cleanups and one belonging to
    // another portable database, even when they have the largest IDs.
    sqlx::raw_sql(
        "UPDATE history.task_run SET started_at=unixepoch()-90*86400-1 WHERE id=243;
         UPDATE history.task_run SET task_key='other' WHERE id=244;",
    )
    .execute(db.pool())
    .await?;
    let app = router(&Config::default(), db)?;
    let get =
        async |path: &str| response_json(call(&app, path, "GET", Value::Null, &cookie).await).await;
    let overview = get("/api/tasks/runs").await?;
    let overview = overview.as_array().unwrap();
    assert_eq!(overview.len(), 30);
    assert!(overview.iter().all(|row| row.get("output").is_none()));
    assert_eq!(overview[0]["id"], 242);
    assert_eq!(overview[29]["id"], 213);
    let list = get("/api/tasks").await?;
    assert_eq!(list["tasks"][0]["last"], overview[1]);
    assert_eq!(list["tasks"][1]["last"], overview[0]);
    assert_eq!(get("/api/tasks/1").await?["last"], overview[0]);
    assert_eq!(get("/api/tasks/2").await?["last"], overview[1]);

    let first = get("/api/tasks/runs?taskId=2").await?;
    let first = first.as_array().unwrap();
    assert_eq!(first.len(), 100);
    assert_eq!(
        get("/api/tasks/runs?taskId=2&limit=1").await?,
        json!([first[0]])
    );
    let before = first[99]["id"].as_i64().unwrap();
    let older = get(&format!(
        "/api/tasks/runs?taskId=2&before={before}&limit=21"
    ))
    .await?;
    let older = older.as_array().unwrap();
    assert_eq!(older.len(), 21);
    for (index, row) in first.iter().chain(older).enumerate() {
        assert_eq!(row["taskId"], 2);
        assert_eq!(row["id"], 241 - 2 * index);
        assert!(row.get("output").is_none());
    }
    assert_eq!(get("/api/tasks/runs?taskId=2&before=1").await?, json!([]));
    assert_eq!(get("/api/tasks/runs/1").await?["output"], "log 1");
    for path in ["/api/tasks/runs/243", "/api/tasks/runs/244"] {
        assert_eq!(
            call(&app, path, "GET", Value::Null, &cookie).await.status(),
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn restore_task_history_validates_page_bounds_and_scope() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db)?;
    let status = async |query: &str| {
        let path = format!("/api/tasks/runs?{query}");
        call(&app, &path, "GET", Value::Null, &cookie)
            .await
            .status()
    };
    for query in [
        "before=1",
        "limit=20",
        "taskId=2&before=0",
        "taskId=2&before=-1",
        "taskId=2&limit=0",
        "taskId=2&limit=101",
    ] {
        assert_eq!(
            status(query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{query}"
        );
    }
    for query in ["taskId=2&before=abc", "taskId=2&limit=1.5"] {
        assert_eq!(status(query).await, StatusCode::BAD_REQUEST, "{query}");
    }
    for query in ["taskId=2&limit=1", "taskId=2&limit=100"] {
        assert_eq!(status(query).await, StatusCode::OK, "{query}");
    }
    Ok(())
}
