use std::sync::{Arc, Mutex};
use tokio::sync::Notify;

use super::*;

#[test]
fn hostname_is_bounded_and_validated_per_label() {
    assert!(valid_hostname("pug-1.example.net"));
    assert!(valid_hostname(&format!("{}.io", "x".repeat(61))));
    assert!(!valid_hostname(&format!("{}.io", "x".repeat(62))));
    assert!(!valid_hostname(&"x".repeat(64)));
    for invalid in ["", "host.", "-vm", "vm-.lan", "a..b", "a/b", "a b", "a\nb"] {
        assert!(!valid_hostname(invalid), "{invalid:?}");
    }
}

#[test]
fn timezone_choices_preserve_alias_and_are_unique() {
    let settings = Settings::new(
        "vm".into(),
        "Etc/UTC".into(),
        vec!["UTC".into(), "UTC".into()],
    );
    assert_eq!(settings.timezones, ["Etc/UTC", "UTC"]);
}

#[derive(Clone)]
struct Fake {
    state: Arc<Mutex<(String, String)>>,
    host_failure: bool,
    ignore_host: bool,
    pause: Option<(Arc<Notify>, Arc<Notify>)>,
}

impl Fake {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(("vm".into(), "UTC".into()))),
            host_failure: false,
            ignore_host: false,
            pause: None,
        }
    }
}

impl Backend for Fake {
    async fn settings(&mut self) -> Result<Settings> {
        let (host, zone) = self.state.lock().unwrap().clone();
        Ok(Settings::new(
            host,
            zone,
            vec!["UTC".into(), "Asia/Shanghai".into()],
        ))
    }

    async fn set_host(&mut self, host: &str) -> Result<()> {
        ensure!(!self.host_failure, "hostnamed unavailable");
        if !self.ignore_host {
            self.state.lock().unwrap().0 = host.to_owned();
        }
        Ok(())
    }

    async fn set_zone(&mut self, zone: &str) -> Result<()> {
        self.state.lock().unwrap().1 = zone.to_owned();
        if let Some((started, resume)) = &self.pause {
            started.notify_one();
            resume.notified().await;
        }
        Ok(())
    }
}

#[test]
fn revision_tracks_only_the_two_values_and_their_boundaries() {
    let revision = |h: &str, t: &str| Settings::new(h.into(), t.into(), vec![]).revision;
    let mut original = Settings::new("a".into(), "bc".into(), vec!["legacy".into()]);
    original.time = 0;
    assert_eq!(original.revision, revision("a", "bc"));
    assert_ne!(original.revision, revision("ab", "c"));
    assert_ne!(original.revision, revision("a", "different"));
    assert_ne!(original.revision, revision("new", "bc"));
}

#[tokio::test]
async fn concurrent_clients_have_one_winner_and_one_current_snapshot() {
    let vm = Fake::new();
    let rev = fetch(vm.clone()).await.unwrap().revision;
    let results = tokio::join!(
        update(vm.clone(), "first", "Asia/Shanghai", &rev),
        update(vm.clone(), "second", "UTC", &rev),
    );
    let (saved, stale) = match results {
        (Ok(saved), Err(stale)) | (Err(stale), Ok(saved)) => (saved, stale),
        other => panic!("Unexpected concurrent result: {other:?}"),
    };
    let Conflict(latest) = stale.downcast::<Conflict>().unwrap();
    assert_ne!(saved.revision, rev);
    assert_eq!(latest.revision, saved.revision);
    assert_eq!(latest.hostname, saved.hostname);
    assert_eq!(latest.timezone, saved.timezone);
    assert_eq!(latest.revision, fetch(vm).await.unwrap().revision);
}

#[tokio::test]
async fn external_changes_are_detected_before_writing_and_after_readback() {
    let mut vm = Fake::new();
    let rev = fetch(vm.clone()).await.unwrap().revision;
    vm.state.lock().unwrap().0 = "external".into();
    let err = update(vm.clone(), "other", "Asia/Shanghai", &rev)
        .await
        .unwrap_err();
    let Conflict(latest) = err.downcast::<Conflict>().unwrap();
    assert_eq!(latest.hostname, "external");
    assert_eq!(latest.timezone, "UTC");

    vm.ignore_host = true;
    let err = update(vm, "other", "UTC", &latest.revision)
        .await
        .unwrap_err();
    assert_eq!(err.downcast::<Conflict>().unwrap().0.hostname, "external");
}

#[tokio::test]
async fn hostname_failure_restores_timezone_and_revision() {
    let mut vm = Fake::new();
    vm.host_failure = true;
    let rev = fetch(vm.clone()).await.unwrap().revision;
    assert!(
        update(vm.clone(), "new-vm", "Asia/Shanghai", &rev)
            .await
            .is_err()
    );
    let restored = fetch(vm).await.unwrap();
    assert_eq!(restored.timezone, "UTC");
    assert_eq!(restored.revision, rev);
}

#[tokio::test]
async fn disconnect_keeps_write_lock_until_both_fields_are_committed() {
    let mut vm = Fake::new();
    let started = Arc::new(Notify::new());
    let resume = Arc::new(Notify::new());
    vm.pause = Some((started.clone(), resume.clone()));
    let writer = vm.clone();
    let rev = fetch(vm.clone()).await.unwrap().revision;
    let handler =
        tokio::spawn(async move { update(writer, "new-vm", "Asia/Shanghai", &rev).await });
    started.notified().await;
    handler.abort();
    assert!(handler.await.unwrap_err().is_cancelled());
    assert!(ACCESS.try_read().is_err());
    let client = tokio::spawn(fetch(vm));
    resume.notify_one();
    let saved = client.await.unwrap().unwrap();
    assert_eq!(saved.hostname, "new-vm");
    assert_eq!(saved.timezone, "Asia/Shanghai");
}
