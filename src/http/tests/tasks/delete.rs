use super::*;

// Seed completed runs directly so this HTTP test can run on hosts without systemd.
async fn record_run(
    db: &Accounts,
    task: &Value,
    output: &str,
    request: Option<&str>,
) -> Result<String> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status,output,request_id)
         SELECT id,task_key,?2,'pug-task',?3,'manual',unixepoch(),'success',?4,?5
         FROM main.task WHERE id=?1 RETURNING id",
    )
    .bind(task["id"].as_i64().unwrap())
    .bind(task["name"].as_str().unwrap())
    .bind(task["revision"].as_str().unwrap())
    .bind(output)
    .bind(request)
    .fetch_one(db.pool())
    .await?;
    Ok(format!("/api/tasks/runs/{id}"))
}

#[tokio::test]
async fn deleting_a_task_removes_only_its_runs_across_all_revisions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let app = router(&Config::default(), db.clone())?;
    let credentials = json!({"username":username,"password":password});
    let login = call(&app, "/api/login", "POST", credentials, "").await;
    assert_eq!(login.status(), StatusCode::OK);
    let header = login.headers()[header::SET_COOKIE].to_str()?;
    let cookie = header.split(';').next().unwrap();
    let get =
        async |path: &str| response_json(call(&app, path, "GET", Value::Null, cookie).await).await;

    // Tasks can share names and scripts. Only their IDs distinguish their histories.
    let mut body = json!({"timezone":system::local_timezone(),
        "task":{"name":"日志检查","code":"echo ok","interpreter":"sh","timeout":1,"user":"pug-task","plans":[]}});
    let root = "/api/tasks";
    let first = response_json(call(&app, root, "POST", body.clone(), cookie).await).await?;
    let other = response_json(call(&app, root, "POST", body.clone(), cookie).await).await?;
    let old_run = record_run(&db, &first, "old", None).await?;
    let other_run = record_run(&db, &other, "keep", None).await?;
    let task = format!("{root}/{}", first["id"]);
    body["revision"] = first["revision"].clone();
    body["task"]["code"] = json!("echo updated");
    let current = response_json(call(&app, &task, "PUT", body, cookie).await).await?;
    let new_run = record_run(&db, &current, "new", None).await?;
    let overview = "/api/tasks/runs";
    let history = format!("{overview}?taskId={}", first["id"]);
    let other_history = format!("{overview}?taskId={}", other["id"]);
    let other_task = format!("{root}/{}", other["id"]);
    let retained = get(&other_history).await?;
    let unchanged = get(&other_task).await?;
    assert_eq!(retained.as_array().unwrap().len(), 1);

    let delete = format!("{task}/delete");
    let stale = json!({"revision":first["revision"]});
    let response = call(&app, &delete, "POST", stale, cookie).await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(get(&task).await?["revision"], current["revision"]);
    assert_eq!(get(&history).await?.as_array().unwrap().len(), 2);
    assert_eq!(get(overview).await?.as_array().unwrap().len(), 3);
    assert_eq!(get(&old_run).await?["output"], "old");
    assert_eq!(get(&new_run).await?["output"], "new");

    let latest = json!({"revision":current["revision"]});
    let response = call(&app, &delete, "POST", latest, cookie).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    for path in [&task, &old_run, &new_run] {
        let response = call(&app, path, "GET", Value::Null, cookie).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    assert_eq!(get(&history).await?, json!([]));
    assert_eq!(get(overview).await?, retained);
    assert_eq!(get(&other_history).await?, retained);
    assert_eq!(get(&other_task).await?, unchanged);
    assert_eq!(get(&other_run).await?["output"], "keep");
    Ok(())
}

#[tokio::test]
async fn restore_hides_a_deleted_task_while_history_cleanup_is_pending() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("test.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db.clone())?;
    let root = "/api/tasks";
    let create = async || response_json(call(&app, root, "POST", task_body(), &cookie).await).await;
    let first = create().await?;
    let other = create().await?;
    let request = "0123456789abcdef0123456789abcdef";
    let other_run = record_run(&db, &other, "keep", None).await?;
    let run = record_run(&db, &first, "remove", Some(request)).await?;
    let task = format!("{root}/{}", first["id"]);
    let lookup = format!("{task}/run?requestId={request}");
    let result = response_json(call(&app, &lookup, "GET", Value::Null, &cookie).await).await?;
    assert_eq!(result["taskId"], first["id"]);

    // Fail the local cleanup after the portable deletion has committed.
    sqlx::query(
        "CREATE TRIGGER history.block_cleanup BEFORE DELETE ON task_run
         BEGIN SELECT RAISE(ABORT, 'injected cleanup failure'); END",
    )
    .execute(db.pool())
    .await?;
    let body = json!({"revision":first["revision"]});
    let deleted = call(&app, &format!("{task}/delete"), "POST", body, &cookie).await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let pending: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM main.task t JOIN history.task_run r
         ON r.task_id=t.id AND r.task_key=t.task_key
         WHERE t.id=? AND t.definition IS NULL AND r.request_id=?",
    )
    .bind(first["id"].as_i64().unwrap())
    .bind(request)
    .fetch_one(db.pool())
    .await?;
    assert_eq!(pending, 1);

    // Both the pending deletion and the completed cleanup have the same visible state.
    let check = async |app: &Router| -> Result<()> {
        let get = async |path: &str| {
            response_json(call(app, path, "GET", Value::Null, &cookie).await).await
        };
        for path in [&task, &run, &lookup] {
            assert_eq!(
                call(app, path, "GET", Value::Null, &cookie).await.status(),
                StatusCode::NOT_FOUND,
                "{path}"
            );
        }
        let list = get(root).await?;
        assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(list["tasks"][0]["id"], other["id"]);
        let recent = get("/api/tasks/runs").await?;
        assert_eq!(recent.as_array().unwrap().len(), 1);
        assert_eq!(recent[0]["taskId"], other["id"]);
        assert_eq!(list["tasks"][0]["last"], recent[0]);
        let kept = get(&format!("{root}/{}", other["id"])).await?;
        assert_eq!(kept["code"], other["code"]);
        assert_eq!(kept["last"], recent[0]);
        assert_eq!(
            get(&format!("{root}/runs?taskId={}", first["id"])).await?,
            json!([])
        );
        assert_eq!(
            get(&format!("{root}/runs?taskId={}", other["id"])).await?,
            recent
        );
        assert_eq!(get(&other_run).await?["output"], "keep");
        Ok(())
    };
    check(&app).await?;
    sqlx::query("DROP TRIGGER history.block_cleanup")
        .execute(db.pool())
        .await?;
    drop(app);
    db.close().await;

    let reopened = Accounts::open(&file, true).await?;
    for query in [
        "SELECT id FROM main.task",
        "SELECT task_id FROM history.task_run",
    ] {
        let ids: Vec<i64> = sqlx::query_scalar(query).fetch_all(reopened.pool()).await?;
        assert_eq!(ids, [other["id"].as_i64().unwrap()]);
    }
    check(&router(&Config::default(), reopened)?).await
}
