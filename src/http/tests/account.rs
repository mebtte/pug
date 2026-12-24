use super::*;

async fn login(app: &Router, username: &str, password: &str) -> Result<String> {
    let body = json!({"username": username, "password": password});
    let response = call(app, "/api/login", "POST", body, "").await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response.headers()[header::SET_COOKIE].to_str()?;
    Ok(cookie.split(';').next().unwrap().to_owned())
}

#[tokio::test]
async fn rejected_changes_preserve_credentials_and_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let app = router(&Config::default(), db)?;
    let cookie = login(&app, &username, &password).await?;
    let change = json!({"currentPassword": password, "username": "next-admin"});
    let anonymous = call(&app, "/api/account", "PUT", change, "").await;
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

    let wrong = json!({"currentPassword": "wrong-password", "username": "next-admin"});
    let denied = call(&app, "/api/account", "PUT", wrong, &cookie).await;
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    for body in [
        json!({"username": "next-admin"}),
        json!({"currentPassword": password}),
        json!({"currentPassword": password, "username": username}),
        json!({"currentPassword": password, "username": "bad name"}),
        json!({"currentPassword": password, "username": "next-admin", "newPassword": password}),
        json!({"currentPassword": password, "username": "next-admin", "newPassword": "short"}),
        json!({"currentPassword": password, "newPassword": "密".repeat(342)}),
    ] {
        let response = call(&app, "/api/account", "PUT", body, &cookie).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(!response.headers().contains_key(header::SET_COOKIE));
    }
    let session = call(&app, "/api/session", "GET", Value::Null, &cookie).await;
    assert_eq!(session.status(), StatusCode::OK);
    login(&app, &username, &password).await?;
    Ok(())
}

#[tokio::test]
async fn account_changes_replace_credentials_and_revoke_all_sessions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let app = router(&Config::default(), db)?;
    let mut cookie = login(&app, &username, &password).await?;

    // Each login uses the values retained or replaced by the previous change.
    let (mut current_name, mut current_password) = (username.as_str(), password.as_str());
    for (mut body, next_name, next_password) in [
        (
            json!({"username": "new-admin"}),
            "new-admin",
            password.as_str(),
        ),
        (
            json!({"newPassword": "password-two"}),
            "new-admin",
            "password-two",
        ),
        (
            json!({"username": "final-admin", "newPassword": "password-three"}),
            "final-admin",
            "password-three",
        ),
    ] {
        let other = login(&app, current_name, current_password).await?;
        body["currentPassword"] = json!(current_password);
        let response = call(&app, "/api/account", "PUT", body, &cookie).await;
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let cleared = response.headers()[header::SET_COOKIE].to_str()?;
        assert!(cleared.starts_with("pug_session=") && cleared.contains("Max-Age=0"));
        for old in [&cookie, &other] {
            let session = call(&app, "/api/session", "GET", Value::Null, old).await;
            assert_eq!(session.status(), StatusCode::UNAUTHORIZED);
        }
        let previous = json!({"username": current_name, "password": current_password});
        let rejected = call(&app, "/api/login", "POST", previous, "").await;
        assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);
        cookie = login(&app, next_name, next_password).await?;
        (current_name, current_password) = (next_name, next_password);
    }
    let log = logs::read(&app, &cookie, "?category=auth").await?;
    assert!(
        log["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["actor"] == username
                && row["action"] == "修改用户名"
                && row["result"] == "success")
    );
    assert!(
        log["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["actor"] == "new-admin" && row["action"] == "修改密码")
    );
    for secret in [&password, "password-two", "password-three"] {
        assert!(!log.to_string().contains(secret));
    }
    Ok(())
}
