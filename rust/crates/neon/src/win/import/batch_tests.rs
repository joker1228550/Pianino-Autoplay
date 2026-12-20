//! Product-state checks for the basket's bounded ownership and confirmation.
use super::*;
use std::{sync::mpsc, time::Duration};

const MANIFEST: &str = include_str!(
    "../../../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/draft.manifest"
);

fn archive(id: u8) -> Archive {
    let mut archive =
        Archive::parse_report(&Archive::report(MANIFEST.as_bytes(), None).unwrap()).unwrap();
    archive.plan.digest = hex(&[id; 32]);
    archive
}

fn select(state: &mut State, id: u8, choices: &[usize]) -> PathBuf {
    let path = PathBuf::from(format!("C:/archives/{id}"));
    state.inspected = Some((path.clone(), archive(id)));
    state.picked = [false; 6];
    for choice in choices {
        state.picked[*choice] = true;
    }
    path
}

fn planned(panel: &mut Panel) -> Plan {
    let path = select(&mut panel.batch_state, 1, &[0]);
    panel.batch_state.add(&path).unwrap();
    let plan = Plan {
        base_plan: [2; 32],
        revision: [3; 32],
        selections: panel.batch_state.selections(),
    };
    plan.encode().unwrap();
    panel.batch_state.plan = Some(plan.clone());
    plan
}

#[test]
fn batch_mode_starts_without_implicit_project_selection_or_profile_activation() {
    let mut panel = Panel::default();
    assert!(panel.visible(26) && panel.enabled(26));
    let revision = panel.epoch;
    panel.toggle_batch();
    assert!(panel.batch_mode() && !panel.draft && !panel.history_mode() && !panel.archive_mode());
    assert_ne!(panel.epoch, revision);
    assert!(!panel.ready() && !panel.done && !panel.enabled(10) && !panel.enabled(11));
    assert!(panel.batch_state.items.is_empty());
    assert_eq!(panel.id(26), "import.batch_mode");
    assert_eq!(panel.focus, 27);
}

#[test]
fn archive_members_need_explicit_ticks_and_duplicate_refusal_is_atomic() {
    let mut state = State::default();
    let path = select(&mut state, 1, &[]);
    assert!(state.add(&path).is_err());
    assert!(state.items.is_empty());
    assert!(state.project(28).is_some() && state.project(30).is_some());
    assert!(state.project(29).is_none());
    state.picked[0] = true;
    state.add(&path).unwrap();
    assert_eq!(state.items.len(), 1);
    assert!(!state.picked.iter().any(|picked| *picked));
    state.picked[0] = true;
    state.picked[2] = true;
    assert!(state.add(&path).is_err());
    assert_eq!(
        state.items.len(),
        1,
        "a duplicate must not partially add other choices"
    );
}

#[test]
fn equal_project_bytes_from_distinct_archives_keep_separate_provenance() {
    let mut state = State::default();
    for id in [1, 2] {
        let path = select(&mut state, id, &[0]);
        state.add(&path).unwrap();
    }
    assert_eq!(state.items.len(), 2);
    assert_eq!(
        state.items[0].selection.project,
        state.items[1].selection.project
    );
    assert_ne!(
        state.items[0].selection.archive,
        state.items[1].selection.archive
    );
    assert_eq!(state.archives(), vec![[1; 32], [2; 32]]);
    let path = select(&mut state, 1, &[2]);
    state.add(&path).unwrap();
    assert_eq!(
        state
            .items
            .iter()
            .map(|item| item.selection.member.as_str())
            .collect::<Vec<_>>(),
        vec!["primary.pianino", "primary-midi.pianino", "primary.pianino"]
    );
    let args = state.arguments();
    assert_eq!(args.len(), 6);
    assert_eq!(args[2], "primary.pianino,primary-midi.pianino");
    assert_eq!(args[5], "primary.pianino");
}

#[test]
fn equal_archive_digest_cannot_redirect_the_previous_path_owner() {
    let mut state = State::default();
    let path = select(&mut state, 1, &[0]);
    state.add(&path).unwrap();
    let redirected = PathBuf::from("C:/other-copy");
    state.inspected = Some((redirected.clone(), archive(1)));
    state.picked[2] = true;
    assert!(state.add(&redirected).is_err());
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].path, path);
}

#[test]
fn basket_rejects_ninth_archive_and_excess_selected_bytes_without_partial_changes() {
    let mut state = State::default();
    for id in 1..=8 {
        let path = select(&mut state, id, &[0]);
        state.add(&path).unwrap();
    }
    let before = state.selections();
    let path = select(&mut state, 9, &[0]);
    assert!(state.add(&path).is_err());
    assert_eq!(state.selections(), before);
    let mut too_large = State::default();
    let path = select(&mut too_large, 1, &[0]);
    too_large
        .inspected
        .as_mut()
        .unwrap()
        .1
        .plan
        .projects
        .iter_mut()
        .find(|project| project.name == "primary.pianino")
        .unwrap()
        .bytes = MAX_SELECTED_BYTES + 1;
    assert!(too_large.add(&path).is_err());
    assert!(too_large.items.is_empty());
}

#[test]
fn changed_inputs_revoke_both_plan_and_ready_session_without_losing_the_basket() {
    let mut panel = Panel {
        batched: true,
        ..Panel::default()
    };
    let plan = planned(&mut panel);
    let native = [4; 32];
    let applied = pianino_midi::project_file::sha256(&plan.applied_manifest(native).unwrap());
    panel.batch_state.session = Some((
        PathBuf::from("C:/profile"),
        SessionReceipt {
            plan,
            native,
            applied,
        },
    ));
    panel.done = true;
    let revision = panel.epoch;
    panel.batch_changed();
    assert_ne!(panel.epoch, revision);
    assert!(panel.batch_state.plan.is_none() && panel.batch_state.session.is_none());
    assert!(!panel.done && !panel.enabled(11) && !panel.ready());
    assert_eq!(panel.batch_state.items.len(), 1);
}

#[test]
fn cancelled_reader_is_retained_until_drain_but_cannot_publish_a_late_plan() {
    let mut panel = Panel {
        batched: true,
        ..Panel::default()
    };
    let plan = planned(&mut panel);
    let (send, receive) = mpsc::channel();
    panel.batch_state.job = Some(Job {
        epoch: panel.epoch,
        phase: Phase::Plan,
        task: std::thread::spawn(move || {
            receive.recv_timeout(Duration::from_secs(5)).unwrap();
            Ok(Outcome::Plan(plan))
        }),
    });
    let old = panel.epoch;
    assert!(panel.enabled(9));
    assert!(
        (0..43)
            .filter(|key| *key != 9)
            .all(|key| !panel.enabled(key))
    );
    panel.cancel_batch();
    assert!(panel.busy() && panel.batch_state.cancelled);
    assert_ne!(old, panel.epoch);
    assert!(panel.batch_state.plan.is_none());
    send.send(()).unwrap();
    let job = panel.batch_state.job.take().unwrap();
    assert_ne!(job.epoch, panel.epoch);
    assert!(job.task.join().unwrap().is_ok());
    assert!(!panel.ready());
}

#[test]
fn writer_and_child_window_cannot_be_cancelled_or_replaced_by_a_second_action() {
    for phase in [Phase::Create, Phase::Launch] {
        let mut panel = Panel {
            batched: true,
            ..Panel::default()
        };
        let (send, receive) = mpsc::channel();
        panel.batch_state.job = Some(Job {
            epoch: panel.epoch,
            phase,
            task: std::thread::spawn(move || {
                receive.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(Outcome::Closed)
            }),
        });
        let epoch = panel.epoch;
        assert!((0..43).all(|key| !panel.enabled(key)));
        panel.cancel_batch();
        assert_eq!(panel.epoch, epoch);
        assert!(panel.busy());
        send.send(()).unwrap();
        assert!(
            panel
                .batch_state
                .job
                .take()
                .unwrap()
                .task
                .join()
                .unwrap()
                .is_ok()
        );
    }
}
