use anyhow::{Result, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use rand::{Rng, rngs::OsRng};
use tokio::{sync::Semaphore, task::spawn_blocking};

static HASH_SLOTS: Semaphore = Semaphore::const_new(2);

pub fn generate(length: usize) -> String {
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    (0..length)
        .map(|_| ALPHABET[OsRng.gen_range(0..ALPHABET.len())] as char)
        .collect()
}

pub fn validate_username(username: &str) -> Result<()> {
    ensure!(
        (1..=64).contains(&username.len())
            && username
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)),
        "Use 1-64 letters, digits, dots, underscores or dashes"
    );
    Ok(())
}

pub fn validate_password(password: &str) -> Result<()> {
    ensure!(
        password.chars().count() >= 12 && password.len() <= 1024,
        "Use at least 12 characters and at most 1024 bytes"
    );
    Ok(())
}

pub async fn hash(password: String) -> Result<String> {
    let permit = HASH_SLOTS.acquire().await?;
    spawn_blocking(move || {
        let _guard = permit;
        let salt = SaltString::generate(&mut OsRng);
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|s| s.to_string())
            .map_err(|e| anyhow::anyhow!("Cannot hash password: {e}"))
    })
    .await?
}

pub async fn verify(password: String, hash: String) -> Result<bool> {
    // Hold the permit on the worker thread even if the HTTP request is cancelled.
    let permit = HASH_SLOTS.acquire().await?;
    spawn_blocking(move || {
        let _guard = permit;
        let parsed = PasswordHash::new(&hash)
            .map_err(|_| anyhow::anyhow!("Invalid stored password hash"))?;
        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok())
    })
    .await?
}
