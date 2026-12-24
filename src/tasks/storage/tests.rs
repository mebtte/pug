use crate::auth::Accounts;
use anyhow::Result;

#[tokio::test]
async fn restore_prunes_completed_runs_strictly_older_than_ninety_days() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = Accounts::open(&tmp.path().join("pug.db"), true).await?;
    let now = crate::system::unix_time() as i64;
    // Pin the cleanup clock so the exact cutoff cannot move during this test.
    sqlx::query(
        "INSERT INTO history.task_run(task_id,task_key,name,user,revision,trigger,started_at,status)
         VALUES(1,'a','report','pug-task','v1','manual',?1-1,'failed'),
               (1,'a','report','pug-task','v1','manual',?1,'skipped'),
               (1,'a','report','pug-task','v1','manual',?1-1,'running')",
    )
    .bind(now - 90 * 86_400)
    .execute(db.pool())
    .await?;
    super::prune(db.pool(), now).await?;
    let statuses =
        || sqlx::query_scalar::<_, String>("SELECT status FROM history.task_run ORDER BY id");
    assert_eq!(
        statuses().fetch_all(db.pool()).await?,
        ["skipped", "running"]
    );
    super::prune(db.pool(), now + 1).await?;
    assert_eq!(statuses().fetch_all(db.pool()).await?, ["running"]);
    Ok(())
}

#[tokio::test]
async fn restore_preserves_run_actions_and_audits_each_result_once() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    // Presets share an empty execution user. Their recorded action identifies the result.
    sqlx::query(
        "INSERT INTO history.task_run(task_id,task_key,name,user,action,revision,trigger,started_at,status)
         VALUES(1,'a','script','pug-task',NULL,'v1','manual',unixepoch(),'running'),
               (2,'b','host','','reboot','v2','manual',unixepoch(),'running'),
               (3,'c','archive','','backup','v3','manual',unixepoch(),'running');",
    )
    .execute(db.pool())
    .await?;
    db.close().await;
    for _ in 0..2 {
        let db = Accounts::open(&file, true).await?;
        let actions: Vec<Option<String>> =
            sqlx::query_scalar("SELECT action FROM history.task_run ORDER BY id")
                .fetch_all(db.pool())
                .await?;
        assert_eq!(
            actions,
            [None, Some("reboot".into()), Some("backup".into())]
        );
        sqlx::query("UPDATE history.task_run SET status='success' WHERE status='running'")
            .execute(db.pool())
            .await?;
        let audit: Vec<String> = sqlx::query_scalar(
            "SELECT action FROM history.audit_log WHERE category='tasks' ORDER BY action",
        )
        .fetch_all(db.pool())
        .await?;
        assert_eq!(audit, ["备份 Pug", "执行脚本", "提交重启请求"]);
        db.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn restore_attaches_the_same_local_history_to_every_connection() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let file = tmp.path().join("pug.db");
    let db = Accounts::open(&file, true).await?;
    db.initialize().await?;
    sqlx::query(
        "INSERT INTO history.task_run
         (task_id,task_key,name,user,revision,trigger,started_at,status,exit_code,output,request_id)
         VALUES(1,'local','report','pug-task','r1','manual',unixepoch(),'success',0,'local output','request')",
    )
    .execute(db.pool())
    .await?;
    db.close().await;

    Accounts::restore(&file).await?;
    let db = Accounts::open(&file, true).await?;
    // Hold the entire pool so connection reuse cannot mask a missing ATTACH.
    let mut connections = Vec::new();
    for _ in 0..4 {
        let mut conn = db.pool().acquire().await?;
        let saved: (String, String) =
            sqlx::query_as("SELECT request_id,output FROM history.task_run")
                .fetch_one(&mut *conn)
                .await?;
        assert_eq!(saved, ("request".into(), "local output".into()));
        connections.push(conn);
    }
    drop(connections);
    db.close().await;
    Ok(())
}
