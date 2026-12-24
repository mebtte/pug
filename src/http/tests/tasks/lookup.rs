use super::*;

const REQUEST: &str = "0123456789abcdef0123456789abcdef";
const SCHEDULED: &str = "11111111111111111111111111111111";

#[tokio::test]
async fn restore_manual_run_lookup_requires_a_session_and_matching_request() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db.clone())?;
    let endpoint = "/api/tasks/1/run";
    let path = format!("{endpoint}?requestId={REQUEST}");

    // Both tasks exist and share a name. Only task 1 has a matching manual run.
    seed_pair(&db).await?;
    sqlx::query(
        "WITH runs(origin,started,status,key) AS (
             VALUES ('manual',unixepoch()-60,'running',?), ('scheduled',unixepoch(),'skipped',?)
         )
         INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status,request_id)
         SELECT t.id,t.task_key,'原任务','pug-task','v1',r.origin,r.started,r.status,r.key
         FROM main.task t CROSS JOIN runs r WHERE t.id=1",
    )
    .bind(REQUEST)
    .bind(SCHEDULED)
    .execute(db.pool())
    .await?;
    assert_eq!(
        call(&app, &path, "GET", Value::Null, "").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let get = async |path: &str| call(&app, path, "GET", Value::Null, &cookie).await;
    assert_eq!(get(endpoint).await.status(), StatusCode::BAD_REQUEST);
    for invalid in [
        "",
        "abcd",
        &REQUEST.to_uppercase(),
        &"g".repeat(32),
        &"a".repeat(33),
    ] {
        assert_eq!(
            get(&format!("{endpoint}?requestId={invalid}"))
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{invalid}"
        );
    }
    for missing in [
        format!("/api/tasks/2/run?requestId={REQUEST}"),
        format!("{endpoint}?requestId={SCHEDULED}"),
        format!("{endpoint}?requestId={}", "0".repeat(32)),
    ] {
        assert_eq!(
            get(&missing).await.status(),
            StatusCode::NOT_FOUND,
            "{missing}"
        );
    }
    let running = response_json(get(&path).await).await?;
    assert_eq!(running["status"], "running");
    assert_eq!(running.get("exitCode"), Some(&Value::Null));
    assert!(running.get("output").is_none());
    Ok(())
}

#[tokio::test]
async fn restore_manual_run_lookup_returns_the_original_result_after_an_edit() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("test.db");
    let db = Accounts::open(&file, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db.clone())?;
    let mut body = task_body();
    let task = response_json(call(&app, "/api/tasks", "POST", body.clone(), &cookie).await).await?;
    let id = task["id"].as_i64().unwrap();
    let endpoint = format!("/api/tasks/{id}");
    let lookup = format!("{endpoint}/run?requestId={REQUEST}");
    // Seed the worker's record directly so this test is independent of systemd.
    let started = system::unix_time() as i64 - 60;
    let run: i64 = sqlx::query_scalar(
        "INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status,request_id)
         SELECT id,task_key,'原任务','pug-task',?2,'manual',?3,'running',?4
         FROM main.task WHERE id=?1 RETURNING id",
    )
    .bind(id)
    .bind(task["revision"].as_str().unwrap())
    .bind(started)
    .bind(REQUEST)
    .fetch_one(db.pool())
    .await?;
    let active = response_json(call(&app, &lookup, "GET", Value::Null, &cookie).await).await?;
    assert_eq!(active["id"], run);
    assert_eq!(active["status"], "running");
    sqlx::query(
        "UPDATE history.task_run SET status='failed',exit_code=7,duration_ms=42,output='log' WHERE id=?",
    )
    .bind(run)
    .execute(db.pool())
    .await?;
    body["revision"] = task["revision"].clone();
    body["task"]["name"] = json!("新任务");
    body["task"]["code"] = json!("exit 0");
    let current = response_json(call(&app, &endpoint, "PUT", body, &cookie).await).await?;
    assert_ne!(current["revision"], task["revision"]);
    sqlx::query(
        "INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status,exit_code)
         SELECT id,task_key,'新任务','pug-task',?2,'manual',unixepoch(),'success',0
         FROM main.task WHERE id=?1",
    )
    .bind(id)
    .bind(current["revision"].as_str().unwrap())
    .execute(db.pool())
    .await?;
    drop(app);
    db.close().await;

    let db = Accounts::open(&file, true).await?;
    let app = router(&Config::default(), db.clone())?;
    let runs = || {
        sqlx::query_as::<_, (i64, String, String)>(
            "SELECT id,status,output FROM history.task_run ORDER BY id",
        )
    };
    let before = runs().fetch_all(db.pool()).await?;
    assert_eq!(before.len(), 2);
    for _ in 0..2 {
        let saved = response_json(call(&app, &lookup, "GET", Value::Null, &cookie).await).await?;
        assert_eq!(
            saved,
            json!({
                "id":run, "taskId":id, "name":"原任务", "user":"pug-task", "trigger":"manual",
                "startedAt":started, "durationMs":42, "status":"failed", "exitCode":7
            })
        );
    }
    assert_eq!(runs().fetch_all(db.pool()).await?, before);
    let delete = json!({"revision":current["revision"]});
    assert_eq!(
        call(&app, &format!("{endpoint}/delete"), "POST", delete, &cookie)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&app, &lookup, "GET", Value::Null, &cookie)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    Ok(())
}
