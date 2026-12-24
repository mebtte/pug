use super::*;

#[tokio::test]
async fn restore_power_history_reads_the_target_host_with_a_new_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.db");
    let target = dir.path().join("target.db");
    let db = Accounts::open(&source, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let old = format!(
        "pug_session={}",
        db.login(&name, password.clone()).await?.unwrap()
    );
    db.close().await;
    Accounts::prepare_backup(&source).await?;
    std::fs::copy(source, &target)?;
    Accounts::restore(&target).await?;

    let db = Accounts::open(&target, true).await?;
    let app = router(&Config::default(), db.clone())?;
    let path = "/api/reboot/history";
    let stale = call(&app, path, "GET", Value::Null, &old).await;
    assert_eq!(stale.status(), StatusCode::UNAUTHORIZED);
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    // Power events come from the destination OS even with a fresh local log database.
    let expected = crate::reboot::history::read().await;
    let before = system::unix_time();
    let uptime = sysinfo::System::uptime().ok();
    let response = call(&app, path, "GET", Value::Null, &cookie).await;
    // Sandboxed macOS previews can deny access to the kernel boot time.
    #[cfg(target_os = "macos")]
    if sysinfo::System::boot_time().is_err() {
        assert!(expected.is_err());
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        return Ok(());
    }
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let bytes = axum::body::to_bytes(response.into_body(), 8192).await?;
    let data: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(data["records"], json!(expected?));
    assert_eq!(data["timezone"], system::local_timezone());
    assert!((before..=system::unix_time()).contains(&data["time"].as_u64().unwrap()));
    if let Some(start) = uptime {
        assert!((start..=sysinfo::System::uptime()?).contains(&data["uptime"].as_u64().unwrap()));
    } else {
        assert!(data["uptime"].is_null());
    }
    Ok(())
}

#[tokio::test]
async fn immediate_reboot_requires_authenticated_same_origin_post_and_confirmation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let cookie = format!("pug_session={token}");
    // Exercise the complete HTTP stack with a stand-in for the host reboot.
    let app = router_with_reboot(&Config::default(), db.clone(), || {
        panic!("rejected request reached the reboot operation")
    })?;
    let path = "/api/reboot/now";
    let confirmed = json!({"confirm":true});
    let anonymous = call(&app, path, "POST", confirmed.clone(), "").await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let invalid = Request::post(path)
        .header(header::COOKIE, &cookie)
        .body(Body::empty())?;
    assert_eq!(
        app.clone().oneshot(invalid).await?.status(),
        StatusCode::FORBIDDEN
    );
    let cross_site = Request::post(path)
        .header(header::COOKIE, &cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-pug-request", "1")
        .header("sec-fetch-site", "cross-site")
        .body(Body::from(confirmed.to_string()))?;
    assert_eq!(
        app.clone().oneshot(cross_site).await?.status(),
        StatusCode::FORBIDDEN
    );
    let get = call(&app, path, "GET", Value::Null, &cookie).await;
    assert_eq!(get.status(), StatusCode::METHOD_NOT_ALLOWED);
    for body in [
        json!({}),
        json!({"confirm":false}),
        json!({"confirm":"true"}),
        json!({"confirm":true,"plans":[]}),
    ] {
        let response = call(&app, path, "POST", body, &cookie).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    let app = router_with_reboot(&Config::default(), db.clone(), || {
        Ok(crate::reboot::request::Request::Mock(|| Ok(())))
    })?;
    let response = call(&app, path, "POST", confirmed.clone(), &cookie).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let busy = router_with_reboot(&Config::default(), db.clone(), || {
        Err(crate::cli::lock::Busy.into())
    })?;
    let response = call(&busy, path, "POST", confirmed.clone(), &cookie).await;
    assert_eq!(response.status(), StatusCode::LOCKED);
    let unavailable = router_with_reboot(&Config::default(), db, || {
        anyhow::bail!("simulated failure")
    })?;
    let response = call(&unavailable, path, "POST", confirmed, &cookie).await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let log = logs::read(&app, &cookie, "?category=system").await?;
    let records = log["records"].as_array().unwrap();
    assert_eq!(records.len(), 4);
    assert_eq!(records[0]["result"], "failure");
    assert!(records[1]["detail"].as_str().unwrap().contains("系统忙"));
    assert_eq!(records[2]["result"], "success");
    assert_eq!(records[3]["action"], "请求立即重启");
    assert!(
        records
            .iter()
            .all(|r| r["actor"] == name && r["ip"] == "127.0.0.1")
    );
    assert!(!log.to_string().contains("simulated failure"));
    Ok(())
}
