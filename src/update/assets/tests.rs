mod archive;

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
            {"name": "pug-1.2.3-linux-arm64.tar.gz", "size": 123, "digest": format!("sha256:{}", "ab".repeat(32))},
            {"name": "pug-1.2.3-linux-amd64.tar.gz", "size": 456, "digest": format!("sha256:{}", "cd".repeat(32))},
            {"name": "pug-linux-arm64", "size": 123, "digest": format!("sha256:{}", "ab".repeat(32))},
            {"name": "pug-1.2.3-linux-amd64.tar.gz.old", "size": 1, "digest": null}
        ]
    })).unwrap();
    let update = release.into_update("1.2.2", None).unwrap();
    let arm = select(&update.assets, &update.version, "aarch64").unwrap();
    let amd = select(&update.assets, &update.version, "x86_64").unwrap();
    assert_eq!(
        (arm.name.as_str(), arm.size, arm.sha256),
        ("pug-1.2.3-linux-arm64.tar.gz", 123, [0xab; 32])
    );
    assert_eq!(
        (amd.name.as_str(), amd.size, amd.sha256),
        ("pug-1.2.3-linux-amd64.tar.gz", 456, [0xcd; 32])
    );
    assert!(select(&update.assets, "1.2.4", "x86_64").is_err());
    assert!(select(&update.assets, &update.version, "riscv64").is_err());
    assert!(select(&update.assets[1..], &update.version, "aarch64").is_err());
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
    let mut entry = json!({"name": "pug-1.2.3-linux-amd64.tar.gz", "size": 3});
    let invalid = |value| {
        let asset: ReleaseAsset = serde_json::from_value(value).unwrap();
        assert!(select(&[asset], "1.2.3", "x86_64").is_err());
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
        name: "pug-1.2.3-linux-amd64.tar.gz".into(),
        size,
        digest: Some(format!("sha256:{}", "f".repeat(64))),
    };
    let limit = MAX_SIZE;
    assert!(select(&[entry(1), entry(2)], "1.2.3", "x86_64").is_err());
    assert!(select(&[entry(0)], "1.2.3", "x86_64").is_err());
    assert!(select(&[entry(limit)], "1.2.3", "x86_64").is_ok());
    assert!(select(&[entry(limit + 1)], "1.2.3", "x86_64").is_err());
}
