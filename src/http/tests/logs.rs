use super::*;
use crate::audit::{Actor, Category, Outcome};

pub(super) async fn read(app: &Router, cookie: &str, query: &str) -> Result<Value> {
    let response = call(
        app,
        &format!("/api/logs{query}"),
        "GET",
        Value::Null,
        cookie,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let data = axum::body::to_bytes(response.into_body(), 128 * 1024).await?;
    Ok(serde_json::from_slice(&data)?)
}

#[tokio::test]
async fn restore_logs_validate_and_filter_before_pagination() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&name, password).await?.unwrap());
    let app = router(&Config::default(), db.clone())?;
    for query in [
        "days=91",
        "days=-1",
        "page=0",
        "page=-1",
        "category=bogus",
        "result=x",
        "q=%00",
        &format!("q={}", "a".repeat(101)),
    ] {
        assert_eq!(
            call(
                &app,
                &format!("/api/logs?{query}"),
                "GET",
                Value::Null,
                &cookie
            )
            .await
            .status(),
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(read(&app, &cookie, "").await?["total"], 0);
    let source = Actor {
        name: "BuildAgent".into(),
        ip: Some("2001:db8::42".parse()?),
    };
    source
        .record(
            db.pool(),
            Category::Tasks,
            Outcome::Failure,
            "执行脚本",
            "job_50%",
        )
        .await;
    sqlx::query("UPDATE history.audit_log SET time=unixepoch()-2*86400")
        .execute(db.pool())
        .await?;
    // Exercise the secondary ordering for many events within a single second.
    sqlx::query(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<23)
                 INSERT INTO history.audit_log(time,category,result,action,detail,actor)
                 SELECT unixepoch(),'network','info','断开连接',n,'系统' FROM seq",
    )
    .execute(db.pool())
    .await?;
    let first = read(&app, &cookie, "").await?;
    let second = read(&app, &cookie, "?page=2").await?;
    assert_eq!(first["timezone"], system::local_timezone());
    assert_eq!(first["pageSize"], 20);
    assert_eq!(first["total"], 24);
    assert_eq!(first["records"][0]["detail"], "23");
    assert_eq!(first["records"][19]["detail"], "4");
    assert_eq!(second["records"][0]["detail"], "3");
    assert_eq!(second["records"].as_array().unwrap().len(), 4);
    for query in [
        "?q=2001%3Adb8%3A%3A42",
        "?q=buildagent",
        "?q=%25",
        "?q=_",
        "?category=tasks&result=failure&days=7",
    ] {
        let page = read(&app, &cookie, query).await?;
        assert_eq!(page["total"], 1, "{query}");
        assert_eq!(page["records"][0]["detail"], "job_50%");
    }
    for query in [
        "?q=job&days=1",
        "?category=network&result=failure",
        "?result=success",
    ] {
        assert_eq!(read(&app, &cookie, query).await?["total"], 0);
    }
    Ok(())
}

#[tokio::test]
async fn restore_auth_events_use_verified_actors_and_trusted_client_addresses() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (user, password) = db.initialize().await?.unwrap();
    let mut config = Config::default();
    config.http.trusted_proxies.push("127.0.0.1".into());
    let app = router(&config, db.clone())?;
    let login = Request::post("/api/login")
        .header("content-type", "application/json")
        .header("x-pug-request", "1")
        .header("x-forwarded-for", "203.0.113.1, 192.0.2.2")
        .extension(axum::extract::ConnectInfo(
            "127.0.0.1:42".parse::<SocketAddr>()?,
        ))
        .body(Body::from(
            json!({"username":user,"password":password}).to_string(),
        ))?;
    let login = app.clone().oneshot(login).await?;
    let cookie = login.headers()[header::SET_COOKIE]
        .to_str()?
        .split(';')
        .next()
        .unwrap();
    let token = cookie.split_once('=').unwrap().1;
    let failed = json!({"username":"unverified input", "password":"never-display"});
    for n in 1..=12 {
        let response = call(&app, "/api/login", "POST", failed.clone(), "").await;
        assert_eq!(
            response.status(),
            if n <= 10 {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::TOO_MANY_REQUESTS
            }
        );
    }
    let page = read(&app, cookie, "?category=auth").await?;
    assert_eq!(page["total"], 12);
    let rows = &page["records"];
    assert_eq!(rows[0]["action"], "触发登录限制");
    assert_eq!(rows[1]["result"], "failure");
    assert_eq!(rows[11]["action"], "登录");
    assert_eq!(rows[11]["actor"], user);
    assert_eq!(rows[11]["ip"], "192.0.2.2");
    for sensitive in [
        token,
        &password,
        "never-display",
        "unverified input",
        "203.0.113.1",
    ] {
        assert!(!page.to_string().contains(sensitive));
    }
    for _ in 0..2 {
        assert_eq!(
            call(&app, "/api/logout", "POST", json!({}), cookie)
                .await
                .status(),
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(
        call(&app, "/api/logs", "GET", Value::Null, cookie)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let events: Vec<String> =
        sqlx::query_scalar("SELECT actor FROM history.audit_log WHERE action='退出登录'")
            .fetch_all(db.pool())
            .await?;
    assert_eq!(events, [user]);
    Ok(())
}
