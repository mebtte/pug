use super::*;
use std::io::Read;

const KEY: &str = "00112233445566778899aabbccddeeff";

#[tokio::test]
async fn restore_task_replaces_one_archive_across_edits_and_reinstalls() -> Result<()> {
    let src = tempfile::tempdir()?;
    let out = tempfile::tempdir()?;
    let dir = out.path().canonicalize()?;
    let destination = |key: &str| Destination::for_task(dir.to_str().unwrap(), key, "");
    let db = Accounts::portable(&source(src.path())?, true).await?;
    db.initialize().await?;
    let definition = serde_json::json!({"action":"backup","name":"每天备份","directory":dir});
    let key: String =
        sqlx::query_scalar("INSERT INTO task(definition) VALUES (?) RETURNING task_key")
            .bind(definition.to_string())
            .fetch_one(db.pool())
            .await?;
    let path = create(src.path(), destination(&key)?).await?;
    assert_eq!(path, dir.join(format!("pug-task-{key}.tar.gz")));
    let original = fs::read(&path)?;
    let mut reader = fs::File::open(&path)?;

    sqlx::query(
        "UPDATE task SET version=version+1, definition=json_set(definition,'$.name','改名后')",
    )
    .execute(db.pool())
    .await?;
    assert_eq!(create(src.path(), destination(&key)?).await?, path);
    assert_eq!(fs::read_dir(&dir)?.count(), 1);
    assert_ne!(fs::read(&path)?, original);
    // Existing readers must see the whole previous archive, never a truncated file.
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    assert_eq!(bytes, original);
    db.close().await;

    let fresh = tempfile::tempdir()?;
    let file = extract(&path, fresh.path())?;
    Accounts::restore(&file).await?;
    let restored = Accounts::portable(&file, false).await?;
    let (saved_key, name): (String, String) =
        sqlx::query_as("SELECT task_key, json_extract(definition,'$.name') FROM task")
            .fetch_one(restored.pool())
            .await?;
    assert_eq!(saved_key, key);
    assert_eq!(name, "改名后");
    let root = fresh.path().join("pug");
    let other = create(&root, destination(KEY)?).await?;
    let other_bytes = fs::read(&other)?;
    let cli = create(&root, Destination::from_argument(&dir)?).await?;
    let cli_bytes = fs::read(&cli)?;
    assert!(
        create(&root, Destination::from_argument(&path)?)
            .await
            .is_err()
    );
    assert_eq!(create(&root, destination(&saved_key)?).await?, path);
    assert_eq!(fs::read_dir(&dir)?.count(), 3);
    assert_eq!(fs::read(other)?, other_bytes);
    assert_eq!(fs::read(cli)?, cli_bytes);
    restored.close().await;
    Ok(())
}

#[tokio::test]
async fn task_keeps_previous_backup_on_snapshot_and_compression_errors() -> Result<()> {
    let src = tempfile::tempdir()?;
    let out = tempfile::tempdir()?;
    let dir = out.path().canonicalize()?;
    let destination = || Destination::for_task(dir.to_str().unwrap(), KEY, "");
    let db = Accounts::portable(&source(src.path())?, true).await?;
    db.initialize().await?;
    let path = create(src.path(), destination()?).await?;
    let original = fs::read(&path)?;
    fs::write(src.path().join("config.toml"), "[invalid")?;
    assert!(create(src.path(), destination()?).await.is_err());
    assert_eq!(fs::read(&path)?, original);
    let empty = tempfile::tempdir()?;
    assert!(
        archive::publish(empty.path(), destination()?)
            .await
            .is_err()
    );
    assert_eq!(fs::read(&path)?, original);
    assert_eq!(fs::read_dir(&dir)?.count(), 1);
    db.close().await;
    Ok(())
}

#[tokio::test]
async fn task_rejects_unsafe_keys_and_symlink_destinations() -> Result<()> {
    let out = tempfile::tempdir()?;
    let dir = out.path().canonicalize()?;
    for key in [
        "",
        "a",
        "../",
        "aabbccddeeff0011223344556677889/",
        "aabbccddeeff0011223344556677889z",
    ] {
        assert!(Destination::for_task(dir.to_str().unwrap(), key, "").is_err());
    }
    let stage = tempfile::tempdir()?;
    fs::create_dir(stage.path().join("pug"))?;
    let target = Destination::for_task(dir.to_str().unwrap(), KEY, "")?;
    let archive = dir.join(&target.filename);
    let victim = dir.join("other");
    fs::write(&victim, "preserve")?;
    symlink(&victim, &archive)?;
    assert!(archive::publish(stage.path(), target).await.is_err());
    assert!(archive.is_symlink());
    assert_eq!(fs::read_to_string(victim)?, "preserve");
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn task_keeps_both_backups_if_the_directory_moves() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().canonicalize()?;
    let dir = root.join("disk");
    fs::create_dir(&dir)?;
    let target = Destination::for_task(dir.to_str().unwrap(), KEY, "")?;
    let name = target.filename.clone();
    fs::write(dir.join(&name), "original")?;
    fs::rename(&dir, root.join("moved"))?;
    fs::create_dir(&dir)?;
    fs::write(dir.join(&name), "replacement")?;
    let stage = tempfile::tempdir()?;
    fs::create_dir(stage.path().join("pug"))?;
    assert!(archive::publish(stage.path(), target).await.is_err());
    assert_eq!(fs::read_to_string(dir.join(&name))?, "replacement");
    assert_eq!(
        fs::read_to_string(root.join("moved").join(name))?,
        "original"
    );
    Ok(())
}

#[tokio::test]
async fn restore_custom_filename_normalizes_once_and_replaces_the_same_file() -> Result<()> {
    let src = tempfile::tempdir()?;
    let output = tempfile::tempdir()?;
    let dir = output.path().canonicalize()?;
    let target = |filename: &str| Destination::for_task(dir.to_str().unwrap(), KEY, filename);
    let db = Accounts::portable(&source(src.path())?, true).await?;
    db.initialize().await?;
    let path = create(src.path(), target("每日 备份")?).await?;
    assert_eq!(path, dir.join("每日 备份.tar.gz"));
    let old = fs::read(&path)?;
    let definition = serde_json::json!({
        "action":"backup", "name":"每日", "directory":dir, "filename":"每日 备份.tar.gz"
    });
    sqlx::query("INSERT INTO task(task_key,definition) VALUES(?,?)")
        .bind(KEY)
        .bind(definition.to_string())
        .execute(db.pool())
        .await?;
    assert_eq!(create(src.path(), target("每日 备份.tar.gz")?).await?, path);
    assert_ne!(fs::read(&path)?, old);
    assert_eq!(fs::read_dir(&dir)?.count(), 1);
    db.close().await;
    let fresh = tempfile::tempdir()?;
    let restored = extract(&path, fresh.path())?;
    Accounts::restore(&restored).await?;
    let db = Accounts::portable(&restored, false).await?;
    let filename: String =
        sqlx::query_scalar("SELECT json_extract(definition, '$.filename') FROM task")
            .fetch_one(db.pool())
            .await?;
    assert_eq!(filename, "每日 备份.tar.gz");
    assert_eq!(target(&filename)?.filename, filename);
    db.close().await;
    Ok(())
}

#[test]
fn custom_task_filename_stays_in_the_selected_directory() {
    assert!(check_filename(&"a".repeat(248)).is_ok());
    assert!(check_filename(&"a".repeat(249)).is_err());
    for name in [
        "../file",
        "/root/backup",
        "subdir/file",
        "subdir\\file",
        ".",
        "..",
        ".tar.gz",
        " ",
        "bad\nname",
        "bad\0name",
    ] {
        assert!(Destination::for_task("/", KEY, name).is_err(), "{name:?}");
    }
}
