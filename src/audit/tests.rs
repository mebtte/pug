use super::*;
use crate::auth::Accounts;
use anyhow::Result;
use serde_json::to_value;

#[tokio::test]
async fn restore_audit_is_local_and_expires_at_ninety_days() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("original.db");
    let db = Accounts::open(&file, true).await?;
    db.initialize().await?;
    let now = crate::system::unix_time() as i64;
    let boundary = now - DAYS * DAY;
    for time in [boundary - 1, boundary, now] {
        sqlx::query(
            "INSERT INTO history.audit_log(time, category, result, action, detail, actor)
                     VALUES (?, 'system', 'info', '启动', 'host-only-event', '系统')",
        )
        .bind(time)
        .execute(db.pool())
        .await?;
    }
    let list = async |db: &Accounts| -> Result<_> {
        Ok(to_value(read(db.pool(), &Filter::default(), now).await?)?)
    };
    // The query cutoff applies before the next hourly cleanup runs.
    let page = list(&db).await?;
    assert_eq!(page["total"], 2);
    assert_eq!(page["records"][1]["time"], boundary);
    prune(db.pool(), now).await?;
    let times = || sqlx::query_scalar::<_, i64>("SELECT time FROM history.audit_log ORDER BY time");
    assert_eq!(times().fetch_all(db.pool()).await?, [boundary, now]);
    // Simulate an expired record left behind while the service was stopped.
    sqlx::query("UPDATE history.audit_log SET time=? WHERE time=?")
        .bind(boundary - 1)
        .bind(boundary)
        .execute(db.pool())
        .await?;
    db.close().await;
    Accounts::prepare_backup(&file).await?;
    let copy = dir.path().join("restored.db");
    std::fs::copy(&file, &copy)?;
    assert!(
        !std::fs::read(&copy)?
            .windows(b"host-only-event".len())
            .any(|b| b == b"host-only-event")
    );
    for _ in 0..2 {
        Accounts::restore(&file).await?;
        let reopened = Accounts::open(&file, true).await?;
        assert_eq!(times().fetch_all(reopened.pool()).await?, [now]);
        assert_eq!(
            list(&reopened).await?["records"][0]["detail"],
            "host-only-event"
        );
        reopened.close().await;
    }
    Accounts::restore(&copy).await?;
    let fresh = Accounts::open(&copy, true).await?;
    assert_eq!(list(&fresh).await?["total"], 0);
    Ok(())
}
