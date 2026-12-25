use super::*;

#[tokio::test]
async fn restore_web_upgrade_requires_a_live_session_and_an_explicit_same_origin_request()
-> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let mut cfg = Config::default();
    cfg.http.base_path = "/panel/".parse().unwrap();
    let app = router(&cfg, db.clone())?;
    let cookie = format!(
        "{}={token}",
        session::cookie_name(cfg.http.base_path.as_str())
    );
    let path = "/panel/api/update";
    let status = "/panel/api/update/status";
    let request = json!({"id":"a".repeat(32), "version":"1.2.3", "confirm":true});

    for cross_site in [false, true] {
        let mut post = Request::post(path)
            .header(header::COOKIE, &cookie)
            .header(header::CONTENT_TYPE, "application/json");
        if cross_site {
            post = post
                .header("x-pug-request", "1")
                .header("sec-fetch-site", "cross-site");
        }
        let response = app
            .clone()
            .oneshot(post.body(Body::from(request.to_string()))?)
            .await?;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    for body in [
        json!({}),
        json!({"id":"a".repeat(32), "version":"1.2.3"}),
        json!({"id":"a".repeat(32), "version":"1.2.3", "confirm":true, "url":"other"}),
    ] {
        assert_eq!(
            call(&app, path, "POST", body, &cookie).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    // Background progress polling must not extend the authentication deadline.
    let expires: i64 = sqlx::query_scalar(
        "UPDATE sessions.session SET expires = unixepoch() + 60 RETURNING expires",
    )
    .fetch_one(db.pool())
    .await?;
    let response = call(&app, status, "GET", Value::Null, &cookie).await;
    assert_eq!(response.headers()["cache-control"], "no-store");
    let after: i64 = sqlx::query_scalar("SELECT expires FROM sessions.session")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(after, expires);
    #[cfg(not(pug_release))]
    {
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            call(&app, path, "POST", request.clone(), &cookie)
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    db.logout(&token).await?;
    assert_eq!(
        call(&app, status, "GET", Value::Null, &cookie)
            .await
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&app, path, "POST", request, &cookie).await.status(),
        StatusCode::UNAUTHORIZED
    );
    Ok(())
}
