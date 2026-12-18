use super::*;
use crate::trial::{Attempt, Event};
use std::sync::atomic::{AtomicUsize, Ordering};

static SERIAL: AtomicUsize = AtomicUsize::new(0);

struct Temp(std::path::PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "pianino-deployment-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn release(sequence: u64, byte: char) -> Verified {
    Verified {
        sequence,
        build: byte.to_string().repeat(40),
        length: 1024,
        package: byte.to_string().repeat(64),
        inventory: "e".repeat(64),
    }
}

fn accept(root: &Path, release: &Verified, nonce: u128) {
    let attempt = Attempt { pid: 17, nonce };
    for event in [Event::Started, Event::Ready] {
        trial::route(root, &release.package, Some((attempt, event))).unwrap();
    }
}

#[test]
fn two_successive_upgrades_and_rollback_preserve_the_sequence_floor() {
    let root = Temp::new();
    let [a, b, c, d] = [
        release(10, 'a'),
        release(20, 'b'),
        release(30, 'c'),
        release(40, 'd'),
    ];
    assert!(initialize(&root.0, &a).is_err());
    accept(&root.0, &a, 1);
    let initial = initialize(&root.0, &a).unwrap();
    assert_eq!(initial, initialize(&root.0, &a).unwrap());
    assert_eq!(initial.high_water, 10);
    assert_eq!(offer(&root.0, &a, &b).unwrap().current, a);
    let before = selection(&root.0).unwrap().unwrap();
    assert_eq!(offer(&root.0, &a, &b).unwrap(), before);
    assert_eq!(settle(&root.0).unwrap(), before);
    accept(&root.0, &b, 2);
    let upgraded = settle(&root.0).unwrap();
    assert_eq!(upgraded.current, b);
    assert_eq!(upgraded.previous, Some(a.clone()));
    assert_eq!(upgraded.high_water, 20);
    offer(&root.0, &b, &c).unwrap();
    accept(&root.0, &c, 3);
    let upgraded = settle(&root.0).unwrap();
    assert_eq!(upgraded.current, c);
    assert_eq!(upgraded.previous, Some(b.clone()));
    let restored = rollback(&root.0, &c, &b).unwrap();
    assert_eq!(restored.current, b);
    assert_eq!(restored.previous, Some(a.clone()));
    assert_eq!(restored.high_water, 30);
    assert!(offer(&root.0, &b, &c).is_err());
    let mut repackaged = c.clone();
    repackaged.sequence = 31;
    assert!(offer(&root.0, &b, &repackaged).is_err());
    repackaged.build = "f".repeat(40);
    assert!(offer(&root.0, &b, &repackaged).is_err());
    repackaged.package = "f".repeat(64);
    repackaged.sequence = 30;
    assert!(offer(&root.0, &b, &repackaged).is_err());
    assert_eq!(selection(&root.0).unwrap().unwrap(), restored);
    offer(&root.0, &b, &d).unwrap();
    accept(&root.0, &d, 4);
    assert_eq!(settle(&root.0).unwrap().current, d);
    assert_eq!(rollback(&root.0, &d, &b).unwrap().current, b);
    assert_eq!(rollback(&root.0, &b, &a).unwrap().current, a);
    assert_eq!(selection(&root.0).unwrap().unwrap().high_water, 40);
}

#[test]
fn two_confirmed_failures_consume_identity_without_changing_the_working_version() {
    let root = Temp::new();
    let (a, b, c) = (release(1, 'a'), release(2, 'b'), release(3, 'c'));
    accept(&root.0, &a, 1);
    initialize(&root.0, &a).unwrap();
    offer(&root.0, &a, &b).unwrap();
    for nonce in [11, 12] {
        let attempt = Attempt { pid: 18, nonce };
        trial::route(&root.0, &b.package, Some((attempt, Event::Started))).unwrap();
        let waiting = settle(&root.0).unwrap();
        assert_eq!(waiting.current, a);
        assert_eq!(waiting.pending, Some(b.clone()));
        assert!(offer(&root.0, &a, &c).is_err());
        trial::route(&root.0, &b.package, Some((attempt, Event::EarlyExit))).unwrap();
        let failed = settle(&root.0).unwrap();
        assert_eq!(failed.current, a);
        assert_eq!(failed.high_water, 2);
        assert_eq!(failed.pending.is_some(), nonce == 11);
    }
    assert!(offer(&root.0, &a, &b).is_err());
    assert!(initialize(&root.0, &a).is_err());
    assert_eq!(offer(&root.0, &a, &c).unwrap().pending, Some(c));
}

#[test]
fn identities_and_fallback_are_exact_and_unacknowledged_candidates_never_activate() {
    let root = Temp::new();
    let (a, b, c) = (release(1, 'a'), release(2, 'b'), release(3, 'c'));
    accept(&root.0, &a, 1);
    initialize(&root.0, &a).unwrap();
    assert!(offer(&root.0, &c, &b).is_err());
    offer(&root.0, &a, &b).unwrap();
    assert!(rollback(&root.0, &b, &a).is_err());
    assert_eq!(settle(&root.0).unwrap().current, a);
    accept(&root.0, &b, 2);
    settle(&root.0).unwrap();
    let before = selection(&root.0).unwrap().unwrap();
    for field in ["sequence", "build", "length", "package", "inventory"] {
        let mut wrong = a.clone();
        match field {
            "sequence" => wrong.sequence = 2,
            "build" => wrong.build = c.build.clone(),
            "length" => wrong.length += 1,
            "package" => wrong.package = c.package.clone(),
            _ => wrong.inventory = "f".repeat(64),
        }
        assert!(rollback(&root.0, &b, &wrong).is_err(), "{field}");
    }
    assert_eq!(selection(&root.0).unwrap().unwrap(), before);
}

#[test]
fn lost_post_receipt_selection_is_recovered_without_relaunching_the_trial() {
    let root = Temp::new();
    let (a, b) = (release(1, 'a'), release(2, 'b'));
    accept(&root.0, &a, 1);
    initialize(&root.0, &a).unwrap();
    offer(&root.0, &a, &b).unwrap();
    accept(&root.0, &b, 2);
    // Simulate an interrupted helper after PNREADY1 was durably accepted but
    // before its selection append. A restart reads the existing actual trial.
    fs::write(root.0.join("current-999-0.pending"), b"partial append").unwrap();
    assert_eq!(selection(&root.0).unwrap().unwrap().current, a);
    let resumed = settle(&root.0).unwrap();
    assert_eq!(resumed.current, b);
    assert_eq!(resumed.records, 3);
    assert_eq!(settle(&root.0).unwrap(), resumed);
    assert_eq!(
        trial::last_attempt(&root.0, &b.package)
            .unwrap()
            .unwrap()
            .nonce,
        2
    );
}

#[test]
fn malformed_or_partial_state_never_reopens_the_legacy_update_path() {
    let root = Temp::new();
    let a = release(1, 'a');
    accept(&root.0, &a, 1);
    assert!(!present(&root.0).unwrap());
    fs::write(root.0.join(ENABLED), b"PNDEPLOY1\n").unwrap();
    assert!(present(&root.0).unwrap());
    assert!(initialize(&root.0, &a).is_err());
    fs::write(root.0.join(ENABLED), frame(0, Action::Initialize, &a)).unwrap();
    fs::write(root.0.join(name(0)), frame(0, Action::Initialize, &a)).unwrap();
    assert_eq!(selection(&root.0).unwrap().unwrap().current, a);
    let initial = fs::read(root.0.join(name(0))).unwrap();
    for raw in [
        b"torn".to_vec(),
        initial.iter().copied().take(initial.len() - 1).collect(),
        String::from_utf8(initial.clone())
            .unwrap()
            .replace("PNDEPLOY1", "PNDEPLOY2")
            .into_bytes(),
        String::from_utf8(initial.clone())
            .unwrap()
            .replace(" 0 ", " 00 ")
            .into_bytes(),
        String::from_utf8(initial.clone())
            .unwrap()
            .replace('\n', "\r\n")
            .into_bytes(),
    ] {
        fs::write(root.0.join(name(0)), raw).unwrap();
        assert!(present(&root.0).unwrap());
        assert!(selection(&root.0).is_err());
    }
    fs::write(root.0.join(name(0)), &initial).unwrap();
    fs::write(
        root.0.join(name(2)),
        frame(2, Action::Offer, &release(2, 'b')),
    )
    .unwrap();
    assert!(selection(&root.0).is_err());
    fs::remove_file(root.0.join(name(2))).unwrap();
    fs::write(
        root.0.join(name(1)),
        frame(1, Action::Activate, &release(2, 'b')),
    )
    .unwrap();
    assert!(selection(&root.0).is_err());
    fs::remove_file(root.0.join(name(1))).unwrap();
    fs::remove_file(root.0.join(ENABLED)).unwrap();
    assert!(present(&root.0).is_err());
    assert!(initialize(&root.0, &a).is_err());
}

#[test]
fn interrupted_initial_intent_resumes_only_the_same_reauthenticated_release() {
    let root = Temp::new();
    let (a, b) = (release(1, 'a'), release(2, 'b'));
    accept(&root.0, &a, 1);
    accept(&root.0, &b, 2);
    let intent = frame(0, Action::Initialize, &a);
    fs::write(root.0.join(ENABLED), &intent).unwrap();
    fs::write(
        root.0.join("current-999-0.pending"),
        b"incomplete-first-record",
    )
    .unwrap();
    assert!(present(&root.0).unwrap());
    assert!(initialization_pending(&root.0).unwrap());
    assert!(selection(&root.0).is_err());
    assert!(initialize(&root.0, &b).is_err());
    assert_eq!(fs::read(root.0.join(ENABLED)).unwrap(), intent.as_bytes());
    assert!(!root.0.join(name(0)).exists());
    let resumed = initialize(&root.0, &a).unwrap();
    assert_eq!(resumed.current, a);
    assert_eq!(resumed.records, 1);
    assert!(!initialization_pending(&root.0).unwrap());
    assert_eq!(initialize(&root.0, &a).unwrap(), resumed);
    assert_eq!(fs::read(root.0.join(ENABLED)).unwrap(), intent.as_bytes());
    assert_eq!(fs::read(root.0.join(name(0))).unwrap(), intent.as_bytes());
}

#[test]
fn existing_pair_selection_requires_a_separate_explicit_transition() {
    let root = Temp::new();
    let a = release(1, 'a');
    accept(&root.0, &a, 1);
    fs::write(root.0.join("selection"), b"existing legacy selection\n").unwrap();
    assert!(initialize(&root.0, &a).is_err());
    assert!(!present(&root.0).unwrap());
    assert_eq!(
        fs::read(root.0.join("selection")).unwrap(),
        b"existing legacy selection\n"
    );
}
