use super::model::*;
#[cfg(not(windows))]
use crate::manifest::Verified;
#[cfg(windows)]
use crate::signed::Verified;
use crate::{deployment::Selection, trial::Route};

fn release(sequence: u64) -> Verified {
    Verified {
        sequence,
        build: format!("{sequence:040x}"),
        length: 1234,
        package: format!("{sequence:064x}"),
        inventory: format!("{:064x}", sequence + 100),
    }
}

fn identity() -> Identity {
    Identity {
        anchor: "a".repeat(64),
        profile: "0043003a005c00500072006f00660069006c0065".into(),
        first: release(1).package,
        launcher: "c".repeat(64),
    }
}

#[test]
fn setup_identity_is_versioned_exact_and_binds_profile_initial_release_and_launcher() {
    let value = identity();
    assert_eq!(Identity::parse(value.frame().as_bytes()).unwrap(), value);
    for changed in [
        value.frame().replace("PNSETUP1", "PNSETUP2"),
        value.frame().replace('\n', "\r\n"),
        format!("{}\n", value.frame()),
        value.frame().trim_end().into(),
        value.frame().replace(&value.anchor, &"A".repeat(64)),
        value.frame().replace(&value.profile, "004"),
        value.frame().replace(&value.profile, ""),
        value.frame().replace(&value.launcher, "key-from-package"),
    ] {
        assert!(Identity::parse(changed.as_bytes()).is_err());
    }
}

#[test]
fn setup_plans_preserve_manual_retry_monotonic_update_and_explicit_rollback_boundary() {
    let first = release(1);
    let mut state = Snapshot::default();
    assert_eq!(action(&state, &first), Ok(Action::First));
    state.identity = Some(identity());
    assert!(action(&state, &release(2)).is_err());
    state.route = Route::RetryManually;
    assert_eq!(action(&state, &first), Ok(Action::RetryFirst));
    state.route = Route::Waiting;
    assert!(action(&state, &first).is_err());
    state.route = Route::Accepted;
    state.initialization_pending = true;
    assert_eq!(action(&state, &first), Ok(Action::Initialize));
    state.route = Route::Previous;
    assert!(action(&state, &first).is_err());

    state.initialization_pending = false;
    state.route = Route::Accepted;
    state.selection = Some(Selection {
        current: first.clone(),
        previous: None,
        pending: None,
        high_water: 2,
        records: 4,
    });
    assert!(action(&state, &first).is_err());
    assert!(action(&state, &release(2)).is_err());
    assert_eq!(action(&state, &release(3)), Ok(Action::Offer));
    let mut resequenced = release(3);
    resequenced.build = first.build;
    assert!(action(&state, &resequenced).is_err());
    state.selection.as_mut().unwrap().pending = Some(release(3));
    assert!(action(&state, &release(4)).is_err());
    for (route, expected) in [
        (Route::Trial, Action::Continue),
        (Route::RetryManually, Action::RetryUpdate),
        (Route::Accepted, Action::Settle),
        (Route::Previous, Action::Settle),
    ] {
        state.route = route;
        assert_eq!(action(&state, &release(3)), Ok(expected));
    }
}

#[test]
fn setup_confirmation_cannot_apply_to_a_changed_identity_or_selection() {
    let before = Snapshot {
        identity: Some(identity()),
        committed: true,
        selection: Some(Selection {
            current: release(1),
            previous: None,
            pending: None,
            high_water: 1,
            records: 1,
        }),
        route: Route::Accepted,
        initialization_pending: false,
    };
    assert_eq!(fresh(&before, &before), Ok(()));
    let mut changed = before.clone();
    changed.identity.as_mut().unwrap().profile.push_str("0058");
    assert!(fresh(&before, &changed).is_err());
    changed = before.clone();
    changed.selection.as_mut().unwrap().pending = Some(release(2));
    assert!(fresh(&before, &changed).is_err());
    changed = before.clone();
    changed.selection.as_mut().unwrap().high_water = 2;
    assert!(fresh(&before, &changed).is_err());
    changed = before.clone();
    changed.route = Route::Waiting;
    assert!(fresh(&before, &changed).is_err());
}

#[test]
fn setup_recovery_verifies_the_release_selected_by_actual_settle() {
    use crate::{
        deployment,
        trial::{self, Attempt, Event},
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    for accepted in [true, false] {
        let root = std::env::temp_dir().join(format!(
            "pianino-setup-settle-{}-{stamp}-{accepted}",
            std::process::id()
        ));
        std::fs::create_dir(&root).unwrap();
        let (a, b) = (release(1), release(2));
        let first = Attempt { pid: 1, nonce: 1 };
        trial::route(&root, &a.package, Some((first, Event::Started))).unwrap();
        trial::route(&root, &a.package, Some((first, Event::Ready))).unwrap();
        deployment::initialize(&root, &a).unwrap();
        deployment::offer(&root, &a, &b).unwrap();
        for number in 2..if accepted { 3 } else { 4 } {
            let attempt = Attempt {
                pid: number,
                nonce: u128::from(number),
            };
            trial::route(&root, &b.package, Some((attempt, Event::Started))).unwrap();
            trial::route(
                &root,
                &b.package,
                Some((
                    attempt,
                    if accepted {
                        Event::Ready
                    } else {
                        Event::EarlyExit
                    },
                )),
            )
            .unwrap();
        }
        // Simulate interruption after the durable reply, before Activate/Reject.
        let before = deployment::selection(&root).unwrap().unwrap();
        assert_eq!(before.current, a);
        assert_eq!(before.pending, Some(b.clone()));
        let route = trial::route(&root, &b.package, None).unwrap();
        let verified = recovery_release(&before, Some(route)).clone();
        let after = deployment::settle(&root).unwrap();
        assert_eq!(after.current, verified);
        assert_eq!(after.current, if accepted { b } else { a });
        assert!(after.pending.is_none());
        assert_eq!(after.high_water, 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}
