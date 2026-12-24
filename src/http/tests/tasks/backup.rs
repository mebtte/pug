use super::*;

#[tokio::test]
async fn backup_presets_accept_a_directory_and_keep_execution_fixed() -> Result<()> {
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
    let folder = dir.path().canonicalize()?.join("备份 目录");
    std::fs::create_dir(&folder)?;
    let directory = format!("{}/", folder.display());
    let preset = json!({"timezone":system::local_timezone(),"task":{
        "name":"备份 Pug","action":"backup","directory":directory,"plans":[]
    }});
    for (field, value) in [
        ("directory", json!("")),
        ("directory", json!("relative")),
        ("directory", json!("/opt/pug/data")),
        ("directory", json!(folder.join("missing"))),
        ("filename", json!("../target.tar.gz")),
        ("filename", json!("sub/file")),
        ("filename", json!("sub\\file")),
        ("filename", json!("bad\nname")),
        ("filename", json!(" leading")),
        ("filename", json!("trailing ")),
        ("filename", json!(".")),
        ("filename", json!("..")),
        ("filename", json!(".tar.gz")),
        ("filename", json!("备".repeat(83))),
        ("action", json!("reboot")),
        ("code", json!("exit 0")),
        ("interpreter", json!("sh")),
        ("timeout", json!(1)),
        ("user", json!("root")),
    ] {
        let mut invalid = preset.clone();
        invalid["task"][field] = value;
        assert_eq!(
            post("/api/tasks", invalid).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let mut script = task_body();
    script["task"]["directory"] = json!(directory);
    assert_eq!(
        post("/api/tasks", script).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );

    let saved = response_json(post("/api/tasks", preset).await).await?;
    let list = response_json(call(&app, "/api/tasks", "GET", Value::Null, &cookie).await).await?;
    assert_eq!(list["tasks"], json!([saved]));
    assert_eq!(saved["action"], "backup");
    assert_eq!(saved["directory"], directory);
    for field in ["code", "interpreter", "user", "timeout", "filename"] {
        assert!(saved.get(field).is_none());
    }
    let path = format!("/api/tasks/{}", saved["id"]);
    let mut replacement = task_body();
    replacement["revision"] = saved["revision"].clone();
    assert_eq!(
        call(&app, &path, "PUT", replacement, &cookie)
            .await
            .status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    for (endpoint, field, value) in [
        ("reboot", "confirm", json!(true)),
        ("run", "directory", json!("/")),
        ("run", "filename", json!("override.tar.gz")),
    ] {
        let mut request = json!({"revision":saved["revision"],"requestId":"a".repeat(32)});
        request[field] = value;
        assert_eq!(
            post(&format!("{path}/{endpoint}"), request).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    let rows =
        response_json(call(&app, "/api/tasks/runs", "GET", Value::Null, &cookie).await).await?;
    assert_eq!(rows, json!([]));
    Ok(())
}

#[tokio::test]
async fn backup_filename_normalizes_retries_and_can_return_to_automatic_naming() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db)?;
    let post = async |body| call(&app, "/api/tasks", "POST", body, &cookie).await;
    let zone = system::local_timezone();
    for mut body in [
        task_body(),
        json!({"timezone":zone, "task":{"name":"重启", "action":"reboot"}}),
    ] {
        body["task"]["filename"] = json!("backup.tar.gz");
        assert_eq!(post(body).await.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let mut body = json!({"timezone":zone,"requestId":"a".repeat(32),"task":{
        "name":"每晚备份", "action":"backup", "directory":dir.path().canonicalize()?,
        "filename":"系统 备份", "plans":[]
    }});
    let saved = response_json(post(body.clone()).await).await?;
    assert_eq!(saved["filename"], "系统 备份.tar.gz");
    body["task"]["filename"] = saved["filename"].clone();
    assert_eq!(response_json(post(body.clone()).await).await?, saved);
    body["task"]["filename"] = json!("other");
    assert_eq!(post(body.clone()).await.status(), StatusCode::CONFLICT);
    let path = format!("/api/tasks/{}", saved["id"]);
    body.as_object_mut().unwrap().remove("requestId");
    body["revision"] = saved["revision"].clone();
    body["task"]["filename"] = json!("晚间 副本");
    let edited = response_json(call(&app, &path, "PUT", body.clone(), &cookie).await).await?;
    assert_eq!(edited["filename"], "晚间 副本.tar.gz");
    let list = response_json(call(&app, "/api/tasks", "GET", Value::Null, &cookie).await).await?;
    assert_eq!(list["tasks"], json!([edited]));
    body["revision"] = edited["revision"].clone();
    body["task"]["filename"] = json!("");
    let automatic = response_json(call(&app, &path, "PUT", body, &cookie).await).await?;
    assert!(automatic.get("filename").is_none());
    Ok(())
}
