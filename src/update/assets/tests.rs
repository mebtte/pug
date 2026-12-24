use super::*;
use crate::update::release::Release;
use serde_json::json;

#[test]
fn github_release_selects_the_exact_architecture_and_keeps_the_web_response_stable() {
    let release: Release = serde_json::from_value(json!({
        "tag_name": "1.2.3",
        "prerelease": false,
        "draft": false,
        "published_at": "2026-01-01T00:00:00Z",
        "body": "Notes",
        "assets": [
            {"name": "pug-linux-arm64", "size": 123, "digest": format!("sha256:{}", "ab".repeat(32))},
            {"name": "pug-linux-amd64", "size": 456, "digest": format!("sha256:{}", "cd".repeat(32))},
            {"name": "pug-linux-amd64.old", "size": 1, "digest": null}
        ]
    })).unwrap();
    let update = release.into_update("1.2.2", None).unwrap();
    let arm = select(&update.assets, "aarch64").unwrap();
    let amd = select(&update.assets, "x86_64").unwrap();
    assert_eq!(
        (arm.name, arm.size, arm.sha256),
        ("pug-linux-arm64", 123, [0xab; 32])
    );
    assert_eq!(
        (amd.name, amd.size, amd.sha256),
        ("pug-linux-amd64", 456, [0xcd; 32])
    );
    assert!(select(&update.assets, "riscv64").is_err());
    assert!(select(&update.assets[1..], "aarch64").is_err());
    assert_eq!(
        serde_json::to_value(update).unwrap(),
        json!({
            "version": "1.2.3",
            "available": true,
            "notes": "Notes",
            "url": "https://github.com/mebtte/pug/releases/tag/1.2.3",
            "publishedAt": "2026-01-01T00:00:00Z"
        })
    );
}

#[test]
fn rejects_missing_or_malformed_github_digests() {
    let mut entry = json!({"name": "pug-linux-amd64", "size": 3});
    let invalid = |value| {
        let asset: ReleaseAsset = serde_json::from_value(value).unwrap();
        assert!(select(&[asset], "x86_64").is_err());
    };
    invalid(entry.clone());
    for digest in [
        json!(null),
        json!("a".repeat(64)),
        json!(format!("sha512:{}", "a".repeat(64))),
        json!(format!("sha256:{}", "a".repeat(62))),
        json!(format!("sha256:{}", "a".repeat(66))),
        json!(format!("sha256:{}", "g".repeat(64))),
    ] {
        entry["digest"] = digest;
        invalid(entry.clone());
    }
}

#[test]
fn rejects_ambiguous_or_invalid_sized_assets() {
    let entry = |size| ReleaseAsset {
        name: "pug-linux-amd64".into(),
        size,
        digest: Some(format!("sha256:{}", "f".repeat(64))),
    };
    let limit = 256 * 1024 * 1024;
    assert!(select(&[entry(1), entry(2)], "x86_64").is_err());
    assert!(select(&[entry(0)], "x86_64").is_err());
    assert!(select(&[entry(limit)], "x86_64").is_ok());
    assert!(select(&[entry(limit + 1)], "x86_64").is_err());
}

#[tokio::test]
async fn only_complete_verified_downloads_are_executable() {
    let dir = tempfile::tempdir().unwrap();
    let assets = [ReleaseAsset {
        name: "pug-linux-arm64".into(),
        size: 3,
        digest: Some(format!("sha256:{:x}", Sha256::digest(b"pug"))),
    }];
    let asset = || select(&assets, "aarch64").unwrap();
    let response = |bytes: &'static str| Response::from(axum::http::Response::new(bytes));
    for content in ["pu", "pUG", "pugs"] {
        assert!(stage(response(content), asset(), dir.path()).await.is_err());
    }
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    let path = stage(response("pug"), asset(), dir.path()).await.unwrap();
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o755);
    assert!(read(response("oversized"), 8).await.is_err());
}
