mod change;
mod password;

use std::{path::Path, time::Duration};

use anyhow::{Context, Result};
use rand::RngCore;
use sha2::{Digest, Sha256};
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
    pub async fn open(file: &Path, initialize: bool) -> Result<Self> {
        let options = SqliteConnectOptions::new()
            .filename(file)
            .create_if_missing(initialize)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .with_context(|| format!("Cannot open {}", file.display()))?;
        if initialize {
            // A rolled-back executable can see newer additive migrations. SQLx
            // still checks the checksums of known migrations and rejects dirty ones.
            let mut migrations = sqlx::migrate!("./migrations");
            migrations.set_ignore_missing(true).run(&pool).await?;
        }
        Ok(Self(pool))
    }

    pub async fn close(&self) {
        self.0.close().await;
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

    pub async fn login(&self, username: &str, password: String) -> Result<Option<String>> {
        if validate_username(username).is_err() || password.len() > 1024 {
            return Ok(None);
        }
        let (user, hash, revision): (String, String, i64) = sqlx::query_as(
            "SELECT username, password_hash, revision FROM administrator WHERE id=1",
        )
        .fetch_one(&self.0)
        .await?;
        if !password::verify(password, hash).await? || username != user {
            return Ok(None);
        }
        let mut random = [0; 32];
        rand::rngs::OsRng.fill_bytes(&mut random);
        let token = hex::encode(random);
        let mut tx = self.0.begin().await?;
        sqlx::query("DELETE FROM session WHERE expires <= unixepoch()")
            .execute(&mut *tx)
            .await?;
        // Credentials may have changed while Argon2 was checking the old password.
        let result = sqlx::query(
            "INSERT INTO session (token_hash, expires)
             SELECT ?, unixepoch() + ? FROM administrator WHERE revision = ?",
        )
        .bind(digest(&token))
        .bind(SESSION_SECONDS)
        .bind(revision)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok((result.rows_affected() == 1).then_some(token))
    }

    pub async fn session(&self, token: &str) -> Result<Option<String>> {
        if token.len() != 64 {
            return Ok(None);
        }
        Ok(sqlx::query_scalar("SELECT username FROM administrator, session WHERE token_hash=? AND expires > unixepoch()")
            .bind(digest(token)).fetch_optional(&self.0).await?)
    }

    pub async fn renew_session(&self, token: &str) -> Result<Option<String>> {
        if token.len() != 64 {
            return Ok(None);
        }
        // Check and extend the live session atomically with the server clock.
        Ok(sqlx::query_scalar(
            "UPDATE session SET expires = unixepoch() + ?
             WHERE token_hash = ? AND expires > unixepoch()
             RETURNING (SELECT username FROM administrator WHERE id = 1)",
        )
        .bind(SESSION_SECONDS)
        .bind(digest(token))
        .fetch_optional(&self.0)
        .await?)
    }

    pub async fn logout(&self, token: &str) -> Result<()> {
        sqlx::query("DELETE FROM session WHERE token_hash=?")
            .bind(digest(token))
            .execute(&self.0)
            .await?;
        Ok(())
    }
}

fn digest(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rollback_accepts_newer_additive_migrations_but_checks_known_ones() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pug.db");
        let db = Accounts::open(&path, true).await?;
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time)
             VALUES (1000, 'future', 1, X'00', 0)",
        )
        .execute(&db.0)
        .await?;
        db.close().await;
        let db = Accounts::open(&path, true).await?;
        sqlx::query("UPDATE _sqlx_migrations SET checksum = X'01' WHERE version = 1")
            .execute(&db.0)
            .await?;
        db.close().await;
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
