use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

fn preset() -> Value {
    json!({"timezone":system::local_timezone(),"task":{
        "name":"重启主机","action":"reboot",
        "plans":[{"kind":"daily","enabled":false,"cron":"0 4 * * *"}]
    }})
}

#[tokio::test]
async fn reboot_presets_are_fixed_actions_and_keep_their_type() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router_with_reboot(&Config::default(), db, || {
        Ok(crate::reboot::request::Request::Mock(|| {
            panic!("unexpected reboot")
        }))
    })?;
    let post = async |path: &str, body| call(&app, path, "POST", body, &cookie).await;
    for (field, value) in [
        ("action", json!("shutdown")),
        ("name", json!(" ")),
        ("code", json!("exit 0")),
        ("interpreter", json!("sh")),
        ("timeout", json!(1)),
        ("user", json!("root")),
        (
            "plans",
            json!([{"kind":"daily","enabled":false,"cron":"1 24 * * *"}]),
        ),
    ] {
        let mut invalid = preset();
        invalid["task"][field] = value;
        assert_eq!(
            post("/api/tasks", invalid).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let script = response_json(post("/api/tasks", task_body()).await).await?;
    let reboot = response_json(post("/api/tasks", preset()).await).await?;
    let list = response_json(call(&app, "/api/tasks", "GET", Value::Null, &cookie).await).await?;
    assert_eq!(list["tasks"][0], reboot);
    assert_eq!(reboot["action"], "reboot");
    assert_eq!(reboot["next"], json!([]));
    for field in ["code", "interpreter", "user", "timeout"] {
        assert!(reboot.get(field).is_none());
    }
    for (task, mut replacement, wrong_action) in
        [(&reboot, task_body(), "run"), (&script, preset(), "reboot")]
    {
        let path = format!("/api/tasks/{}", task["id"]);
        replacement["revision"] = task["revision"].clone();
        let result = call(&app, &path, "PUT", replacement, &cookie).await;
        assert_eq!(result.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let mut request = json!({"revision":task["revision"], "requestId":"a".repeat(32)});
        if wrong_action == "reboot" {
            request["confirm"] = json!(true);
        }
        assert_eq!(
            post(&format!("{path}/{wrong_action}"), request)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let rows =
        response_json(call(&app, "/api/tasks/runs", "GET", Value::Null, &cookie).await).await?;
    assert_eq!(rows, json!([]));
    Ok(())
}

#[tokio::test]
async fn reboot_requires_fresh_confirmation_and_retries_only_return_the_original_run() -> Result<()>
{
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router_with_reboot(&Config::default(), db, || {
        Ok(crate::reboot::request::Request::Mock(|| {
            REQUESTS.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }))
    })?;
    let write = async |path: &str, body| call(&app, path, "POST", body, &cookie).await;
    let saved = response_json(write("/api/tasks", preset()).await).await?;
    let path = format!("/api/tasks/{}", saved["id"]);
    let endpoint = format!("{path}/reboot");
    let key = "b".repeat(32);
    let mut request = json!({"revision":saved["revision"], "requestId":key, "confirm":true});
    let mut changed = preset();
    changed["revision"] = saved["revision"].clone();
    changed["task"]["name"] = json!("每晚重启");
    changed["task"]["plans"][0]["enabled"] = json!(true);
    let updated = response_json(call(&app, &path, "PUT", changed, &cookie).await).await?;
    assert_eq!(updated["next"].as_array().unwrap().len(), 3);
    assert_eq!(
        write(&endpoint, request.clone()).await.status(),
        StatusCode::CONFLICT
    );
    request["revision"] = updated["revision"].clone();
    for field in ["requestId", "confirm", "revision"] {
        let mut missing = request.clone();
        missing.as_object_mut().unwrap().remove(field);
        let status = if field == "revision" {
            StatusCode::PRECONDITION_REQUIRED
        } else {
            StatusCode::UNPROCESSABLE_ENTITY
        };
        assert_eq!(write(&endpoint, missing).await.status(), status);
    }
    for (field, value) in [
        ("requestId", json!("bad")),
        ("confirm", json!(false)),
        ("code", json!("echo")),
    ] {
        let mut invalid = request.clone();
        invalid[field] = value;
        assert_eq!(
            write(&endpoint, invalid).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(REQUESTS.load(Ordering::SeqCst), 0);
    let run = response_json(write(&endpoint, request.clone()).await).await?;
    assert_eq!(run["name"], "每晚重启");
    assert_eq!(run["status"], "success");
    assert_eq!(run["trigger"], "manual");
    assert_eq!(run["user"], "");
    assert!(run["exitCode"].is_null());
    let retry = response_json(write(&endpoint, request).await).await?;
    let query = format!("{path}/run?requestId={key}");
    let lookup = response_json(call(&app, &query, "GET", Value::Null, &cookie).await).await?;
    assert_eq!(lookup, retry);
    assert_eq!(lookup["id"], run["id"]);
    assert_eq!(REQUESTS.load(Ordering::SeqCst), 1);
    let deleted = write(
        &format!("{path}/delete"),
        json!({"revision":updated["revision"]}),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        call(&app, &query, "GET", Value::Null, &cookie)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    let log = logs::read(&app, &cookie, "?category=tasks&result=info").await?;
    assert_eq!(log["total"], 1);
    assert_eq!(log["records"][0]["action"], "手动触发重启");
    assert_eq!(log["records"][0]["actor"], name);
    assert!(!log.to_string().contains(&key));
    Ok(())
}
