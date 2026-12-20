//! State-only checks; no windows, filesystem writes or helper execution.
use super::*;
use std::{sync::mpsc, time::Duration};

const MANIFEST: &str = include_str!(
    "../../../../../progress/studio-3187-20261219-j/native/draft-bridge-v2/v2-valid/archive/draft.manifest"
);

fn plan(manifest: &str) -> Plan {
    let digest: String = pianino_midi::project_file::sha256(manifest.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Plan::parse(&format!(
        "{manifest}Черновики SHA-256: {digest}\nТолько предложение. Источник не изменён.\n"
    ))
    .unwrap()
}

fn panel(manifest: &str, staged: bool) -> Panel {
    Panel {
        draft: true,
        epoch: 41,
        done: staged,
        from: Some(PathBuf::from("source")),
        to: Some(PathBuf::from("destination")),
        drafts: State {
            plan: Some(plan(manifest)),
            archive: staged.then(|| PathBuf::from("checked-archive")),
            ..State::default()
        },
        ..Panel::default()
    }
}

fn hold(panel: &mut Panel, phase: Phase) -> mpsc::Sender<()> {
    let (release, wait) = mpsc::channel();
    let outcome = match phase {
        Phase::List => Outcome::Listed(
            Index::from_bytes(pianino_neon::history_transfer::IndexKind::Primary, b"[]").unwrap(),
        ),
        Phase::Inspect => Outcome::Inspected {
            path: PathBuf::from("checked-archive"),
            archive: Archive::parse_report(&Archive::report(MANIFEST.as_bytes(), None).unwrap())
                .unwrap(),
        },
        Phase::Plan => Outcome::Planned(plan(MANIFEST)),
        Phase::Stage => Outcome::Staged(PathBuf::from("checked-archive")),
        Phase::Open => Outcome::Open {
            path: PathBuf::from("working.pianino"),
            bytes: Vec::new(),
            digest: [0; 32],
        },
    };
    panel.drafts.job = Some(Job {
        epoch: panel.epoch,
        phase,
        task: std::thread::spawn(move || {
            wait.recv_timeout(Duration::from_secs(5))
                .expect("test did not release worker");
            Ok(outcome)
        }),
    });
    release
}

#[test]
fn cancelled_read_keeps_its_worker_until_drain_and_invalidates_the_captured_epoch() {
    for phase in [Phase::List, Phase::Inspect, Phase::Plan, Phase::Open] {
        let mut p = panel(MANIFEST, phase == Phase::Open);
        p.history = phase == Phase::List;
        p.archived = phase == Phase::Inspect;
        if phase == Phase::Open {
            p.choose_draft(13);
        }
        let release = hold(&mut p, phase);
        let epoch = p.epoch;
        let worker = p.drafts.job.as_ref().unwrap().task.thread().id();
        assert!(p.busy() && p.drafts.cancellable() && p.enabled(9));
        assert!((0..26).filter(|&key| key != 9).all(|key| !p.enabled(key)));
        p.cancel_draft();
        assert_ne!(p.epoch, epoch);
        assert!(p.drafts.cancelled && p.busy());
        assert!(!p.ready() && !p.done);
        assert!(p.drafts.plan.is_none() && p.drafts.archive.is_none());
        assert!(p.drafts.selected.is_none());
        assert_eq!(p.drafts.job.as_ref().unwrap().task.thread().id(), worker);
        // Repeated cancellation cannot abandon the old reader and admit a new one.
        p.cancel_draft();
        assert_eq!(p.drafts.job.as_ref().unwrap().task.thread().id(), worker);
        assert!(p.busy());
        release.send(()).unwrap();
        let job = p.drafts.job.take().unwrap();
        assert_ne!(job.epoch, p.epoch);
        assert!(job.task.join().unwrap().is_ok());
        assert!(!p.busy() && !p.ready());
        assert!(p.drafts.plan.is_none() && p.drafts.selected.is_none());
    }
}

#[test]
fn pending_writer_cannot_be_cancelled_or_superseded_by_an_enabled_control() {
    let mut p = panel(MANIFEST, false);
    let before = p.drafts.plan.clone();
    let epoch = p.epoch;
    let release = hold(&mut p, Phase::Stage);
    let worker = p.drafts.job.as_ref().unwrap().task.thread().id();
    assert!(!p.drafts.cancellable());
    assert!((0..26).all(|key| !p.enabled(key)));
    p.cancel_draft();
    assert_eq!(p.epoch, epoch);
    assert_eq!(p.drafts.plan, before);
    assert!(!p.drafts.cancelled);
    assert_eq!(p.drafts.job.as_ref().unwrap().task.thread().id(), worker);
    release.send(()).unwrap();
    let job = p.drafts.job.take().unwrap();
    assert_eq!(job.epoch, p.epoch);
    assert!(job.task.join().unwrap().is_ok());
}

#[test]
fn source_or_destination_reset_discards_the_previous_proposal_and_open_choice() {
    for change_source in [true, false] {
        for staged in [false, true] {
            let mut p = panel(MANIFEST, staged);
            if staged {
                p.choose_draft(6);
            }
            assert_eq!(p.ready(), !staged);
            let epoch = p.epoch;
            // Both folder pickers use this reset boundary before replacing a path.
            p.reset();
            if change_source {
                p.from = Some(PathBuf::from("new-source"));
            } else {
                p.to = Some(PathBuf::from("new-destination"));
            }
            assert_ne!(p.epoch, epoch);
            assert!(!p.ready() && !p.done && !p.failed);
            assert!(p.drafts.plan.is_none() && p.drafts.archive.is_none());
            assert!(p.drafts.selected.is_none() && !p.enabled(11));
            assert!((6..=8).chain(13..=15).all(|key| !p.enabled(key)));
        }
    }
}

#[test]
fn members_require_checked_archive_and_explicit_choice_before_open() {
    let mut p = panel(MANIFEST, false);
    assert!(p.ready());
    assert!(p.drafts.selected.is_none() && !p.enabled(11));
    assert!((6..=8).chain(13..=15).all(|key| !p.enabled(key)));
    p.choose_draft(6);
    assert!(p.drafts.selected.is_none());
    p.drafts.archive = Some(PathBuf::from("checked-archive"));
    p.done = true;
    assert!(!p.ready() && !p.enabled(11));
    for (key, available) in [
        (6, true),
        (7, false),
        (8, true),
        (13, true),
        (14, false),
        (15, false),
    ] {
        assert_eq!(p.enabled(key), available);
        assert!(!p.chosen(key));
    }
    let epoch = p.epoch;
    p.choose_draft(13);
    assert_eq!(p.drafts.selected, Some(13));
    assert!(p.enabled(11) && p.chosen(13));
    assert_ne!(p.epoch, epoch);
    assert_eq!(p.drafts.project(13).unwrap().name, "backup.pianino");
}

#[test]
fn damaged_primary_never_selects_an_available_backup_automatically() {
    let manifest = MANIFEST
        .split_inclusive('\n')
        .filter(|line| {
            !line.starts_with("file=primary.pianino;")
                && !line.starts_with("file=primary-midi.pianino;")
        })
        .collect::<String>()
        .replace("primary=converted-separate-midi", "primary=review-envelope")
        .replace("primary.editor=legacy-text-v1", "primary.editor=none")
        .replace("primary.markers=matched", "primary.markers=unavailable")
        .replace("primary.manual-count=1", "primary.manual-count=0");
    let mut p = panel(&manifest, true);
    assert!((6..=8).all(|key| !p.enabled(key)));
    assert!(p.enabled(13));
    assert!(!p.enabled(11) && p.drafts.selected.is_none());
    p.choose_draft(6);
    assert!(!p.enabled(11) && p.drafts.selected.is_none());
    p.choose_draft(13);
    assert!(p.enabled(11));
    assert_eq!(p.drafts.selected, Some(13));
    p.error("Содержимое архива изменилось".into());
    assert!(p.drafts.selected.is_none() && p.drafts.archive.is_none());
    assert!(!p.enabled(11) && p.failed);
}
