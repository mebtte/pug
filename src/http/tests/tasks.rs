mod backup;
mod delete;
mod lookup;
mod reboot;

use super::*;

async fn response_json(response: Response) -> Result<Value> {
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 512 * 1024).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn task_body() -> Value {
    json!({"timezone":system::local_timezone(),
        "task":{"name":"原任务","code":"exit 7","interpreter":"sh","timeout":1,"user":"pug-task"}})
}

async fn seed_pair(db: &Accounts) -> Result<()> {
    // Let SQLite assign a distinct task key to each copy of the same script.
    sqlx::query("INSERT INTO main.task(id,definition) VALUES (1,?1),(2,?1)")
        .bind(task_body()["task"].to_string())
        .execute(db.pool())
        .await?;
    Ok(())
}

#[tokio::test]
async fn task_writes_require_a_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    db.initialize().await?;
    let app = router(&Config::default(), db)?;
    for (path, method) in [
        ("/api/tasks", "POST"),
        ("/api/tasks/preview", "POST"),
        ("/api/tasks/1", "PUT"),
        ("/api/tasks/1/run", "POST"),
        ("/api/tasks/1/reboot", "POST"),
        ("/api/tasks/1/delete", "POST"),
    ] {
        assert_eq!(
            call(&app, path, method, json!({}), "").await.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    Ok(())
}

#[tokio::test]
async fn task_history_exposes_the_full_retained_set_and_a_short_overview() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    // Interleave two tasks so filtering after the limit would lose half the rows.
    seed_pair(&db).await?;
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<200)
         INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status,output)
         SELECT t.id,t.task_key,'原任务','pug-task','old','manual',n,'success','log'
         FROM seq JOIN main.task t ON t.id=1+n%2 ORDER BY n",
    )
    .execute(db.pool())
    .await?;
    let app = router(&Config::default(), db)?;
    for (path, count) in [("/api/tasks/runs", 30), ("/api/tasks/runs?taskId=2", 100)] {
        let data = response_json(call(&app, path, "GET", Value::Null, &cookie).await).await?;
        let rows = data.as_array().unwrap();
        assert_eq!(rows.len(), count);
        assert!(rows.iter().all(|row| row.get("output").is_none()));
        assert!(
            rows.windows(2)
                .all(|pair| pair[0]["id"].as_i64() > pair[1]["id"].as_i64())
        );
        if count == 100 {
            assert!(rows.iter().all(|row| row["taskId"] == 2));
        }
    }
    Ok(())
}

#[tokio::test]
async fn script_crud_preview_and_stale_writes_on_a_subpath() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let mut config = Config::default();
    config.http.base_path = "/ops/".parse().unwrap();
    let cookie = format!(
        "{}={token}",
        session::cookie_name(config.http.base_path.as_str())
    );
    let app = router(&config, db.clone())?;
    let root = "/ops/api/tasks";
    let list = response_json(call(&app, root, "GET", Value::Null, &cookie).await).await?;
    assert_eq!(list["users"], json!(["pug-task"]));
    let plans = json!([{"kind":"week","enabled":true,"cron":"0 2 * * 1,2,3,4,5"},
        {"kind":"cron","enabled":true,"cron":"0 4 * * 6,0"}]);
    let preview = response_json(
        call(
            &app,
            "/ops/api/tasks/preview",
            "POST",
            json!({"plans":plans}),
            &cookie,
        )
        .await,
    )
    .await?;
    assert_eq!(preview["next"].as_array().unwrap().len(), 3);
    let script = format!("# {}\necho ok", "x".repeat(9000));
    let mut body = json!({"timezone":list["timezone"],"requestId":"0123456789abcdef0123456789abcdef",
        "task":{"name":"备份配置","code":script,"interpreter":"sh","timeout":15,"user":"pug-task","plans":plans}});
    let saved = response_json(call(&app, root, "POST", body.clone(), &cookie).await).await?;
    let retry = response_json(call(&app, root, "POST", body.clone(), &cookie).await).await?;
    assert_eq!(saved["id"], retry["id"]);
    assert_eq!(saved["code"], script);
    let id = saved["id"].as_i64().unwrap();
    let endpoint = format!("{root}/{id}");
    let list = response_json(call(&app, root, "GET", Value::Null, &cookie).await).await?;
    assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
    assert!(list["tasks"][0].get("code").is_none());
    assert_eq!(
        call(&app, &endpoint, "PUT", body.clone(), &cookie)
            .await
            .status(),
        StatusCode::PRECONDITION_REQUIRED
    );
    body["task"]["name"] = json!("网站配置备份");
    assert_eq!(
        call(&app, root, "POST", body.clone(), &cookie)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    body["revision"] = saved["revision"].clone();
    let changed = response_json(call(&app, &endpoint, "PUT", body.clone(), &cookie).await).await?;
    assert_ne!(changed["revision"], saved["revision"]);
    let stale = json!({"revision":saved["revision"]});
    for (route, method, input) in [
        (endpoint.clone(), "PUT", body),
        (format!("{endpoint}/run"), "POST", stale.clone()),
        (format!("{endpoint}/delete"), "POST", stale),
    ] {
        assert_eq!(
            call(&app, &route, method, input, &cookie).await.status(),
            StatusCode::CONFLICT
        );
    }
    let app = router(&config, Accounts::open(&path, true).await?)?;
    let reloaded = response_json(call(&app, &endpoint, "GET", Value::Null, &cookie).await).await?;
    assert_eq!(reloaded["name"], "网站配置备份");
    assert_eq!(reloaded["plans"], plans);
    assert_eq!(reloaded["code"], script);
    let delete = call(
        &app,
        &format!("{endpoint}/delete"),
        "POST",
        json!({"revision":changed["revision"]}),
        &cookie,
    )
    .await;
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        call(&app, &endpoint, "GET", Value::Null, &cookie)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    // A replayed POST left one creation event. Deleting the task retains
    // the audit trail, including the rejected stale edits.
    let log = response_json(
        call(
            &app,
            "/ops/api/logs?category=tasks",
            "GET",
            Value::Null,
            &cookie,
        )
        .await,
    )
    .await?;
    let rows = log["records"].as_array().unwrap();
    let changes = rows
        .iter()
        .filter(|row| row["result"] == "success")
        .map(|row| row["action"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(changes, ["删除任务", "修改任务", "创建任务"]);
    assert!(
        rows.iter()
            .any(|r| r["detail"].as_str().unwrap().contains("已修改名称"))
    );
    assert!(
        rows.iter()
            .all(|r| r["actor"] == name && r["ip"] == "127.0.0.1")
    );
    assert!(
        rows.iter()
            .any(|r| r["result"] == "failure" && r["action"] == "删除任务")
    );
    assert!(rows[0]["detail"].as_str().unwrap().contains("网站配置备份"));
    for secret in [&token, "xxxxxxxxxx", "0123456789abcdef0123456789abcdef"] {
        assert!(!log.to_string().contains(secret));
    }
    Ok(())
}

#[tokio::test]
async fn tasks_accept_omitted_plans_and_removing_the_last_plan() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db)?;
    let write = async |path: &str, method: &str, data: Value| {
        response_json(call(&app, path, method, data, &cookie).await).await
    };
    let preview = write("/api/tasks/preview", "POST", json!({})).await?;
    assert_eq!(preview["next"], json!([]));
    let mut body = json!({"timezone":preview["timezone"], "task":{
        "name":"手动检查","code":"echo ok","interpreter":"sh","timeout":1,"user":"pug-task"
    }});
    let manual = write("/api/tasks", "POST", body.clone()).await?;
    assert_eq!(manual["plans"], json!([]));
    assert_eq!(manual["next"], json!([]));
    let path = format!("/api/tasks/{}", manual["id"]);
    body["revision"] = manual["revision"].clone();
    body["task"]["code"] = json!("echo private_marker");
    body["task"]["plans"] = json!([{"kind":"daily","cron":"0 3 * * *","enabled":true}]);
    let scheduled = write(&path, "PUT", body.clone()).await?;
    assert_eq!(scheduled["next"].as_array().unwrap().len(), 3);
    body["revision"] = scheduled["revision"].clone();
    body["task"]["plans"] = json!([]);
    let cleared = write(&path, "PUT", body).await?;
    assert_eq!(cleared["plans"], json!([]));
    assert_eq!(cleared["next"], json!([]));
    assert!(cleared["last"].is_null());
    let log = logs::read(&app, &cookie, "?category=tasks").await?;
    let records = &log["records"];
    assert!(
        records[0]["detail"]
            .as_str()
            .unwrap()
            .contains("仅手动运行")
    );
    assert!(
        records[1]["detail"]
            .as_str()
            .unwrap()
            .contains("已修改脚本内容, 运行计划")
    );
    assert!(!records.to_string().contains("private_marker"));
    Ok(())
}

#[tokio::test]
async fn task_writes_validate_identity_and_schedule_before_launch() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db)?;
    let mut body = json!({"timezone":system::local_timezone(),
        "task":{"name":"测试","code":"echo ok","interpreter":"bash","timeout":1,"user":"pug-task","plans":[]}});
    for (key, value) in [
        ("name", json!("  ")),
        ("user", json!("root")),
        ("user", json!("0")),
        ("interpreter", json!("/usr/bin/env")),
        ("timeout", json!(0)),
        ("timeout", json!(1441)),
        ("code", json!("字".repeat(22000))),
        ("code", json!("echo\0bad")),
        (
            "plans",
            json!([{"enabled":false,"kind":"cron","cron":"0 3 31 2 *"}]),
        ),
    ] {
        let mut invalid = body.clone();
        invalid["task"][key] = value;
        assert_eq!(
            call(&app, "/api/tasks", "POST", invalid, &cookie)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY,
            "{key}"
        );
    }
    body["timezone"] = json!("stale-host-zone");
    assert_eq!(
        call(&app, "/api/tasks", "POST", body, &cookie)
            .await
            .status(),
        StatusCode::CONFLICT
    );
    let tasks = response_json(call(&app, "/api/tasks", "GET", Value::Null, &cookie).await).await?;
    assert_eq!(tasks["tasks"], json!([]));
    Ok(())
}
