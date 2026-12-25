use super::*;
use crate::{
    Note,
    dettato::{Event, grouper_decode, stitch_at_rate},
};

fn snapshot(program: u8, notes: &[[f64; 4]]) -> Snapshot {
    let mut s = Snapshot::default();
    s.append(program, false, notes, &AtomicBool::new(false))
        .unwrap();
    s
}

fn common(a: &Snapshot, b: &Snapshot, mask: u8) -> usize {
    let stop = AtomicBool::new(false);
    shared(
        &a.keys(Clock::Ticks, &stop).unwrap(),
        &b.keys(Clock::Ticks, &stop).unwrap(),
        mask,
        &stop,
    )
    .unwrap()
}

#[test]
fn stage_identity_contract_preserves_program_only_and_every_existing_event_field() {
    let notes = [[0.25, 0.75, 60., 80.], [0.25, 0.75, 60., 80.]];
    let a = snapshot(0, &notes);
    let b = snapshot(71, &notes);
    assert_eq!(common(&a, &b, IDENTITY), 2);
    assert_eq!(common(&a, &b, ROUTED), 0);
    for field in [0, 1, 2, 3] {
        let mut changed = notes;
        changed[1][field] += if field < 2 { 0.125 } else { 1. };
        let c = snapshot(0, &changed);
        assert_eq!(common(&a, &c, IDENTITY), 1);
    }
    let mut drums = Snapshot::default();
    drums
        .append(0, true, &notes, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(common(&a, &drums, IDENTITY), 0);
    assert_eq!(common(&a, &snapshot(0, &notes[..1]), IDENTITY), 1);
}

fn row(on: f32) -> Row {
    let mut meta = [0.; 12];
    meta[..5].copy_from_slice(&[on, on + 0.2, 60., 0., 0.8]);
    Row {
        source: 0,
        meta,
        quantized: [[0; super::super::evidence::CHANNELS]; 3],
        scales: [0; 3],
    }
}

#[test]
fn stage_identity_observes_actual_dedup_without_changing_render_or_midi() {
    let stop = AtomicBool::new(false);
    let rows = [row(0.1), row(0.12)];
    let names = [(0, vec![0, 1])];
    let ordinary = grouper_decode::render_tracks(&rows, &names, 1.02, &stop).unwrap();
    assert!(ordinary.stage_identity.is_none());
    let observed =
        grouper_decode::render_tracks_observed(&rows, &names, 1.02, &stop, true).unwrap();
    assert_eq!(ordinary.merged_duplicates, observed.merged_duplicates);
    assert_eq!(ordinary.tracks[0].notes, observed.tracks[0].notes);
    let a = observed.stage_identity.as_ref().unwrap();
    assert_eq!(a.before_render.rows.len(), 2);
    assert_eq!(a.after_render.rows.len(), 1);
    let split = grouper_decode::render_tracks_observed(
        &rows,
        &[(0, vec![0]), (30, vec![1])],
        1.02,
        &stop,
        true,
    )
    .unwrap();
    let b = split.stage_identity.as_ref().unwrap();
    assert_eq!(common(&a.before_render, &b.before_render, IDENTITY), 2);
    assert_eq!(common(&a.after_render, &b.after_render, IDENTITY), 1);
    assert_eq!(b.after_render.rows.len(), 2);
    let write = |tracks| {
        let mut tracks = Some(tracks);
        stitch_at_rate(8000, 8000, &stop, |_| Ok(tracks.take().unwrap()))
            .unwrap()
            .midi()
            .unwrap()
            .unwrap()
            .transcription
    };
    assert_eq!(write(ordinary.tracks), write(observed.tracks));
}

#[test]
fn stage_identity_detects_program_keyed_stitch_divergence() {
    let stop = AtomicBool::new(false);
    let run = |change| {
        stitch_at_rate(32 * 8000, 8000, &stop, |c| {
            let first = c.core.start == 0;
            let left = c.context.start as f64 / 8000.;
            Ok(vec![Track {
                program: if change && !first { 71 } else { 0 },
                drum: false,
                name: None,
                notes: vec![if first {
                    [15.95, 16.3, 60., 80.]
                } else {
                    [15.96 - left, 16.6 - left, 60., 80.]
                }],
            }])
        })
        .unwrap()
    };
    let (a, b) = (run(false), run(true));
    assert_eq!((a.notes.len(), b.notes.len()), (1, 1));
    assert_eq!((a.continuations, b.continuations), (1, 0));
    let (a, b) = (
        Snapshot::song(&a, &stop).unwrap(),
        Snapshot::song(&b, &stop).unwrap(),
    );
    assert_eq!(common(&a, &b, IDENTITY), 0);
    assert_eq!(common(&a, &b, IDENTITY ^ 2), 1);
}

#[test]
fn stage_identity_detects_actual_smf_fifo_change_after_program_only_relabel() {
    let stop = AtomicBool::new(false);
    let make = |join| Stitched {
        duration: 1.,
        duplicates: 0,
        continuations: 0,
        notes: vec![
            Event {
                note: Note {
                    start: 0.1,
                    end: 0.9,
                    pitch: 60,
                    velocity: 80,
                },
                program: 0,
                drum: false,
                name: None,
            },
            Event {
                note: Note {
                    start: 0.2,
                    end: 0.4,
                    pitch: 60,
                    velocity: 90,
                },
                program: if join { 0 } else { 71 },
                drum: false,
                name: None,
            },
        ],
    };
    let (a, b) = (make(false), make(true));
    assert_eq!(
        common(
            &Snapshot::song(&a, &stop).unwrap(),
            &Snapshot::song(&b, &stop).unwrap(),
            IDENTITY
        ),
        2
    );
    let parsed = |song: &Stitched| {
        let midi = song.midi().unwrap().unwrap().transcription;
        let parsed = pianino_midi::parse(&midi).unwrap();
        let mut keys: Vec<_> = parsed
            .notes
            .into_iter()
            .map(|n| (n.start_tick, n.end_tick, n.pitch, n.velocity))
            .collect();
        keys.sort_unstable();
        keys
    };
    assert_ne!(parsed(&a), parsed(&b));
}

#[test]
fn stage_identity_is_order_independent_and_keeps_multiplicity_and_subtick_evidence() {
    let stop = AtomicBool::new(false);
    let notes = [[0.25, 0.75, 60., 80.], [0.5, 0.9, 72., 90.]];
    let a = snapshot(0, &notes);
    let b = snapshot(0, &[notes[1], notes[0]]);
    for clock in [Clock::Ieee, Clock::Ticks] {
        assert_eq!(
            digest(&a.keys(clock, &stop).unwrap(), clock, IDENTITY, &stop).unwrap(),
            digest(&b.keys(clock, &stop).unwrap(), clock, IDENTITY, &stop).unwrap()
        );
    }
    let mut changed = notes;
    changed[0][1] = f64::from_bits(changed[0][1].to_bits() + 1);
    let c = snapshot(0, &changed);
    assert_eq!(common(&a, &c, IDENTITY), 2);
    assert_eq!(
        shared(
            &a.keys(Clock::Ieee, &stop).unwrap(),
            &c.keys(Clock::Ieee, &stop).unwrap(),
            IDENTITY,
            &stop
        )
        .unwrap(),
        1
    );
    assert_ne!(
        digest(
            &a.keys(Clock::Ticks, &stop).unwrap(),
            Clock::Ticks,
            IDENTITY,
            &stop
        )
        .unwrap(),
        digest(
            &snapshot(0, &[notes[0], notes[0]])
                .keys(Clock::Ticks, &stop)
                .unwrap(),
            Clock::Ticks,
            IDENTITY,
            &stop
        )
        .unwrap()
    );
}

#[test]
fn stage_identity_refuses_invalid_rows_and_cancellation_without_payload() {
    let stop = AtomicBool::new(false);
    for notes in [
        [[0., f64::NAN, 60., 80.]],
        [[0.3, 0.2, 60., 80.]],
        [[0., 1., 60., 80.5]],
    ] {
        let mut s = Snapshot::default();
        assert!(s.append(0, false, &notes, &stop).is_err());
    }
    let a = snapshot(0, &[[0.25, 0.75, 60., 80.]]);
    assert!(pair(&a, &a, &AtomicBool::new(true)).is_err());
    let receipt = pair(&a, &a, &stop).unwrap();
    assert!(
        !receipt.contains("0.25") && !receipt.contains("0.75") && !receipt.contains("\"notes\":[")
    );
}

fn simple_song(rows: &[[f64; 6]]) -> Stitched {
    Stitched {
        duration: 1.,
        duplicates: 0,
        continuations: 0,
        notes: rows
            .iter()
            .map(|&[start, end, pitch, velocity, program, drum]| Event {
                note: Note {
                    start,
                    end,
                    pitch: pitch as u8,
                    velocity: velocity as u8,
                },
                program: program as u8,
                drum: drum != 0.,
                name: None,
            })
            .collect(),
    }
}

fn stages(before: &Stitched, after: &Stitched) -> LocalStages {
    let stop = AtomicBool::new(false);
    LocalStages {
        before_render: Snapshot::song(before, &stop).unwrap(),
        after_render: Snapshot::song(after, &stop).unwrap(),
    }
}

fn fixture(
    name: &str,
    a: &Stitched,
    b: &Stitched,
    locals: &[(LocalStages, LocalStages)],
) -> String {
    let stop = AtomicBool::new(false);
    let mut records = Vec::new();
    for (left, right) in locals {
        let rows: Vec<_> = left
            .before_render
            .rows
            .iter()
            .map(|r| row(f64::from_bits(r[0]) as f32))
            .collect();
        records.push(format!(
            r#"{{"tracklet_head_split":"v1","rows":{}}}"#,
            rows.len()
        ));
        records.push(local_pair(&rows, 1., left, right, &stop).unwrap());
    }
    records.push(stitched_pair(a, b, &stop).unwrap());
    let baseline = a.midi().unwrap().unwrap().transcription;
    let candidate = b.midi().unwrap().unwrap().transcription;
    records.push(smf_receipt("baseline", &baseline, &stop).unwrap());
    records.push(smf_receipt("candidate", &candidate, &stop).unwrap());
    format!(
        r#"{{"name":"{name}","seconds":{},"receipts":[{}],"baseline_hex":"{}","candidate_hex":"{}"}}"#,
        a.duration,
        records.join(","),
        hex(&baseline),
        hex(&candidate)
    )
}

#[test]
fn stage_identity_exports_actual_rust_cross_language_controls() {
    // This test always constructs the real Rust receipts and actual native
    // SMFs. Optional export is a local test gate only, never an application
    // option. The retained bundle contains only these invented short notes.
    let stop = AtomicBool::new(false);
    let base = simple_song(&[[0.25, 0.75, 60., 80., 0., 0.]]);
    let mut cases = Vec::new();
    for (name, song) in [
        ("unchanged", base.clone()),
        (
            "program_only",
            simple_song(&[[0.25, 0.75, 60., 80., 71., 0.]]),
        ),
        ("pitch", simple_song(&[[0.25, 0.75, 61., 80., 0., 0.]])),
        ("offset", simple_song(&[[0.25, 0.875, 60., 80., 0., 0.]])),
        (
            "subtick",
            simple_song(&[[
                0.25,
                f64::from_bits(0.75f64.to_bits() + 1),
                60.,
                80.,
                0.,
                0.,
            ]]),
        ),
    ] {
        cases.push(fixture(
            name,
            &base,
            &song,
            &[(stages(&base, &base), stages(&song, &song))],
        ));
    }
    let negative = simple_song(&[[-0.0, 0.75, 60., 80., 0., 0.]]);
    let positive = simple_song(&[[0.0, 0.75, 60., 80., 0., 0.]]);
    cases.push(fixture(
        "negative_zero",
        &negative,
        &positive,
        &[(stages(&negative, &negative), stages(&positive, &positive))],
    ));
    let half = simple_song(&[
        [0.5 / 9600., 100.5 / 9600., 60., 80., 0., 0.],
        [2.5 / 9600., 102.5 / 9600., 72., 90., 0., 0.],
    ]);
    cases.push(fixture(
        "half_tick",
        &half,
        &half,
        &[(stages(&half, &half), stages(&half, &half))],
    ));
    let fifo_a = simple_song(&[[0.1, 0.9, 60., 80., 0., 0.], [0.2, 0.4, 60., 90., 71., 0.]]);
    let fifo_b = simple_song(&[[0.1, 0.9, 60., 80., 0., 0.], [0.2, 0.4, 60., 90., 0., 0.]]);
    cases.push(fixture(
        "fifo",
        &fifo_a,
        &fifo_b,
        &[(stages(&fifo_a, &fifo_a), stages(&fifo_b, &fifo_b))],
    ));
    let drop = simple_song(&[[0.1, 0.9, 60., 80., 0., 0.]]);
    cases.push(fixture(
        "loss",
        &fifo_a,
        &drop,
        &[(stages(&fifo_a, &fifo_a), stages(&fifo_a, &drop))],
    ));

    let rows = [row(0.1), row(0.12)];
    let a =
        grouper_decode::render_tracks_observed(&rows, &[(0, vec![0, 1])], 1., &stop, true).unwrap();
    let b = grouper_decode::render_tracks_observed(
        &rows,
        &[(0, vec![0]), (30, vec![1])],
        1.,
        &stop,
        true,
    )
    .unwrap();
    let render_song = |tracks| {
        let mut tracks = Some(tracks);
        stitch_at_rate(8000, 8000, &stop, |_| Ok(tracks.take().unwrap())).unwrap()
    };
    let local = (a.stage_identity.unwrap(), b.stage_identity.unwrap());
    cases.push(fixture(
        "dedup",
        &render_song(a.tracks),
        &render_song(b.tracks),
        &[local],
    ));

    let run = |change| {
        let mut local = Vec::new();
        let song = stitch_at_rate(32 * 8000, 8000, &stop, |c| {
            let first = c.core.start == 0;
            let left = c.context.start as f64 / 8000.;
            let tracks = vec![Track {
                program: if change && !first { 71 } else { 0 },
                drum: false,
                name: None,
                notes: vec![if first {
                    [15.95, 16.3, 60., 80.]
                } else {
                    [15.96 - left, 16.6 - left, 60., 80.]
                }],
            }];
            local.push(LocalStages {
                before_render: Snapshot::tracks(&tracks, &stop).unwrap(),
                after_render: Snapshot::tracks(&tracks, &stop).unwrap(),
            });
            Ok(tracks)
        })
        .unwrap();
        (song, local)
    };
    let (a, la) = run(false);
    let (b, lb) = run(true);
    cases.push(fixture(
        "stitch",
        &a,
        &b,
        &la.into_iter().zip(lb).collect::<Vec<_>>(),
    ));
    assert_eq!(cases.len(), 11);
    let bundle = format!(
        r#"{{"schema":"pianino.stage-identity-synthetic-controls.v1","cases":[{}]}}"#,
        cases.join(",")
    );
    if let Some(path) = std::env::var_os("PIANINO_STAGE_IDENTITY_CONTROL_FILE") {
        use std::io::Write as _;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap()
            .write_all(bundle.as_bytes())
            .unwrap();
    }
}
