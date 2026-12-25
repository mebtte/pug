//! Write a short command outcome to this host's existing audit log.
use std::{path::Path, time::Duration};

use anyhow::Result;
use sqlx::{Connection, SqliteConnection, sqlite::SqliteConnectOptions};

use super::{Command, install};
use crate::{
    VERSION,
    audit::{Actor, Category, Outcome},
};

struct Event {
    source: &'static str,
    category: Category,
    action: &'static str,
    outcome: Outcome,
    detail: String,
}

fn event(command: &Command, result: &Result<Option<String>>) -> Option<Event> {
    use Category::{Auth, System};
    let (category, action) = match command {
        Command::ResetUsername => (Auth, "重置管理员用户名"),
        Command::ResetPassword => (Auth, "重置管理员密码"),
        Command::Install { .. } => (System, "安装或修复 Pug"),
        Command::Uninstall { purge: false } => (System, "卸载 Pug"),
        Command::Start => (System, "启动 Pug 服务"),
        Command::Stop => (System, "停止 Pug 服务"),
        Command::Backup { .. } => (System, "备份 Pug"),
        Command::Restart => (System, "重启 Pug 服务"),
        Command::Update { .. } | Command::Rollback if matches!(result, Ok(None)) => return None,
        Command::Update { .. } | Command::UpdateWorker { .. } => (System, "更新 Pug"),
        Command::Rollback => (System, "回滚 Pug"),
        _ => return None,
    };
    // Only the validated release version may come from the operation itself.
    // Prompt input and command errors can contain credentials.
    let worker = matches!(command, Command::UpdateWorker { .. });
    let (outcome, detail) = match result {
        Err(_) if worker => (
            Outcome::Failure,
            "在线升级失败, 请查看 pug-update.service 日志".into(),
        ),
        Err(_) => (Outcome::Failure, "命令执行失败, 请查看终端提示".into()),
        Ok(Some(target)) => (Outcome::Success, format!("Pug {VERSION} -> {target}")),
        Ok(None) if matches!(category, Auth) => (Outcome::Success, "已撤销所有登录会话".into()),
        Ok(None) => (Outcome::Success, format!("Pug {VERSION}")),
    };
    Some(Event {
        source: if worker { "系统" } else { "命令行" },
        category,
        action,
        outcome,
        detail,
    })
}

pub(super) async fn record(command: &Command, result: &Result<Option<String>>) {
    let Some(event) = event(command, result) else {
        return;
    };
    // A failed fresh install rolls its files back before reaching this point.
    let Ok(path) = install::local::worker_history() else {
        return;
    };
    if write(&path, event).await.is_err() {
        eprintln!("Warning: cannot record the command in the Pug audit log.");
    }
}

async fn write(path: &Path, event: Event) -> Result<()> {
    // Keep the portable database closed after 'pug stop'. Use a temporary
    // main database and open the existing history only for this one insert.
    let options = SqliteConnectOptions::new()
        .filename("")
        .busy_timeout(Duration::from_secs(1));
    let mut db = SqliteConnection::connect_with(&options).await?;
    sqlx::query("ATTACH DATABASE ? AS history")
        .bind(format!("file:{}?mode=rw", path.display()))
        .execute(&mut db)
        .await?;
    Actor::local(event.source)
        .write(
            &mut db,
            event.category,
            event.outcome,
            event.action,
            &event.detail,
        )
        .await?;
    db.close().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Accounts;

    #[tokio::test]
    async fn restore_cli_events_use_only_an_existing_host_database() -> Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("pug.db");
        let history = path.with_extension("task-runs.db");
        let stopped = || event(&Command::Stop, &Ok(None)).unwrap();
        assert!(write(&history, stopped()).await.is_err());
        assert!(!history.exists());

        // Provision only the host history. The portable volume is absent
        // while these commands are being recorded.
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(
                SqliteConnectOptions::new()
                    .filename("")
                    .create_if_missing(true),
            )
            .await?;
        sqlx::query("ATTACH DATABASE ? AS history")
            .bind(history.to_str().unwrap())
            .execute(&pool)
            .await?;
        crate::audit::initialize(&pool).await?;
        pool.close().await;
        write(&history, stopped()).await?;
        let failure = Err(anyhow::anyhow!("secret"));
        write(&history, event(&Command::ResetPassword, &failure).unwrap()).await?;
        assert_eq!(std::fs::read_dir(root.path())?.count(), 1);
        assert!(history.is_file());

        let db = Accounts::open(&path, true).await?;
        let rows: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT category, result, action, detail FROM history.audit_log
             WHERE actor = '命令行' AND ip IS NULL ORDER BY id",
        )
        .fetch_all(db.pool())
        .await?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "system");
        assert_eq!(rows[0].1, "success");
        assert_eq!(rows[1].0, "auth");
        assert_eq!(rows[1].1, "failure");
        assert_eq!(rows[1].2, "重置管理员密码");
        assert!(!rows[1].3.contains("secret"));
        Ok(())
    }

    #[test]
    fn restore_web_update_logs_the_worker_result_without_terminal_or_private_details() {
        let worker = Command::UpdateWorker {
            version: "1.2.3".into(),
            id: "a".repeat(32),
        };
        let success = event(&worker, &Ok(Some("1.2.3".into()))).unwrap();
        assert_eq!(success.source, "系统");
        assert_eq!(success.detail, format!("Pug {VERSION} -> 1.2.3"));
        let failure = event(&worker, &Err(anyhow::anyhow!("secret"))).unwrap();
        assert!(matches!(failure.outcome, Outcome::Failure));
        assert!(failure.detail.contains("pug-update.service"));
        assert!(!failure.detail.contains("secret"));
    }

    #[test]
    fn record_completed_switches_and_failures_only() {
        for command in [Command::Update { version: None }, Command::Rollback] {
            assert!(event(&command, &Ok(None)).is_none());
            let switched = event(&command, &Ok(Some("1.2.3".into()))).unwrap();
            assert!(switched.detail.contains("1.2.3"));
            let failed = event(&command, &Err(anyhow::anyhow!("secret"))).unwrap();
            assert!(matches!(failed.outcome, Outcome::Failure));
        }
        for command in [
            Command::Uninstall { purge: true },
            Command::TaskWorker { run_id: 1 },
            Command::Username,
        ] {
            assert!(event(&command, &Ok(None)).is_none());
        }
    }
}
