mod backup;
mod change;
mod password;
mod restore;
mod session;
mod storage;

use std::{path::Path, time::Duration};

use anyhow::{Context, Result};
use sqlx::{
    SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};

pub use change::ChangeResult;
pub use password::{generate, validate_password, validate_username};

pub const SESSION_SECONDS: i64 = 12 * 60 * 60;

#[derive(Clone)]
pub struct Accounts(SqlitePool);

impl Accounts {
    pub(crate) fn pool(&self) -> &SqlitePool {
        &self.0
    }

    // Every test database has its own host-local files.
    #[cfg(test)]
    pub(crate) async fn open(file: &Path, initialize: bool) -> Result<Self> {
        if !initialize {
            return Self::for_reset(file, &file.with_extension("sessions.db")).await;
        }
        Self::with_local(
            file,
            &file.with_extension("task-runs.db"),
            &file.with_extension("sessions.db"),
        )
        .await
    }

    pub(crate) async fn with_local(file: &Path, history: &Path, sessions: &Path) -> Result<Self> {
        let db = Self::connect(file, true, storage::pool(sessions, Some(history))?).await?;
        storage::initialize(&db.0).await?;
        crate::network::initialize(&db.0).await?;
        crate::system::initialize_traffic(&db.0).await?;
        Ok(db)
    }

    // A CLI reset revokes local sessions even while the service is stopped.
    pub(crate) async fn for_reset(file: &Path, sessions: &Path) -> Result<Self> {
        Self::connect(file, false, storage::pool(sessions, None)?).await
    }

    pub(crate) async fn portable(file: &Path, initialize: bool) -> Result<Self> {
        Self::connect(file, initialize, SqlitePoolOptions::new()).await
    }

    async fn connect(file: &Path, initialize: bool, pool: SqlitePoolOptions) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(file)
            .create_if_missing(initialize)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = pool
            .max_connections(4)
            .connect_with(options)
            .await
            .with_context(|| format!("Cannot open {}", file.display()))?;
        if initialize {
            sqlx::migrate!("./migrations").run(&pool).await?;
        }
        Ok(Self(pool))
    }

    pub async fn close(&self) {
        self.0.close().await;
        // SQLx 0.8.6 can queue a returning connection while close waits for
        // the last permit. Drain those connections once all permits are back
        // so SQLite can release the WAL before backup.
        if self.0.size() != 0 {
            self.0.close().await;
        }
    }

    pub async fn initialize(&self) -> Result<Option<(String, String)>> {
        if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM administrator")
            .fetch_one(&self.0)
            .await?
            != 0
        {
            return Ok(None);
        }
        let username = generate(8);
        let password = generate(20);
        let hash = password::hash(password.clone()).await?;
        sqlx::query("INSERT INTO administrator (id, username, password_hash) VALUES(1,?,?)")
            .bind(&username)
            .bind(hash)
            .execute(&self.0)
            .await?;
        Ok(Some((username, password)))
    }

    pub async fn username(&self) -> Result<String> {
        Ok(
            sqlx::query_scalar("SELECT username FROM administrator WHERE id = 1")
                .fetch_one(&self.0)
                .await?,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn restore_and_startup_reject_changed_schema_checksums() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pug.db");
        let db = Accounts::open(&path, true).await?;
        db.initialize().await?;
        sqlx::query("UPDATE _sqlx_migrations SET checksum = X'01' WHERE version = 1")
            .execute(&db.0)
            .await?;
        db.close().await;
        assert!(Accounts::restore(&path).await.is_err());
        assert!(Accounts::open(&path, true).await.is_err());
        Ok(())
    }

    #[tokio::test]
    async fn cli_reset_revokes_web_sessions_and_preserves_settings_on_reinstall() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("pug.db");
        let web = Accounts::open(&path, true).await?;
        let (u, p) = web.initialize().await?.unwrap();
        assert_eq!((u.len(), p.len()), (8, 20));
        let cli = Accounts::open(&path, false).await?;
        let first = web.login(&u, p.clone()).await?.unwrap();
        assert!(cli.initialize().await?.is_none());
        assert_eq!(web.session(&first).await?, Some(u.clone()));
        cli.reset(None, Some("secret-22222".into())).await?;
        assert_eq!(web.session(&first).await?, None);
        assert!(web.login(&u, p).await?.is_none());
        let second = web.login(&u, "secret-22222".into()).await?.unwrap();
        cli.reset(Some("new-user"), None).await?;
        assert_eq!(web.session(&second).await?, None);
        assert_eq!(web.username().await?, "new-user");
        Ok(())
    }
}
