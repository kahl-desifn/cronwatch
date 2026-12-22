//! The rule that decides a job has gone quiet, and the store that remembers it.

use cronwatch::check::{AlertBody, Check};
use cronwatch::store::Store;

fn check() -> Check {
    Check {
        id: "backup".into(),
        name: "Nightly backup".into(),
        period_seconds: 60,
        grace_seconds: 10,
        webhook: "http://127.0.0.1:9/hook".into(),
        last_ping: Some(1_000),
        last_alert: None,
    }
}

#[test]
fn a_job_is_late_only_after_its_period_plus_grace() {
    let check = check();
    assert!(!check.is_late(1_000));
    assert!(!check.is_late(1_070), "70s is inside 60+10");
    assert!(check.is_late(1_071), "71s is past the deadline");
    assert_eq!(check.deadline(), 70);
}

#[test]
fn a_check_that_never_pinged_is_not_late_yet() {
    let mut check = check();
    check.last_ping = None;
    assert!(!check.is_late(9_999));
    assert!(!check.alert_due(9_999));
    assert_eq!(check.silence_seconds(9_999), None);
}

#[test]
fn an_alert_is_sent_once_per_silence() {
    let mut check = check();
    assert!(check.alert_due(1_100), "late and never alerted");
    check.last_alert = Some(1_100);
    assert!(!check.alert_due(1_200), "already alerted for this silence");
    check.last_ping = Some(1_150);
    assert!(!check.alert_due(1_160), "a fresh ping restarts the clock");
    assert!(check.alert_due(1_300), "and the next silence alerts again");
}

#[test]
fn the_alert_body_reads_like_a_sentence() {
    let body = AlertBody::for_check(&check(), 1_100);
    assert_eq!(body.id, "backup");
    assert_eq!(body.silence_seconds, 100);
    assert!(body.text.contains("Nightly backup"), "text: {}", body.text);
    assert!(body.text.contains("100s"));
}

#[test]
fn state_survives_reopening_the_database() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("cronwatch.db");
    {
        let store = Store::open(&path).expect("open");
        store.upsert(&check()).expect("upsert");
        assert!(store.ping("backup", 5_000).expect("ping"));
    }
    let store = Store::open(&path).expect("reopen");
    let loaded = store.get("backup").expect("get").expect("check");
    assert_eq!(
        loaded.last_ping,
        Some(5_000),
        "the ping survived the restart"
    );
    assert_eq!(loaded.period_seconds, 60);
}

#[test]
fn pinging_an_unknown_id_reports_nothing_changed() {
    let store = Store::in_memory().expect("store");
    assert!(!store.ping("nothing", 1).expect("ping"));
    assert!(store.get("nothing").expect("get").is_none());
}

#[test]
fn updating_a_check_keeps_its_history() {
    let store = Store::in_memory().expect("store");
    let mut check = check();
    store.upsert(&check).expect("insert");
    store.ping("backup", 2_000).expect("ping");
    check.name = "Renamed".into();
    check.period_seconds = 120;
    store.upsert(&check).expect("update");
    let loaded = store.get("backup").expect("get").expect("check");
    assert_eq!(loaded.name, "Renamed");
    assert_eq!(loaded.period_seconds, 120);
    assert_eq!(
        loaded.last_ping,
        Some(2_000),
        "history is not reset by an edit"
    );
}
