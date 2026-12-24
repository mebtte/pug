#[cfg(debug_assertions)]
mod simulation;

use super::*;

#[tokio::test]
async fn restore_network_reads_the_target_host_and_protects_operations() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let cookie = format!("pug_session={token}");
    let app = router(&Config::default(), db)?;
    for path in ["/api/network", "/api/network/wifi", "/api/network/history"] {
        assert_eq!(
            call(&app, path, "GET", Value::Null, "").await.status(),
            StatusCode::UNAUTHORIZED
        );
        let res = call(&app, path, "GET", Value::Null, &cookie).await;
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()["cache-control"], "no-store");
        let bytes = axum::body::to_bytes(res.into_body(), 1024 * 1024).await?;
        let data: Value = serde_json::from_slice(&bytes)?;
        match path {
            "/api/network" => {
                assert_eq!(data["timezone"], system::local_timezone());
                assert!(data["dns"].is_array());
                assert!(
                    data["interfaces"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|item| item["name"] != "lo"
                            && item["rxRate"].is_number()
                            && item["addresses"].is_array())
                );
            }
            "/api/network/wifi" => {
                for wifi in data.as_array().unwrap() {
                    assert_eq!(wifi["reconnect"]["minutes"], 60);
                    assert_eq!(wifi["reconnect"]["enabled"], false);
                    assert!(wifi.get("password").is_none());
                }
            }
            _ => assert_eq!(data, json!({"items":[],"names":[],"total":0})),
        }
    }
    for path in ["/api/network/wifi", "/api/network/wifi/scan"] {
        let body = json!({"name":"../../etc","action":"disconnect"});
        assert_eq!(
            call(&app, path, "POST", body.clone(), "").await.status(),
            StatusCode::UNAUTHORIZED
        );
        let req = Request::post(path)
            .header(header::COOKIE, &cookie)
            .body(Body::empty())?;
        assert_eq!(
            app.clone().oneshot(req).await?.status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            call(&app, path, "POST", body, &cookie).await.status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    // The request schema rejects attempts to switch off system auto-connect.
    for body in [
        json!({"name":"lo","action":"connect","security":"wpa","ssid":"lab",
               "password":"test-key","hidden":false,"autoConnect":false}),
        json!({"name":"lo","action":"autoConnect","id":"lab","enabled":false}),
        json!({"name":"lo","action":"enableAutoConnect","id":"lab","enabled":false}),
    ] {
        let response = call(&app, "/api/network/wifi", "POST", body, &cookie).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = axum::body::to_bytes(response.into_body(), 1024).await?;
        assert!(!String::from_utf8_lossy(&bytes).contains("test-key"));
    }
    for body in [
        json!({"name":"lo","action":"connect","security":"wpa","ssid":"lab","password":"short","hidden":false}),
        json!({"name":"lo","action":"reconnect","enabled":true,"minutes":0}),
        json!({"name":"lo","action":"reconnect","enabled":true,"minutes":61}),
    ] {
        let response = call(&app, "/api/network/wifi", "POST", body, &cookie).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = axum::body::to_bytes(response.into_body(), 1024).await?;
        let data: Value = serde_json::from_slice(&bytes)?;
        assert!(data["error"].is_string());
        assert!(!data.to_string().contains("short"));
    }
    Ok(())
}
