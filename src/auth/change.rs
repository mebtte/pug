use anyhow::{Result, ensure};

use super::{Accounts, password, validate_password, validate_username};

pub enum ChangeResult {
    Saved,
    WrongPassword,
    Expired,
}

impl Accounts {
    pub async fn change(
        &self,
        token: &str,
        current_password: String,
        username: Option<&str>,
        new_password: Option<String>,
    ) -> Result<ChangeResult> {
        let hash = sqlx::query_scalar("SELECT password_hash FROM administrator WHERE id = 1")
            .fetch_one(&self.0)
            .await?;
        if current_password.len() > 1024 || !password::verify(current_password, hash).await? {
            return Ok(ChangeResult::WrongPassword);
        }
        if self.update(username, new_password, Some(token)).await? {
            Ok(ChangeResult::Saved)
        } else {
            Ok(ChangeResult::Expired)
        }
    }

    pub async fn reset(&self, username: Option<&str>, password: Option<String>) -> Result<()> {
        ensure!(
            self.update(username, password, None).await?,
            "Administrator is not initialized"
        );
        Ok(())
    }

    async fn update(
        &self,
        username: Option<&str>,
        password: Option<String>,
        token: Option<&str>,
    ) -> Result<bool> {
        ensure!(
            username.is_some() || password.is_some(),
            "A username or password is required"
        );
        if let Some(user) = username {
            validate_username(user)?;
        }
        let hash = if let Some(p) = password {
            validate_password(&p)?;
            Some(password::hash(p).await?)
        } else {
            None
        };
        // Serialize the final session check with logouts and credential changes.
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        if let Some(token) = token
            && Self::session_on(&mut tx, token).await?.is_none()
        {
            return Ok(false);
        }
        let result = sqlx::query(
            "UPDATE main.administrator
             SET username = coalesce(?1, username), password_hash = coalesce(?2, password_hash),
                 revision = revision + 1
             WHERE id = 1",
        )
        .bind(username)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
        // Restoring an older backup can also restore the old revision and
        // credentials. Delete revoked sessions before reporting success.
        // A CLI reset before the first service start has an empty local file.
        if result.rows_affected() == 1 && super::session::exists(&mut tx).await? {
            sqlx::query("DELETE FROM sessions.session")
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Accounts,
        ChangeResult::{Expired, Saved},
    };
    use anyhow::Result;

    #[tokio::test]
    async fn concurrent_renames_can_only_use_the_same_session_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let db = Accounts::open(&dir.path().join("test.db"), true).await?;
        let (username, password) = db.initialize().await?.unwrap();
        let token = db.login(&username, password.clone()).await?.unwrap();

        // Both requests have passed session extraction and know the correct password.
        let (a, b) = tokio::join!(
            db.change(&token, password.clone(), Some("first"), None),
            db.change(&token, password, Some("second"), None),
        );
        let winner = match (a?, b?) {
            (Saved, Expired) => "first",
            (Expired, Saved) => "second",
            _ => panic!("Expected exactly one successful change"),
        };
        assert_eq!(db.username().await?, winner);
        Ok(())
    }

    #[tokio::test]
    async fn cli_reset_wins_over_an_edit_using_an_earlier_session() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("pug.db");
        let web = Accounts::open(&path, true).await?;
        let (name, password) = web.initialize().await?.unwrap();
        let token = web.login(&name, password.clone()).await?.unwrap();
        let cli = Accounts::open(&path, false).await?;
        // If the CLI commits first, the pending web edit must fail its final check.
        let (edit, reset) = tokio::join!(
            web.change(&token, password, Some("web-admin"), None),
            cli.reset(Some("cli-admin"), None),
        );
        reset?;
        assert!(matches!(edit?, Saved | Expired));
        assert_eq!(web.username().await?, "cli-admin");
        assert!(web.session(&token).await?.is_none());
        Ok(())
    }
}
