use anyhow::Result;
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

use super::{Accounts, SESSION_SECONDS, password, validate_username};

mod schema;
pub(super) use schema::{exists, initialize};

#[cfg(test)]
mod tests;

const ADMINISTRATOR: &str =
    "SELECT username, password_hash, revision FROM main.administrator WHERE id = 1";

fn digest(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn account_fingerprint(username: &str, password_hash: &str) -> [u8; 32] {
    // Bind the session to the exact stored credentials, including the Argon2
    // salt. A NUL separates the fields because usernames exclude it.
    Sha256::new()
        .chain_update(username.as_bytes())
        .chain_update([0])
        .chain_update(password_hash.as_bytes())
        .finalize()
        .into()
}

// Revisions are local to one main database. Two restored accounts may share
// a revision even when their credentials differ.
async fn current_account(db: &mut SqliteConnection) -> Result<Option<(i64, [u8; 32])>> {
    let account: Option<(String, String, i64)> =
        sqlx::query_as(ADMINISTRATOR).fetch_optional(db).await?;
    Ok(account.map(|(user, hash, revision)| (revision, account_fingerprint(&user, &hash))))
}

impl Accounts {
    pub async fn login(&self, username: &str, password: String) -> Result<Option<String>> {
        if validate_username(username).is_err() || password.len() > 1024 {
            return Ok(None);
        }
        let (user, hash, revision): (String, String, i64) =
            sqlx::query_as(ADMINISTRATOR).fetch_one(&self.0).await?;
        let fingerprint = account_fingerprint(&user, &hash);
        if !password::verify(password, hash).await? || username != user {
            return Ok(None);
        }
        self.issue_session(revision, &fingerprint).await
    }

    async fn issue_session(&self, revision: i64, fingerprint: &[u8]) -> Result<Option<String>> {
        let mut random = [0; 32];
        rand::rngs::OsRng.fill_bytes(&mut random);
        let token = hex::encode(random);
        // A CLI reset may have completed during password verification.
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        if current_account(&mut tx)
            .await?
            .is_none_or(|(rev, current)| rev != revision || current != fingerprint)
        {
            return Ok(None);
        }
        schema::prune(&mut tx, revision, fingerprint).await?;
        sqlx::query(
            "INSERT INTO sessions.session (token_hash, expires, admin_revision, account_fingerprint)
             VALUES (?, unixepoch() + ?, ?, ?)",
        )
        .bind(digest(&token))
        .bind(SESSION_SECONDS)
        .bind(revision)
        .bind(fingerprint)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(token))
    }

    pub async fn session(&self, token: &str) -> Result<Option<String>> {
        let mut conn = self.0.acquire().await?;
        Self::session_on(&mut conn, token).await
    }

    // Task writes and account edits reuse their transaction to check revocation.
    pub(crate) async fn session_on(
        conn: &mut SqliteConnection,
        token: &str,
    ) -> Result<Option<String>> {
        if token.len() != 64 {
            return Ok(None);
        }
        let row: Option<(String, String, Vec<u8>)> = sqlx::query_as(
            "SELECT a.username, a.password_hash, s.account_fingerprint FROM sessions.session s
             JOIN main.administrator a ON a.id = 1 AND a.revision = s.admin_revision
             WHERE s.token_hash = ? AND s.expires > unixepoch()",
        )
        .bind(digest(token))
        .fetch_optional(conn)
        .await?;
        Ok(row.and_then(|(user, hash, fingerprint)| {
            (account_fingerprint(&user, &hash) == fingerprint.as_slice()).then_some(user)
        }))
    }

    pub async fn renew_session(&self, token: &str) -> Result<Option<String>> {
        if token.len() != 64 {
            return Ok(None);
        }
        // Serialize renewal with credential changes and logout.
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let Some(user) = Self::session_on(&mut tx, token).await? else {
            return Ok(None);
        };
        sqlx::query(
            "UPDATE sessions.session SET expires = unixepoch() + ?
             WHERE token_hash = ?",
        )
        .bind(SESSION_SECONDS)
        .bind(digest(token))
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(user))
    }

    pub async fn logout(&self, token: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions.session WHERE token_hash = ?")
            .bind(digest(token))
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
