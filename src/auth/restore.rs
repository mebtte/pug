use super::Accounts;
use anyhow::{Context, Result, ensure};
use std::path::Path;

impl Accounts {
    pub(crate) async fn restore(file: &Path) -> Result<()> {
        // A restored database must already contain an administrator. Validate it
        // before running migrations, and require a version this release supports.
        let db = Self::portable(file, false).await?;
        let result = db.restore_existing().await;
        db.close().await;
        result.with_context(|| format!("Cannot restore {}", file.display()))
    }

    async fn restore_existing(&self) -> Result<()> {
        let check: String = sqlx::query_scalar("PRAGMA quick_check")
            .fetch_one(&self.0)
            .await?;
        ensure!(check == "ok", "Database check failed: {check}");
        self.username().await.context("Missing administrator")?;
        sqlx::migrate!("./migrations").run(&self.0).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn restore_rejects_missing_accounts_and_future_schema() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("pug.db");
        assert!(Accounts::restore(&file).await.is_err());
        assert!(!file.exists());
        let db = Accounts::open(&file, true).await?;
        assert!(Accounts::restore(&file).await.is_err());
        db.initialize().await?;
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
                     VALUES (1000, 'future', 1, X'00', 0)",
        )
        .execute(&db.0)
        .await?;
        db.close().await;
        assert!(Accounts::restore(&file).await.is_err());
        assert!(Accounts::open(&file, true).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn restore_keeps_a_valid_session_only_on_its_original_host() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("pug.db");
        let copy = dir.path().join("copy.db");
        let db = Accounts::open(&file, true).await?;
        let (user, password) = db.initialize().await?.unwrap();
        let token = db.login(&user, password).await?.unwrap();
        db.close().await;
        Accounts::prepare_backup(&file).await?;
        std::fs::copy(&file, &copy)?;

        // Installing the same portable state on two hosts reuses each host's own sessions.
        for _ in 0..2 {
            Accounts::restore(&file).await?;
            let local = Accounts::open(&file, true).await?;
            assert_eq!(local.session(&token).await?.as_ref(), Some(&user));
            local.close().await;
        }
        Accounts::restore(&copy).await?;
        assert!(!copy.with_extension("sessions.db").exists());
        let restored = Accounts::open(&copy, true).await?;
        assert_eq!(restored.username().await?, user);
        assert!(restored.session(&token).await?.is_none());
        restored.close().await;
        Ok(())
    }
}
