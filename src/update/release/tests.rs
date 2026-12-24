use super::*;

fn release(notes: &str) -> Release {
    Release {
        draft: false,
        prerelease: false,
        tag_name: "1.10.0".into(),
        body: Some(notes.into()),
        published_at: String::new(),
        assets: vec![],
    }
}

#[test]
fn checks_only_numeric_tags_in_semantic_version_order() {
    // The release workflow runs this check with PUG_VERSION set to its Git tag.
    assert!(stable(VERSION).is_ok());
    for tag in [
        "01.2.3",
        "1.2.18446744073709551616",
        "v1.0.0",
        "1.02.0",
        "1.2",
        "1.2.0-rc",
        "1.2.3+build",
        "../1.0.0",
    ] {
        assert!(stable(tag).is_err());
        assert!(endpoint("0.1.0", Some(tag)).is_err());
    }
    assert!(
        release("Changes")
            .into_update("1.9.9", None)
            .unwrap()
            .available
    );
    for current in ["1.10.0", "2.0.0"] {
        let same_or_older = release("Changes").into_update(current, None).unwrap();
        assert!(!same_or_older.available);
        assert_eq!(same_or_older.notes, "Changes");
    }
}

#[test]
fn restore_checks_updates_against_the_installed_binary_and_keeps_release_notes() {
    for notes in [None, Some("## Changes\n\n* New feature")] {
        let target = Release {
            body: notes.map(str::to_owned),
            ..release("")
        };
        let update = target.into_update("0.1.0", None).unwrap();
        assert!(update.available);
        assert_eq!(update.notes, notes.unwrap_or_default());
    }
}

#[test]
fn explicit_updates_require_the_exact_published_release() {
    let requested = Some("1.10.0");
    let notes = "Changes";
    assert_eq!(
        endpoint("1.9.0", requested).unwrap(),
        "https://api.github.com/repos/mebtte/pug/releases/tags/1.10.0"
    );
    assert!(
        endpoint("1.9.0", None)
            .unwrap()
            .ends_with("/releases/latest")
    );
    for current in ["1.10.0", "2.0.0"] {
        assert!(endpoint(current, requested).is_err());
    }
    assert!(
        release(notes)
            .into_update("1.9.0", requested)
            .unwrap()
            .available
    );
    assert!(release(notes).into_update("1.9.0", Some("1.9.1")).is_err());
    for (draft, prerelease) in [(true, false), (false, true)] {
        let candidate = Release {
            draft,
            prerelease,
            ..release(notes)
        };
        assert!(candidate.into_update("1.9.0", requested).is_err());
    }
}
