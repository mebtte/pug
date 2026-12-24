use super::*;
use std::{fs, os::unix::fs::symlink};

#[tokio::test]
async fn backup_directory_picker_requires_login_and_only_lists_directories() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().canonicalize()?;
    let db = Accounts::open(&path.join("test.db"), true).await?;
    let (user, password) = db.initialize().await?.unwrap();
    let cookie = format!("pug_session={}", db.login(&user, password).await?.unwrap());
    let app = router(&Config::default(), db)?;
    const API: &str = "/api/tasks/backup-directories";
    let request = json!({"path":path});
    assert_eq!(
        call(&app, API, "POST", request.clone(), "").await.status(),
        StatusCode::UNAUTHORIZED
    );
    for invalid in ["/opt/pug", "/var/lib/pug", "/proc", "../"] {
        let response = call(&app, API, "POST", json!({"path":invalid}), &cookie).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
    for name in ["b", "a", "备份 目录", ".hidden"] {
        fs::create_dir(path.join(name))?;
    }
    symlink("/", path.join("root"))?;
    let read = async || -> Result<Value> {
        let response = call(&app, API, "POST", request.clone(), &cookie).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 65536).await?;
        Ok(serde_json::from_slice(&bytes)?)
    };
    assert_eq!(
        read().await?,
        json!({"path":path,"directories":["a","b","备份 目录"],"selectable":true,"truncated":false})
    );
    for index in 0..200 {
        fs::create_dir(path.join(index.to_string()))?;
    }
    let listing = read().await?;
    assert_eq!(listing["truncated"], true);
    assert_eq!(listing["directories"].as_array().unwrap().len(), 200);
    Ok(())
}
