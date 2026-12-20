use super::super::tests::{Fixture, ID};
use super::*;

fn result() -> Analysis {
    let notes = [pianino_recognition::Note {
        start: 0.0,
        end: 0.05,
        pitch: 60,
        velocity: 70,
    }];
    Analysis::Notes {
        samples: 2205,
        notes: 1,
        midi: writer::basic(&notes, 0.1).unwrap(),
    }
}

fn contains(root: &Path, values: &[&str]) -> recognition_status::Inspection {
    let report = inspect(root).unwrap();
    for value in values {
        assert!(
            report.text.contains(value),
            "missing {value:?}: {}",
            report.text
        );
    }
    report
}

#[test]
fn recorded_attempts_follow_queue_transitions_without_promoting_pending_to_success() {
    let f = Fixture::new();
    contains(
        &f.queue,
        &["attempts=1\n", "current.queued=1\n", "recorded.ready=0\n"],
    );
    cancel(&f.queue, ID, 1).unwrap();
    retry(&f.queue, ID, 1).unwrap();
    contains(
        &f.queue,
        &[
            "attempts=2\n",
            "recorded.cancelled=1\n",
            "current.queued=1\n",
        ],
    );
    let job = Queue::open(&f.queue).unwrap().job(ID).unwrap();
    let a = Attempt::open(&job, 2).unwrap();
    a.mark("started").unwrap();
    contains(
        &f.queue,
        &["current.running-or-interrupted=1\n", "recorded.ready=0\n"],
    );
    fs::write(
        a.path.join("cancel.manifest.pending"),
        b"unfinished-local-metadata",
    )
    .unwrap();
    contains(
        &f.queue,
        &["pending-publications=1\n", "current.cancel-requested=1\n"],
    );
    fs::remove_file(a.path.join("cancel.manifest.pending")).unwrap();
    recover(&f.queue, ID, 2).unwrap();
    retry(&f.queue, ID, 2).unwrap();
    assert_eq!(
        run_with(&f.queue, ID, 3, |_, _| Analysis::Empty { samples: 2205 }).unwrap(),
        Phase::NoNotes
    );
    contains(
        &f.queue,
        &[
            "attempts=3\n",
            "recorded.interrupted=1\n",
            "recorded.no-notes=1\n",
            "current.no-notes=1\n",
        ],
    );
}

#[test]
fn ready_receipt_is_not_claimed_as_payload_integrity_and_missing_data_stays_visible() {
    let f = Fixture::new();
    run_with(&f.queue, ID, 1, |_, _| result()).unwrap();
    let job = Queue::open(&f.queue).unwrap().job(ID).unwrap();
    let a = Attempt::open(&job, 1).unwrap();
    let midi = a.path.join(TRANSCRIPTION);
    let original = fs::read(&midi).unwrap();
    let mut corrupt = original.clone();
    corrupt[0] ^= 1;
    fs::write(&midi, corrupt).unwrap();
    let private = b"PN_PRIVATE_SONG_URL_COOKIE";
    let mut input = fs::read(job.path.join("input.wav")).unwrap();
    input[..private.len()].copy_from_slice(private);
    fs::write(job.path.join("input.wav"), &input).unwrap();
    let report = contains(
        &f.queue,
        &[
            "recorded.ready=1\n",
            "result-integrity=not-inspected\n",
            "input-integrity=not-inspected\n",
            "readiness=not-authorized\n",
        ],
    );
    for forbidden in [
        ID,
        f.root.to_str().unwrap(),
        std::str::from_utf8(private).unwrap(),
        &hex(&sha256(&f.bytes)),
    ] {
        assert!(!report.text.contains(forbidden));
    }
    assert!(check_result(&f.queue, ID, 1).is_err());
    fs::remove_file(&midi).unwrap();
    fs::write(job.path.join("input.wav"), b"short").unwrap();
    contains(
        &f.queue,
        &[
            "results.missing=1\n",
            "inputs.size-mismatch=1\n",
            "recorded.ready=1\n",
        ],
    );
    assert_eq!(fs::read(job.path.join("input.wav")).unwrap(), b"short");
}

#[test]
fn metadata_binding_changes_when_redacted_public_totals_do_not() {
    let f = Fixture::new();
    let before = inspect(&f.queue).unwrap();
    let job = Queue::open(&f.queue).unwrap().job(ID).unwrap();
    let a = Attempt::open(&job, 1).unwrap();
    let mut changed = job.spec.clone();
    changed.input[0] ^= 1;
    let bytes = changed.encode();
    fs::write(job.path.join("job.manifest"), &bytes).unwrap();
    fs::write(
        a.path.join("queued.manifest"),
        marker(sha256(&bytes), 1, "queued"),
    )
    .unwrap();
    let after = inspect(&f.queue).unwrap();
    assert_eq!(before.text, after.text);
    assert_ne!(before.binding, after.binding);
    assert_eq!(after.binding.len(), 32);
}

#[test]
fn incomplete_and_failed_outcomes_preserve_real_recorded_semantics() {
    let f = Fixture::new();
    let job = Queue::open(&f.queue).unwrap().job(ID).unwrap();
    let a = Attempt::open(&job, 1).unwrap();
    let queued = fs::read(a.path.join("queued.manifest")).unwrap();
    fs::remove_file(a.path.join("queued.manifest")).unwrap();
    fs::write(a.path.join("queued.manifest.pending"), b"partial").unwrap();
    contains(
        &f.queue,
        &[
            "recorded.preparation-incomplete=1\n",
            "pending-publications=1\n",
        ],
    );
    fs::write(a.path.join(TRANSCRIPTION), b"orphan").unwrap();
    assert!(inspect(&f.queue).is_err());
    fs::remove_file(a.path.join(TRANSCRIPTION)).unwrap();
    fs::remove_file(a.path.join("queued.manifest.pending")).unwrap();
    fs::write(a.path.join("queued.manifest"), queued).unwrap();
    run_with(&f.queue, ID, 1, |_, _| Analysis::Failed).unwrap();
    contains(
        &f.queue,
        &[
            "recorded.failed=1\n",
            "current.failed=1\n",
            "recorded.ready=0\n",
        ],
    );
}

#[test]
fn corrupt_conflicting_and_oversized_metadata_refuse_the_complete_report() {
    let f = Fixture::new();
    let job = Queue::open(&f.queue).unwrap().job(ID).unwrap();
    let a = Attempt::open(&job, 1).unwrap();
    let path = a.path.join("queued.manifest");
    let original = fs::read(&path).unwrap();
    for invalid in [b"unknown state".to_vec(), vec![b'x'; 4097]] {
        fs::write(&path, invalid).unwrap();
        assert!(inspect(&f.queue).is_err());
    }
    fs::write(&path, original).unwrap();
    cancel(&f.queue, ID, 1).unwrap();
    let outcome = fs::read(a.path.join("outcome.manifest")).unwrap();
    fs::write(a.path.join("recovered.manifest"), outcome).unwrap();
    assert!(inspect(&f.queue).is_err());
}

#[test]
fn bounded_inventory_refuses_excess_and_nonsequential_attempts() {
    let f = Fixture::new();
    let job = Queue::open(&f.queue).unwrap().job(ID).unwrap();
    fs::create_dir(job.path.join("attempts/00000003")).unwrap();
    assert!(inspect(&f.queue).is_err());
    fs::remove_dir(job.path.join("attempts/00000003")).unwrap();
    for n in 0..MAX_JOBS {
        fs::create_dir(f.queue.join("jobs").join(format!("{n:032x}"))).unwrap();
    }
    assert!(inspect(&f.queue).is_err());
}

#[test]
fn uncommitted_audio_stage_is_reported_without_inspecting_private_contents() {
    let f = Fixture::new();
    let stage = f.queue.join(format!(".pending-audio-{ID}-0001"));
    fs::create_dir(&stage).unwrap();
    fs::write(stage.join("source.wav"), b"PN_PRIVATE_AUDIO").unwrap();
    fs::write(f.queue.join("PN_PRIVATE_FILENAME.txt"), b"PN_PRIVATE_TOKEN").unwrap();
    let report = contains(
        &f.queue,
        &[
            "unpublished-audio-stages=1\n",
            "unknown-root-entries-excluded=1\n",
        ],
    );
    assert!(!report.text.contains("PN_PRIVATE"));
    assert_eq!(
        fs::read(stage.join("source.wav")).unwrap(),
        b"PN_PRIVATE_AUDIO"
    );
}

#[cfg(unix)]
#[test]
fn redirected_metadata_or_input_is_refused_without_following_it() {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let path = f.queue.join("jobs").join(ID).join("input.wav");
    fs::remove_file(&path).unwrap();
    symlink(&f.wav, path).unwrap();
    assert!(inspect(&f.queue).is_err());
    assert_eq!(fs::read(&f.wav).unwrap(), f.bytes);
}
