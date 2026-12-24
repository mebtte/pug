use super::*;

const WIFI: &str = "/api/network/wifi";
const SCAN: &str = "/api/network/wifi/scan";
const HISTORY: &str = "/api/network/history";
const SIM1_HISTORY: &str = "/api/network/history?page=1&name=sim1";

async fn preview(db: &Accounts, file: &std::path::Path) -> Result<Router> {
    let network = crate::network::Network::simulated(file, db.pool()).await?;
    router_with_network(
        &Config::default(),
        db.clone(),
        crate::reboot::request::now,
        network,
    )
}

async fn response_json(response: Response) -> Result<Value> {
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024).await?;
    Ok(serde_json::from_slice(&bytes)?)
}

async fn read(app: &Router, cookie: &str, path: &str) -> Result<Value> {
    response_json(call(app, path, "GET", Value::Null, cookie).await).await
}

fn rows(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().unwrap().iter()
}

#[tokio::test]
async fn restore_simulated_wifi_keeps_local_profiles_policy_and_history_isolated() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("wifi.db");
    let db = Accounts::open(&dir.path().join("test.db"), true).await?;
    let (username, password) = db.initialize().await?.unwrap();
    let app = preview(&db, &file).await?;
    let drop_link = json!({"name":"sim0","action":"dropLink"});
    let denied = call(&app, WIFI, "POST", drop_link.clone(), "").await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    let credentials = json!({"username":username,"password":password});
    let login = call(&app, "/api/login", "POST", credentials, "").await;
    assert_eq!(login.status(), StatusCode::OK);
    let header = login.headers()[header::SET_COOKIE].to_str()?;
    let cookie = header.split(';').next().unwrap();

    let info = read(&app, cookie, "/api/network").await?;
    let card = rows(&info["interfaces"])
        .find(|i| i["name"] == "sim0")
        .unwrap();
    assert_eq!(card["kind"], "wifi");
    assert_eq!(card["connected"], true);
    let initial = read(&app, cookie, WIFI).await?;
    assert_eq!(initial[0]["simulated"], true);
    assert_eq!(initial[1]["backend"], "netplan");
    let scan = call(&app, SCAN, "POST", json!({"name":"sim0"}), cookie).await;
    let points = response_json(scan).await?;
    assert!(rows(&points).any(|p| p["ssid"] == "Pug-Lab" && p["security"] == "sae"));

    let connect = |pass: &str| {
        json!({"name":"sim0","action":"connect","ssid":"Pug-Lab",
            "security":"sae","password":pass,"hidden":false})
    };
    let failure = call(&app, WIFI, "POST", connect("bad-password"), cookie).await;
    assert_eq!(failure.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(read(&app, cookie, WIFI).await?, initial);
    let forgotten = rows(&initial[0]["saved"])
        .find(|p| p["ssid"] == "Pug-Office")
        .unwrap();
    for body in [
        connect("pug-wifi"),
        json!({"name":"sim1","action":"activate","id":initial[1]["saved"][0]["id"]}),
        json!({"name":"sim0","action":"forget","id":forgotten["id"]}),
        json!({"name":"sim0","action":"reconnect","enabled":true,"minutes":3}),
        drop_link.clone(),
    ] {
        let changed = call(&app, WIFI, "POST", body, cookie).await;
        assert_eq!(changed.status(), StatusCode::NO_CONTENT);
    }
    let cards = read(&app, cookie, WIFI).await?;
    let history = read(&app, cookie, HISTORY).await?;
    assert!(cards[0]["current"].is_null());
    assert_eq!(cards[0]["reconnect"]["enabled"], true);
    assert_eq!(cards[0]["reconnect"]["minutes"], 3);
    assert_eq!(cards[0]["reconnect"]["paused"], false);
    let saved = &cards[0]["saved"];
    assert!(rows(saved).any(|p| p["ssid"] == "Pug-Lab" && p["autoConnect"] == true));
    assert!(rows(saved).all(|p| p["id"] != forgotten["id"]));
    assert_eq!(history["items"][0]["reason"], "模拟掉线");
    assert!(rows(&history["items"]).any(|e| e["event"] == "failed"));
    // The dialog filters rows while retaining both adapters in the selector.
    let filtered = read(&app, cookie, SIM1_HISTORY).await?;
    assert_eq!(filtered["names"], json!(["sim0", "sim1"]));
    assert_eq!(filtered["total"], 1);
    assert_eq!(rows(&filtered["items"]).count(), 1);
    assert_eq!(filtered["items"][0]["name"], "sim1");
    assert_eq!(filtered["items"][0]["ssid"], "Pug-Guest");
    // Only mutations appear in the panel's log. Resolve a forgotten
    // profile's original SSID while credentials and opaque IDs stay private.
    let audit = read(&app, cookie, "/api/logs?category=network").await?;
    assert_eq!(info["timezone"], audit["timezone"]);
    let logs = &audit["records"];
    assert_eq!(audit["total"], 6);
    assert!(rows(logs).all(|row| row["actor"] == username && row["ip"] == "127.0.0.1"));
    assert_eq!(logs[5]["result"], "failure");
    assert!(logs[5]["detail"].as_str().unwrap().contains("Pug-Lab"));
    assert_eq!(logs[4]["result"], "success");
    assert_eq!(logs[3]["detail"], "网卡 sim1, 网络 Pug-Guest");
    assert_eq!(logs[2]["detail"], "网卡 sim0, 网络 Pug-Office");
    assert_eq!(logs[1]["detail"], "网卡 sim0, 检查间隔 3 分钟");
    assert!(!logs.to_string().contains(forgotten["id"].as_str().unwrap()));
    drop(app);

    // Reuse the authenticated session across a restart and distinct device stores.
    let restarted = preview(&db, &file).await?;
    assert_eq!(read(&restarted, cookie, WIFI).await?, cards);
    assert_eq!(read(&restarted, cookie, HISTORY).await?, history);
    assert_eq!(read(&restarted, cookie, SIM1_HISTORY).await?, filtered);
    let contents = std::fs::read(&file)?;
    for secret in ["bad-password", "pug-wifi"] {
        assert!(!logs.to_string().contains(secret));
        let found = contents
            .windows(secret.len())
            .any(|w| w == secret.as_bytes());
        assert!(!found);
    }
    let fresh = preview(&db, &dir.path().join("fresh.db")).await?;
    let defaults = read(&fresh, cookie, WIFI).await?;
    assert_eq!(defaults[0]["reconnect"]["enabled"], false);
    assert_eq!(defaults[0]["reconnect"]["minutes"], 60);
    let host = router(&Config::default(), db)?;
    for other in [&fresh, &host] {
        assert_eq!(read(other, cookie, HISTORY).await?["total"], 0);
        assert_eq!(
            read(other, cookie, SIM1_HISTORY).await?,
            json!({"total":0, "names":[], "items":[]})
        );
    }
    let denied = call(&host, WIFI, "POST", drop_link, cookie).await;
    assert_eq!(denied.status(), StatusCode::UNPROCESSABLE_ENTITY);
    Ok(())
}
