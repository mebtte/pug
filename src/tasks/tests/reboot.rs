use super::*;
use crate::reboot::request::Request;
use std::sync::atomic::{AtomicUsize, Ordering};

#[tokio::test]
async fn restored_reboot_deduplicates_triggers_and_records_outcomes_locally() -> anyhow::Result<()>
{
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let mut tasks = Tasks::new(db.pool(), &config::Tasks::default());
    tasks.reboot = || {
        Ok(Request::Mock(|| {
            REQUESTS.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }))
    };
    let plan = example().plans.pop().unwrap();
    let definition = Definition::reboot("例行重启".into(), vec![plan.clone(), plan]);
    let zone = system::local_timezone();
    let saved = tasks.save(&token, None, definition, &zone, None).await?;

    // Admit two simultaneous ticks with overlapping plans, then wait for
    // the detached systemd handoff before reading the final outcome.
    sqlx::query("UPDATE task SET saved_minute=0")
        .execute(db.pool())
        .await?;
    let now = system::unix_time() as i64;
    tokio::try_join!(tasks.tick_at(now), tasks.tick_at(now))?;
    drop(recovery::HANDOFF.write().await);
    // Both claims can expire together at a minute boundary.
    if system::unix_time() as i64 / 60 != now / 60 && tasks.history(None).await?.is_empty() {
        tasks.tick().await?;
        drop(recovery::HANDOFF.write().await);
    }
    let rows = tasks.history(None).await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].trigger, "scheduled");
    assert_eq!(rows[0].status, "success");
    assert_eq!(REQUESTS.load(Ordering::SeqCst), 1);
    let output = tasks.run(rows[0].id).await?.output;
    assert_eq!(output.as_deref(), Some("系统已受理重启请求"));
    let workers: i64 = sqlx::query_scalar("SELECT count(*) FROM history.task_worker")
        .fetch_one(db.pool())
        .await?;
    assert_eq!(workers, 0);

    tasks.reboot = || Err(crate::cli::lock::Busy.into());
    let skipped = tasks
        .manual(
            token.clone(),
            saved.id,
            saved.revision.clone(),
            Manual::Reboot("1".repeat(32)),
        )
        .await?;
    assert_eq!(skipped.status, "skipped");
    tasks.reboot = || Ok(Request::Mock(|| anyhow::bail!("rejected by systemd")));
    let failed = tasks
        .manual(
            token.clone(),
            saved.id,
            saved.revision.clone(),
            Manual::Reboot("2".repeat(32)),
        )
        .await?;
    assert_eq!(failed.status, "failed");
    db.close().await;

    let db = Accounts::open(&path, true).await?;
    let mut tasks = Tasks::new(db.pool(), &config::Tasks::default());
    tasks.reboot = || panic!("disarmed task dispatched");
    assert_eq!(tasks.history(Some(saved.id)).await?.len(), 3);
    assert_eq!(tasks.get(saved.id).await?.last.unwrap().id, failed.id);
    let outcomes = || {
        sqlx::query_as::<_, (String, String)>(
            "SELECT result,detail FROM history.audit_log WHERE category='tasks'
             AND actor='系统' AND action='提交重启请求' ORDER BY id",
        )
    };
    let audit = outcomes().fetch_all(db.pool()).await?;
    assert_eq!(audit.len(), 3);
    assert_eq!(audit[0].0, "success");
    assert!(audit[0].1.contains("定时运行") && audit[0].1.contains("系统已受理"));
    assert_eq!(audit[1].0, "failure");
    assert!(audit[1].1.contains("系统忙, 已跳过"));
    assert_eq!(audit[2].0, "failure");
    assert!(!audit[2].1.contains("rejected by systemd"));
    disarm(db.pool()).await?;
    assert!(tasks.get(saved.id).await?.next.is_empty());
    tasks.tick().await?;
    db.close().await;
    Accounts::prepare_backup(&path).await?;
    let target = dir.path().join("target.db");
    std::fs::copy(&path, &target)?;
    Accounts::restore(&target).await?;
    let other = Accounts::open(&target, true).await?;
    let restored = Tasks::new(other.pool(), &config::Tasks::default());
    let task = restored.get(saved.id).await?;
    assert_eq!(task.task.action, Some(Action::Reboot));
    assert!(task.task.plans.iter().all(|p| !p.enabled));
    assert!(task.last.is_none());
    assert!(restored.history(None).await?.is_empty());
    assert!(outcomes().fetch_all(other.pool()).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn restore_interrupted_reboot_retains_the_claim_without_replaying_it() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let tasks = Tasks::new(db.pool(), &config::Tasks::default());
    let definition = Definition::reboot("例行重启".into(), vec![]);
    let zone = system::local_timezone();
    let saved = tasks.save(&token, None, definition, &zone, None).await?;
    let key = "a".repeat(32);
    // Simulate shutdown between handing off the request and recording its result.
    let (claimed, launch) = tasks
        .claim(saved.id, &saved.revision, Trigger::Reboot(&token, &key))
        .await?
        .unwrap();
    assert!(launch);
    db.close().await;

    let db = Accounts::open(&path, true).await?;
    let mut tasks = Tasks::new(db.pool(), &config::Tasks::default());
    tasks.reboot = || Ok(Request::Mock(|| panic!("replayed interrupted reboot")));
    tasks.recover().await?;
    let retry = tasks
        .manual(token, saved.id, saved.revision, Manual::Reboot(key))
        .await?;
    assert_eq!(retry.id, claimed.id);
    assert_eq!(retry.status, "interrupted");
    assert_eq!(tasks.history(None).await?.len(), 1);
    Ok(())
}
