mod account;
mod backup;
mod logs;
mod network;
mod reboot;
mod tasks;
mod updates;

use super::*;
use anyhow::Result;
use axum::{
    body::Body,
    http::{Request, header},
};
use tower::ServiceExt;

async fn call(router: &Router, path: &str, method: &str, body: Value, cookie: &str) -> Response {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::COOKIE, cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-pug-request", "1")
        .extension(axum::extract::ConnectInfo(
            "127.0.0.1:10000".parse::<SocketAddr>().unwrap(),
        ))
        .body(Body::from(body.to_string()))
        .unwrap();
    router.clone().oneshot(request).await.unwrap()
}

#[tokio::test]
async fn session_guards_settings_stream_and_updates() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let app = router(&Config::default(), db.clone())?;
    for path in [
        "/api/session",
        "/api/logs",
        "/api/system",
        "/api/status",
        "/api/update",
        "/api/update/status",
        "/api/reboot/history",
        "/api/tasks",
        "/api/tasks/1",
        "/api/tasks/runs",
        "/api/tasks/runs/1",
    ] {
        assert_eq!(
            call(&app, path, "GET", Value::Null, "").await.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let invalid = Request::post("/api/login").body(Body::empty())?;
    assert_eq!(
        app.clone().oneshot(invalid).await?.status(),
        StatusCode::FORBIDDEN
    );
    let credentials = json!({"username":username,"password":password});
    let login = call(&app, "/api/login", "POST", credentials, "").await;
    assert_eq!(login.status(), StatusCode::OK);
    let header = login.headers().get(header::SET_COOKIE).unwrap().to_str()?;
    assert!(header.contains("HttpOnly") && header.contains("SameSite=Strict"));
    let cookie = header.split(';').next().unwrap();
    #[cfg(not(pug_release))]
    {
        let version = call(&app, "/api/version", "GET", Value::Null, "").await;
        let body = axum::body::to_bytes(version.into_body(), 1024).await?;
        let info: Value = serde_json::from_slice(&body)?;
        assert_eq!(info["updatesEnabled"], false);
        assert_eq!(
            call(&app, "/api/update", "GET", Value::Null, cookie)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call(&app, "/api/session", "GET", Value::Null, cookie)
            .await
            .status(),
        StatusCode::OK
    );
    let stream = call(&app, "/api/status", "GET", Value::Null, cookie).await;
    assert_eq!(
        stream.headers().get("content-type").unwrap(),
        "text/event-stream"
    );
    assert_eq!(
        call(&app, "/api/logout", "POST", json!({}), cookie)
            .await
            .status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&app, "/api/session", "GET", Value::Null, cookie)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let bytes = axum::body::to_bytes(stream.into_body(), 4096).await?;
    assert!(String::from_utf8_lossy(&bytes).contains("event: expired"));
    Ok(())
}

#[tokio::test]
async fn restore_daily_traffic_requires_a_live_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let cookie = format!("pug_session={token}");
    let app = router(&Config::default(), db.clone())?;
    let path = "/api/status/traffic";
    assert_eq!(
        call(&app, path, "GET", Value::Null, "").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let response = call(&app, path, "GET", Value::Null, &cookie).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body = axum::body::to_bytes(response.into_body(), 16 * 1024).await?;
    let chart: Value = serde_json::from_slice(&body)?;
    chart["today"]
        .as_str()
        .unwrap()
        .parse::<jiff::civil::Date>()?;
    assert!(chart["daily"].as_array().unwrap().len() <= 90);
    db.logout(&token).await?;
    assert_eq!(
        call(&app, path, "GET", Value::Null, &cookie).await.status(),
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}

#[tokio::test]
async fn api_requests_renew_live_sessions_while_background_checks_preserve_expiry() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let mut cfg = Config::default();
    cfg.http.base_path = "/ops/pug".parse().unwrap();
    let cookie = format!(
        "{}={token}",
        session::cookie_name(cfg.http.base_path.as_str())
    );
    let app = router(&cfg, db.clone())?;

    // Move the deadline close to expiry without waiting for a real timeout.
    let start: i64 = sqlx::query_scalar(
        "UPDATE sessions.session SET expires = unixepoch() + 60 RETURNING unixepoch()",
    )
    .fetch_one(db.pool())
    .await?;
    for path in [
        "/ops/pug/api/session",
        "/ops/pug/api/logs",
        "/ops/pug/api/status",
        "/ops/pug/api/status/traffic",
        "/ops/pug/api/network",
        "/ops/pug/api/network/wifi",
        "/ops/pug/api/network/history",
        "/ops/pug/api/tasks",
        "/ops/pug/api/tasks/runs",
    ] {
        let response = call(&app, path, "GET", Value::Null, &cookie).await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let expires: i64 = sqlx::query_scalar("SELECT expires FROM sessions.session")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(expires, start + 60);

    // Omit the revision to exercise authentication and stop before system changes.
    let body = json!({"hostname":"local","timezone":"UTC"});
    let path = "/ops/pug/api/system";
    let response = call(&app, path, "PUT", body.clone(), &cookie).await;
    assert_eq!(response.status(), StatusCode::PRECONDITION_REQUIRED);
    let (expires, now): (i64, i64) =
        sqlx::query_as("SELECT expires, unixepoch() FROM sessions.session")
            .fetch_one(db.pool())
            .await?;
    assert!((start..=now).contains(&(expires - crate::auth::SESSION_SECONDS)));

    sqlx::query("UPDATE sessions.session SET expires = unixepoch()")
        .execute(db.pool())
        .await?;
    assert!(db.session(&token).await?.is_none());
    let expired = call(&app, path, "PUT", body, &cookie).await;
    assert_eq!(expired.status(), StatusCode::UNAUTHORIZED);
    assert!(db.session(&token).await?.is_none());
    Ok(())
}

#[cfg(with_ui)]
#[tokio::test]
async fn spa_and_api_routes_stay_separate() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let app = router(&Config::default(), db)?;
    for path in [
        "/",
        "/login",
        "/logs",
        "/network",
        "/tasks",
        "/settings",
        "/system",
    ] {
        let response = call(&app, path, "GET", Value::Null, "").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "text/html");
    }
    for path in ["/missing-page", "/api/invalid", "/assets/not-present.js"] {
        assert_eq!(
            call(&app, path, "GET", Value::Null, "").await.status(),
            StatusCode::NOT_FOUND
        );
    }
    Ok(())
}

#[tokio::test]
async fn clients_have_independent_sessions_and_shared_revocation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let web = Accounts::open(&path, true).await?;
    let (name, password) = web.initialize().await?.unwrap();
    let cli = Accounts::open(&path, false).await?;
    let app = router(&Config::default(), web.clone())?;

    let (a, b) = tokio::join!(
        web.login(&name, password.clone()),
        web.login(&name, password.clone())
    );
    let first = format!("pug_session={}", a?.unwrap());
    let second = format!("pug_session={}", b?.unwrap());
    assert_ne!(first, second);
    let logout = call(&app, "/api/logout", "POST", json!({}), &first).await;
    assert_eq!(logout.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        call(&app, "/api/session", "GET", Value::Null, &second)
            .await
            .status(),
        StatusCode::OK
    );

    // Require the current revision before overwriting system settings.
    let body = json!({"hostname":"local","timezone":"UTC"});
    assert_eq!(
        call(&app, "/api/system", "PUT", body, &second)
            .await
            .status(),
        StatusCode::PRECONDITION_REQUIRED
    );

    let third = format!("pug_session={}", web.login(&name, password).await?.unwrap());
    let (a, b) = tokio::join!(
        call(&app, "/api/status", "GET", Value::Null, &second),
        call(&app, "/api/status", "GET", Value::Null, &third)
    );
    cli.reset(Some("next-admin"), None).await?;
    for response in [a, b] {
        let bytes = axum::body::to_bytes(response.into_body(), 4096).await?;
        assert!(String::from_utf8_lossy(&bytes).contains("event: expired"));
    }
    Ok(())
}

#[tokio::test]
async fn subpath_scopes_the_panel_api_and_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let mut cfg = Config::default();
    cfg.http.base_path = "/ops/pug".parse().unwrap();
    let app = router(&cfg, db)?;
    let entry = call(&app, "/ops/pug?tab=1", "GET", Value::Null, "").await;
    assert_eq!(entry.status(), StatusCode::PERMANENT_REDIRECT);
    assert_eq!(entry.headers()["location"], "/ops/pug/?tab=1");
    for path in [
        "/",
        "/api/version",
        "/login",
        "/pug.svg",
        "/ops/pug2/api/version",
        "/ops/pug/api/unknown",
    ] {
        assert_eq!(
            call(&app, path, "GET", Value::Null, "").await.status(),
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    assert_eq!(
        call(&app, "/ops/pug/api/version", "GET", Value::Null, "")
            .await
            .status(),
        StatusCode::OK
    );
    #[cfg(with_ui)]
    {
        for path in [
            "/ops/pug/",
            "/ops/pug/tasks",
            "/ops/pug/network",
            "/ops/pug/settings",
            "/ops/pug/login",
            "/ops/pug/logs",
            "/ops/pug/system",
        ] {
            let response = call(&app, path, "GET", Value::Null, "").await;
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert!(
                response.headers()["content-security-policy"]
                    .to_str()?
                    .contains("base-uri 'self'")
            );
            let html = axum::body::to_bytes(response.into_body(), 8192).await?;
            assert!(std::str::from_utf8(&html)?.contains(r#"<base href="/ops/pug/" />"#));
        }
        assert_eq!(
            call(&app, "/ops/pug/pug.svg", "GET", Value::Null, "")
                .await
                .status(),
            StatusCode::OK
        );
    }
    let credentials = json!({"username":username,"password":password});
    let login = call(&app, "/ops/pug/api/login", "POST", credentials, "").await;
    let header = login.headers()[header::SET_COOKIE].to_str()?;
    assert!(header.contains("Path=/ops/pug/"));
    let token = header.split(';').next().unwrap();
    let cookies = format!("{token}; pug_session=parent");
    let stream = call(&app, "/ops/pug/api/status", "GET", Value::Null, &cookies).await;
    assert_eq!(stream.headers()["content-type"], "text/event-stream");
    let logout = call(&app, "/ops/pug/api/logout", "POST", json!({}), &cookies).await;
    let cleared = logout.headers()[header::SET_COOKIE].to_str()?;
    assert!(cleared.contains("Path=/ops/pug/") && cleared.contains("Max-Age=0"));
    assert_eq!(
        call(&app, "/ops/pug/api/session", "GET", Value::Null, &cookies)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}
