use super::*;

mod restore;

#[tokio::test]
async fn sessions_are_local_and_expired_rows_are_reclaimed_on_login() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let db = Accounts::open(&path, true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password.clone()).await?.unwrap();
    let local = || sqlx::query_scalar::<_, Vec<u8>>("SELECT token_hash FROM sessions.session");
    assert_eq!(local().fetch_all(db.pool()).await?, [digest(&token)]);
    assert!(
        sqlx::query("UPDATE sessions.session SET account_fingerprint = NULL")
            .execute(db.pool())
            .await
            .is_err()
    );
    db.close().await;

    let db = Accounts::open(&path, true).await?;
    assert_eq!(db.session(&token).await?, Some(name.clone()));
    sqlx::query("UPDATE sessions.session SET expires = unixepoch()")
        .execute(db.pool())
        .await?;
    assert!(db.renew_session(&token).await?.is_none());
    assert!(db.session(&token).await?.is_none());
    let new = db.login(&name, password).await?.unwrap();
    assert_eq!(local().fetch_all(db.pool()).await?, [digest(&new)]);
    db.logout(&new).await?;
    assert!(local().fetch_all(db.pool()).await?.is_empty());
    Ok(())
}

#[tokio::test]
async fn reset_during_login_rejects_the_old_revision_and_keeps_new_sessions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pug.db");
    let web = Accounts::open(&path, true).await?;
    let (name, password) = web.initialize().await?.unwrap();
    let old = web.login(&name, password.clone()).await?.unwrap();
    let (revision, fingerprint) = issued_account(&web).await?;
    let cli = Accounts::open(&path, false).await?;
    cli.reset(Some("next-admin"), None).await?;
    assert!(web.renew_session(&old).await?.is_none());
    assert!(web.session(&old).await?.is_none());

    // Resume a login whose password check began before the CLI reset.
    let current = web.login("next-admin", password).await?.unwrap();
    assert!(web.issue_session(revision, &fingerprint).await?.is_none());
    assert_eq!(web.session(&current).await?.as_deref(), Some("next-admin"));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sessions.session")
        .fetch_one(web.pool())
        .await?;
    assert_eq!(count, 1);
    cli.close().await;
    web.close().await;

    let restarted = Accounts::open(&path, true).await?;
    assert!(restarted.session(&old).await?.is_none());
    assert_eq!(
        restarted.renew_session(&current).await?.as_deref(),
        Some("next-admin")
    );
    Ok(())
}

async fn issued_account(db: &Accounts) -> Result<(i64, Vec<u8>)> {
    Ok(
        sqlx::query_as("SELECT admin_revision, account_fingerprint FROM sessions.session")
            .fetch_one(db.pool())
            .await?,
    )
}

#[tokio::test]
async fn reads_renewals_and_pending_logins_require_both_revision_and_fingerprint() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Accounts::open(&dir.path().join("pug.db"), true).await?;
    let (name, password) = db.initialize().await?.unwrap();
    let token = db.login(&name, password).await?.unwrap();
    let (revision, fingerprint) = issued_account(&db).await?;
    let expiry: i64 = sqlx::query_scalar(
        "UPDATE sessions.session SET expires = unixepoch() + 60 RETURNING expires",
    )
    .fetch_one(db.pool())
    .await?;
    // Change one field at a time between password verification and issuance.
    for (user, rev) in [(format!("{name}-other"), revision), (name, revision + 1)] {
        sqlx::query("UPDATE main.administrator SET username = ?, revision = ?")
            .bind(user)
            .bind(rev)
            .execute(db.pool())
            .await?;
        assert!(db.session(&token).await?.is_none());
        assert!(db.renew_session(&token).await?.is_none());
        assert!(db.issue_session(revision, &fingerprint).await?.is_none());
        let stored: i64 = sqlx::query_scalar("SELECT expires FROM sessions.session")
            .fetch_one(db.pool())
            .await?;
        assert_eq!(stored, expiry);
    }
    Ok(())
}
