use anyhow::{Result, ensure};

use super::{Accounts, digest, password, validate_password, validate_username};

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
        // CLI resets and web edits revoke every session. Recheck the caller in
        // the write itself so a logout or reset during Argon2 wins the race.
        let mut tx = self.0.begin().await?;
        let result = sqlx::query(
            "UPDATE administrator
             SET username = coalesce(?1, username), password_hash = coalesce(?2, password_hash),
                 revision = revision + 1
             WHERE id = 1 AND (?3 IS NULL OR EXISTS (
                 SELECT 1 FROM session WHERE token_hash = ?3 AND expires > unixepoch()
             ))",
        )
        .bind(username)
        .bind(hash)
        .bind(token.map(digest))
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query("DELETE FROM session").execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(true)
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
}
