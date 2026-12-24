use super::*;
use crate::{
    Note,
    dettato::{Track, chunks_at_rate, stitch_at_rate, stitch_at_rate_observed},
};
use std::sync::atomic::Ordering;

#[test]
fn scope_preflight_rejects_invalid_source_or_probe_before_model_work() {
    for (frames, rate) in [
        (0, 16000),
        (128 * 16000 + 1, 16000),
        (1, 7999),
        (1, 192001),
        (usize::MAX, 192000),
    ] {
        assert_eq!(preflight(frames, rate, false), Err("source-limit"));
    }
    assert_eq!(preflight(128 * 16000, 16000, false), Ok(()));
    assert_eq!(preflight(1, 8000, false), Ok(()));
    assert_eq!(preflight(16000, 16000, true), Err("incompatible-probe"));
    // The ordinary engine's source contract remains 1800 seconds.
    assert!(chunks_at_rate(1800 * 16000, 16000).is_ok());
}

fn track(program: u8, drum: bool, notes: &[[f64; 4]]) -> Track {
    Track {
        program,
        drum,
        name: Some((if drum { "Drums" } else { "fixture" }).into()),
        notes: notes.to_vec(),
    }
}

fn fragments(chunk: &Chunk, rate: usize) -> Vec<Track> {
    match chunk.core.start / (16 * rate) {
        0 => vec![
            track(
                0,
                false,
                &[
                    [1., 1.3, 60., 91.],
                    [1., 1.3, 60., 92.],
                    [15.99, 19.9, 64., 80.],
                    [18., 18.4, 65., 77.],
                ],
            ),
            track(8, false, &[[1., 1.4, 60., 75.]]),
            track(0, true, &[[0.1, 0.2, 36., 110.]]),
        ],
        1 => vec![
            track(
                0,
                false,
                &[
                    [3.99, 20.3, 64., 81.],
                    [4.01, 20.5, 64., 88.],
                    [0., 0.3, 70., 50.],
                    [5., 5.3, 67., 90.],
                ],
            ),
            track(0, true, &[[4.2, 4.3, 38., 100.]]),
        ],
        _ => vec![track(
            0,
            false,
            &[[0., 5.5, 64., 81.], [4.5, 4.8, 72., 90.]],
        )],
    }
}

#[test]
fn scope_observer_preserves_baseline_order_unisons_continuations_drums_and_midi() {
    let stop = AtomicBool::new(false);
    let rate = 22050;
    let samples = rate * 33 + rate / 2;
    let ordinary = stitch_at_rate(samples, rate, &stop, |c| Ok(fragments(c, rate))).unwrap();
    let mut trace = StitchTrace::new();
    let observed = stitch_at_rate_observed(
        samples,
        rate,
        &stop,
        |c| Ok(fragments(c, rate)),
        Some(&mut trace),
    )
    .unwrap();
    assert_eq!(ordinary.notes, observed.notes);
    assert!(same_events(&ordinary, &observed));
    assert_eq!(
        ordinary.midi().unwrap().unwrap().transcription,
        observed.midi().unwrap().unwrap().transcription
    );
    assert_eq!(trace.owners.len(), observed.notes.len());
    assert_eq!(
        trace.counts.created + trace.counts.duplicates + trace.counts.dropped,
        trace.counts.raw_rows
    );
    assert_eq!(trace.counts.duplicates, observed.duplicates);
    assert_eq!(trace.counts.continuations, observed.continuations);
    assert!(
        trace.counts.duplicates > 0 && trace.counts.continuations > 0 && trace.counts.dropped > 0
    );
    assert_eq!(
        observed
            .notes
            .iter()
            .filter(|n| n.note.start == 1. && n.note.pitch == 60)
            .count(),
        3
    );
    for (event, origin) in observed.notes.iter().zip(&trace.owners) {
        let chunks = chunks_at_rate(samples, rate).unwrap();
        let tracks = fragments(&chunks[origin.segment], rate);
        let row = tracks[origin.track].notes[origin.row];
        assert_eq!(event.note.pitch, row[2] as u8);
        assert_eq!(event.drum, tracks[origin.track].drum);
        assert_eq!(
            event.note.start.to_bits(),
            (chunks[origin.segment].context.start as f64 / rate as f64 + row[0])
                .max(0.)
                .to_bits()
        );
    }
}

fn prediction(n: usize) -> SongPredictions {
    let mut p = SongPredictions::scope_empty(n, 2, 2, 24.).unwrap();
    for i in 0..n {
        let mut prob = [0.; COUNT];
        prob[0] = 1.;
        p.probabilities.push(prob);
        p.embeddings.extend_from_slice(&[1., 0.]);
        p.hidden.extend_from_slice(&[0x3c00 + i as u16, 0]);
    }
    if n != 0 {
        let mut probabilities = vec![0; n * COUNT];
        for row in probabilities.chunks_exact_mut(COUNT) {
            row[0] = 0x3c00;
        }
        p.windows.push(WindowPrediction {
            origin: 0.,
            rows: 0..n,
            probabilities,
            embeddings: (0..n).flat_map(|_| [0x3c00, 0]).collect(),
        });
    }
    p
}

fn context(start: usize, ons: &[f32], rate: usize) -> Context {
    Context {
        chunk: Chunk {
            core: start..start + 16 * rate,
            context: start.saturating_sub(4 * rate)..(start + 20 * rate).min(32 * rate),
        },
        values: Predictions {
            rows: ons
                .iter()
                .map(|&on| {
                    let mut meta = [0.; 12];
                    meta[..4].copy_from_slice(&[on, on + 0.3, 60., 0.]);
                    meta[4] = 0.8;
                    CapturedRow { meta }
                })
                .collect(),
            prediction: prediction(ons.len()),
            rendered: vec![(0..ons.len()).collect()],
            ratio: 1.,
        },
    }
}

fn event(start: f64, drum: bool) -> Event {
    Event {
        note: Note {
            start,
            end: start + 0.3,
            pitch: if drum { 36 } else { 60 },
            velocity: 91,
        },
        program: if drum { 0 } else { 8 },
        drum,
        name: Some((if drum { "Drums" } else { "old" }).into()),
    }
}

fn fixture() -> (Vec<Context>, Stitched, Vec<Origin>) {
    let rate = 16000;
    let contexts = vec![
        context(0, &[1., 2., 17.], rate),
        context(16 * rate, &[1., 5., 6.], rate),
    ];
    let baseline = Stitched {
        notes: vec![
            event(1., false),
            event(1.5, true),
            event(2., false),
            event(17., false),
            event(18., false),
        ],
        duration: 32.,
        duplicates: 1,
        continuations: 1,
    };
    let owners = vec![
        Origin {
            segment: 0,
            track: 0,
            row: 0,
        },
        Origin {
            segment: 0,
            track: 1,
            row: 0,
        },
        Origin {
            segment: 0,
            track: 0,
            row: 1,
        },
        Origin {
            segment: 1,
            track: 0,
            row: 1,
        },
        Origin {
            segment: 1,
            track: 0,
            row: 2,
        },
    ];
    (contexts, baseline, owners)
}

#[test]
fn scope_projection_uses_one_initial_owner_and_unchanged_learned_rows() {
    let stop = AtomicBool::new(false);
    let (contexts, baseline, owners) = fixture();
    let (rows, p, lineage, windows) = project(&contexts, &baseline, &owners, 16000, &stop).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.source).collect::<Vec<_>>(),
        [0, 2, 3, 4]
    );
    assert_eq!(p.hidden, [0x3c00, 0, 0x3c01, 0, 0x3c01, 0, 0x3c02, 0]);
    assert_eq!(p.windows.len(), 2);
    assert_eq!(p.windows[0].rows, 0..2);
    assert_eq!(p.windows[1].rows, 2..4);
    assert_eq!(p.windows[1].origin, 12.);
    assert_eq!(windows[1].events, [3, 4]);
    assert!(lineage[1].context_row.is_none());
    assert_eq!(
        p.probabilities[2],
        contexts[1].values.prediction.probabilities[1]
    );
    assert_eq!(
        p.windows[1].embeddings,
        contexts[1].values.prediction.windows[0].embeddings[2..]
    );
    let groups = grouper_decode::groups(&rows, &p, Config::default(), &stop).unwrap();
    assert_eq!(groups, [vec![0, 1, 2, 3]]);
    let candidate = apply_decisions(&baseline, &rows, &[(0, groups[0].clone())], &stop).unwrap();
    assert!(same_events(&baseline, &candidate));
    assert_eq!(candidate.notes[1], baseline.notes[1]);
    assert!(
        candidate
            .notes
            .iter()
            .filter(|e| !e.drum)
            .all(|e| e.program == TABLE[0].1)
    );
    assert_eq!(baseline.notes[0].program, 8);
}

#[test]
fn scope_mapping_refuses_sparse_duplicate_missing_or_cross_core_owners() {
    assert_eq!(owner_range(&[(0, 2), (4, 3)]).unwrap(), 2..4);
    let mut reordered = vec![(0, 0), (1, 2), (2, 1)];
    reordered.sort_by_key(|&(_, id)| id);
    assert_eq!(owner_range(&reordered).unwrap(), 0..3);
    assert_eq!(reordered, [(0, 0), (2, 1), (1, 2)]);
    for ids in [
        vec![(0, 2), (1, 4)],
        vec![(0, 2), (1, 2)],
        vec![(0, usize::MAX)],
    ] {
        assert_eq!(
            owner_range(&ids).unwrap_err(),
            "noncontiguous-window-owners"
        );
    }
    let stop = AtomicBool::new(false);
    let (mut contexts, baseline, mut owners) = fixture();
    owners[2] = owners[0];
    assert!(project(&contexts, &baseline, &owners, 16000, &stop).is_err());
    let (_, _, owners) = fixture();
    contexts[1].values.prediction.windows[0].rows.end = 2;
    assert!(matches!(
        project(&contexts, &baseline, &owners, 16000, &stop),
        Err("uncovered-owned-note")
    ));
    let (contexts, mut baseline, owners) = fixture();
    baseline.notes[3].note.start = 15.;
    assert!(matches!(
        project(&contexts, &baseline, &owners, 16000, &stop),
        Err("owner-outside-core")
    ));
}

#[test]
fn scope_window_permutation_keeps_paired_fp16_observations() {
    let stop = AtomicBool::new(false);
    // Two negative refined attacks are both clamped to source zero by the
    // ordinary stitch. Source pitch order therefore reverses local row order.
    let mut c = context(0, &[-0.02, -0.01], 16000);
    c.values.rows[0].meta[2] = 72.;
    c.values.prediction.windows[0].embeddings = vec![0x3c00, 0, 0, 0x3c00];
    c.values.prediction.windows[0].probabilities[COUNT] = 0;
    c.values.prediction.windows[0].probabilities[COUNT + 30] = 0x3c00;
    let mut notes = vec![event(0., false), event(0., false)];
    notes[0].note.pitch = 72;
    let baseline = Stitched {
        notes,
        duration: 16.,
        duplicates: 0,
        continuations: 0,
    };
    let owners = [
        Origin {
            segment: 0,
            track: 0,
            row: 0,
        },
        Origin {
            segment: 0,
            track: 0,
            row: 1,
        },
    ];
    let (rows, p, _, windows) = project(&[c], &baseline, &owners, 16000, &stop).unwrap();
    assert_eq!(rows.iter().map(|r| r.source).collect::<Vec<_>>(), [1, 0]);
    assert_eq!(p.windows[0].rows, 0..2);
    assert_eq!(p.windows[0].embeddings, [0, 0x3c00, 0x3c00, 0]);
    assert_eq!(p.windows[0].probabilities[30], 0x3c00);
    assert_eq!(p.windows[0].probabilities[COUNT], 0x3c00);
    assert_eq!(windows[0].events, [1, 0]);
}

#[test]
fn scope_labels_preserve_exact_close_unisons_and_refuse_non_bijections() {
    let stop = AtomicBool::new(false);
    let (contexts, mut baseline, owners) = fixture();
    let (rows, _, _, _) = project(&contexts, &baseline, &owners, 16000, &stop).unwrap();
    // Distinct baseline attacks may become the same GM program. They must
    // not undergo render_tracks' <=30 ms dedup or any new time rounding.
    baseline.notes[2].note.start = f64::from_bits(baseline.notes[0].note.start.to_bits() + 1);
    baseline.notes[2].note.end = baseline.notes[0].note.end;
    let candidate = apply_decisions(
        &baseline,
        &rows,
        &[(0, vec![0, 1]), (30, vec![2, 3])],
        &stop,
    )
    .unwrap();
    assert!(same_events(&baseline, &candidate));
    assert_eq!(candidate.notes.len(), 5);
    assert_ne!(
        candidate.notes[0].note.start.to_bits(),
        candidate.notes[2].note.start.to_bits()
    );
    for named in [
        vec![(0, vec![0, 0, 2, 3])],
        vec![(0, vec![0, 2, 3])],
        vec![(COUNT, vec![0, 1, 2, 3])],
    ] {
        assert!(apply_decisions(&baseline, &rows, &named, &stop).is_err());
    }
}

#[test]
fn scope_capture_budget_overflow_mixed_ratio_and_refusal_are_bounded() {
    assert_eq!(checked_bytes(&[(usize::MAX, 2)]), None);
    assert_eq!(checked_bytes(&[(usize::MAX, 1), (1, 1)]), None);
    let stop = AtomicBool::new(false);
    let mut capture = Capture::new(32 * 16000, 16000);
    assert!(capture.active());
    let p = prediction(2);
    for budget in [
        Budget {
            rows: 1,
            visits: 2,
            bytes: CAPTURE_BYTES,
        },
        Budget {
            rows: 2,
            visits: 1,
            bytes: CAPTURE_BYTES,
        },
        Budget {
            rows: 2,
            visits: 2,
            bytes: 1,
        },
    ] {
        assert!(!capture_allowed(2, &p, budget));
    }
    let mut first = context(0, &[1.], 16000);
    let geometry = Chunk {
        core: first.chunk.core.clone(),
        context: first.chunk.context.clone(),
    };
    capture
        .record(&geometry, Some(Fragment::Ready(first.values)), &stop)
        .unwrap();
    first = context(16 * 16000, &[5.], 16000);
    first.values.ratio = f64::from_bits(1f64.to_bits() + 1);
    capture
        .record(&first.chunk, Some(Fragment::Ready(first.values)), &stop)
        .unwrap();
    assert!(capture.active());
    assert_eq!(capture.contexts.len(), 2);
    assert_eq!(projection_clock(&capture.contexts), Ok((1., true)));
    first = context(32 * 16000, &[5.], 16000);
    first.values.ratio = f64::NAN;
    capture
        .record(&first.chunk, Some(Fragment::Ready(first.values)), &stop)
        .unwrap();
    assert_eq!(capture.refusal, Some("invalid-ratio"));
    assert!(!capture.active() && capture.contexts.is_empty());
    assert!(!Capture::new(129 * 16000, 16000).active());
    let mut trace = StitchTrace::new();
    for _ in 0..=MAX_TRACE_ROWS {
        trace.raw_row();
    }
    trace.created(Origin {
        segment: 0,
        track: 0,
        row: 0,
    });
    assert_eq!(trace.refusal, Some("trace-row-limit"));
    assert!(trace.owners.is_empty());
}

#[test]
fn scope_cancellation_is_cooperative_in_stitch_projection_and_assignment() {
    let stop = AtomicBool::new(false);
    let mut trace = StitchTrace::new();
    let result = stitch_at_rate_observed(
        32 * 16000,
        16000,
        &stop,
        |_| {
            stop.store(true, Ordering::Release);
            Ok(Vec::new())
        },
        Some(&mut trace),
    );
    assert_eq!(result.err().as_deref(), Some(crate::CANCELLED));
    let (contexts, baseline, owners) = fixture();
    assert!(matches!(
        project(&contexts, &baseline, &owners, 16000, &stop),
        Err("cancelled")
    ));
    assert!(matches!(
        apply_decisions(&baseline, &[], &[], &stop),
        Err("cancelled")
    ));
    assert!(trace.sort(&baseline.notes, &stop).is_err());
}

#[test]
fn scope_empty_baseline_has_no_midi_and_cannot_be_a_candidate() {
    let stop = AtomicBool::new(false);
    let baseline = Stitched {
        notes: Vec::new(),
        duration: 1.,
        duplicates: 0,
        continuations: 0,
    };
    assert!(baseline.midi().unwrap().is_none());
    assert_eq!(
        apply_decisions(&baseline, &[], &[], &stop).unwrap_err(),
        "no-result"
    );
    assert!(baseline.notes.is_empty());
}

fn assignment_rows(song: &Stitched) -> Vec<Row> {
    song.notes
        .iter()
        .enumerate()
        .map(|(source, event)| {
            let mut meta = [0.; 12];
            meta[0] = event.note.start as f32;
            meta[1] = event.note.end as f32;
            meta[2] = f32::from(event.note.pitch);
            Row {
                source,
                meta,
                quantized: [[0; crate::dettato::evidence::CHANNELS]; 3],
                scales: [0; 3],
            }
        })
        .collect()
}

fn pairing_song(a: (f64, f64, u8), b: (f64, f64, u8)) -> Stitched {
    let mut notes = vec![event(a.0, false), event(b.0, false)];
    notes[0].note.end = a.1;
    notes[0].note.velocity = a.2;
    notes[0].program = 0;
    notes[1].note.end = b.1;
    notes[1].note.velocity = b.2;
    notes[1].program = 8;
    Stitched {
        notes,
        duration: 3.,
        duplicates: 0,
        continuations: 0,
    }
}

fn parsed_intervals(song: &Stitched) -> Vec<(u64, u64, u8)> {
    let midi = song.midi().unwrap().unwrap();
    let parsed = pianino_midi::parse(&midi.transcription).unwrap();
    parsed
        .notes
        .iter()
        .map(|n| (n.start_tick, n.end_tick, n.velocity))
        .collect()
}

#[test]
fn scope_midi_pairing_rejects_nested_intervals_after_program_merge() {
    let stop = AtomicBool::new(false);
    let baseline = pairing_song((0., 2., 80), (0.5, 1., 100));
    assert!(midi_pairing_preserved(&baseline, &stop).unwrap());
    let rows = assignment_rows(&baseline);
    assert_eq!(
        apply_decisions(&baseline, &rows, &[(0, vec![0, 1])], &stop).unwrap_err(),
        "midi-pairing-ambiguity"
    );
    let mut ambiguous = baseline.clone();
    ambiguous.notes[1].program = 0;
    assert_eq!(
        parsed_intervals(&ambiguous),
        [(0, 9600, 80), (4800, 19200, 100)]
    );
    assert!(!midi_pairing_preserved(&ambiguous, &stop).unwrap());
    let a = (false, 0, 60, 0, 80, 19200);
    let b = (false, 0, 60, 4800, 100, 9600);
    assert_eq!(
        midi_pairing_check(&ambiguous, &stop),
        Ok(PairingCheck::Conflict(a, b))
    );
    assert_eq!(
        pairing_witness(a, b),
        r#"{"instrument_scope_pairing":"baseline-fifo-conflict-v1","drum":false,"program":0,"pitch":60,"first":[0,19200,80],"second":[4800,9600,100]}"#
    );
    // A candidate must not claim a faithful baseline when the baseline
    // itself already changes note identity during SMF FIFO reconstruction.
    assert_eq!(
        apply_decisions(&ambiguous, &rows, &[(0, vec![0]), (30, vec![1])], &stop).unwrap_err(),
        "midi-pairing-ambiguity"
    );
}

#[test]
fn scope_midi_pairing_uses_tick_coalescence_and_velocity_order() {
    let stop = AtomicBool::new(false);
    let tiny = 0.25 / f64::from(crate::writer::TICKS_PER_SECOND);
    let mut baseline = pairing_song((0., 2., 80), (tiny, 1., 100));
    let rows = assignment_rows(&baseline);
    assert_eq!(
        apply_decisions(&baseline, &rows, &[(0, vec![0, 1])], &stop).unwrap_err(),
        "midi-pairing-ambiguity"
    );
    baseline.notes[0].note.velocity = 100;
    baseline.notes[1].note.velocity = 80;
    let candidate = apply_decisions(&baseline, &rows, &[(0, vec![0, 1])], &stop).unwrap();
    assert!(same_events(&baseline, &candidate));
    assert_eq!(
        parsed_intervals(&candidate),
        [(0, 9600, 80), (0, 19200, 100)]
    );
}

#[test]
fn scope_midi_pairing_allows_fifo_overlap_unisons_and_writer_minimum() {
    let stop = AtomicBool::new(false);
    for (a, b, expected) in [
        (
            (0., 1., 80),
            (0.5, 2., 100),
            [(0, 9600, 80), (4800, 19200, 100)],
        ),
        ((0., 1., 80), (0., 1., 100), [(0, 9600, 80), (0, 9600, 100)]),
        (
            (0., 1., 80),
            (1., 2., 100),
            [(0, 9600, 80), (9600, 19200, 100)],
        ),
    ] {
        let baseline = pairing_song(a, b);
        let rows = assignment_rows(&baseline);
        let candidate = apply_decisions(&baseline, &rows, &[(0, vec![0, 1])], &stop).unwrap();
        assert!(same_events(&baseline, &candidate));
        assert_eq!(parsed_intervals(&candidate), expected);
    }
    let unit = 1. / f64::from(crate::writer::TICKS_PER_SECOND);
    let mut tiny = pairing_song((0., 0.1 * unit, 80), (0., 0.1 * unit, 80));
    tiny.duration = unit;
    tiny.notes[1].program = 0;
    assert!(midi_pairing_preserved(&tiny, &stop).unwrap());
    assert_eq!(parsed_intervals(&tiny), [(0, 1, 80), (0, 1, 80)]);
    tiny.notes[0].note.start = 0.9 * unit;
    tiny.notes[0].note.end = unit;
    assert!(!midi_pairing_preserved(&tiny, &stop).unwrap());
    assert!(tiny.midi().is_err());
}

#[test]
fn scope_mixed_clock_scales_window_length_and_origin_without_retiming_notes() {
    let stop = AtomicBool::new(false);
    let (mut contexts, baseline, owners) = fixture();
    contexts[0].values.ratio = 0.98;
    contexts[1].values.ratio = 1.02;
    contexts[1].values.prediction.windows[0].origin = 2.;
    let (rows, prediction, _, windows) =
        project(&contexts, &baseline, &owners, 16000, &stop).unwrap();
    assert_eq!(projection_clock(&contexts), Ok((1., true)));
    assert_eq!(
        rows.iter().map(|r| r.meta[0]).collect::<Vec<_>>(),
        [1., 2., 17., 18.]
    );
    assert_eq!(windows[0].seconds, 24. * 0.98);
    assert_eq!(windows[1].origin, 12. + 2. * 1.02);
    assert_eq!(windows[1].seconds, 24. * 1.02);
    assert_eq!(windows[1].local_origin, 2.);
    assert_eq!(prediction.windows[1].rows, 2..4);
    assert_eq!(
        prediction.hidden,
        [0x3c00, 0, 0x3c01, 0, 0x3c01, 0, 0x3c02, 0]
    );
    let candidate = apply_decisions(&baseline, &rows, &[(0, vec![0, 1, 2, 3])], &stop).unwrap();
    assert!(same_events(&baseline, &candidate));
    contexts[1].values.ratio = f64::INFINITY;
    assert!(matches!(
        project(&contexts, &baseline, &owners, 16000, &stop),
        Err("invalid-ratio")
    ));
}

#[test]
fn scope_uniform_nonunit_clock_retains_original_arithmetic() {
    let stop = AtomicBool::new(false);
    let (mut contexts, baseline, owners) = fixture();
    for c in &mut contexts {
        c.values.ratio = 0.98;
    }
    contexts[1].values.prediction.windows[0].origin = 2.;
    let (rows, _, _, windows) = project(&contexts, &baseline, &owners, 16000, &stop).unwrap();
    assert_eq!(projection_clock(&contexts), Ok((0.98, false)));
    assert_eq!(rows[2].meta[0].to_bits(), ((17. / 0.98) as f32).to_bits());
    assert_eq!(windows[1].origin.to_bits(), (12. / 0.98_f64 + 2.).to_bits());
    assert_eq!(windows[1].seconds, 24.);
}

#[test]
fn local_support_changes_only_initial_owned_supported_rows_and_keeps_exact_clock() {
    let stop = AtomicBool::new(false);
    let (contexts, baseline, mut owners) = fixture();
    let support = vec![
        vec![
            LocalEvidence::Supported(40),
            LocalEvidence::Remainder,
            LocalEvidence::Supported(41),
        ],
        vec![
            LocalEvidence::Supported(42),
            LocalEvidence::PolicyConflict(42),
            LocalEvidence::Supported(41),
        ],
    ];
    let (lineage, evidence) =
        bind_local_support(&contexts, &baseline, &owners, &support, 16000, &stop).unwrap();
    assert!(lineage[1].context_row.is_none());
    assert_eq!(
        evidence,
        [
            LocalEvidence::Supported(40),
            LocalEvidence::Drum,
            LocalEvidence::Remainder,
            LocalEvidence::PolicyConflict(42),
            LocalEvidence::Supported(41),
        ]
    );
    let candidate = apply_local_support(&baseline, &evidence, &stop).unwrap();
    assert!(same_events(&baseline, &candidate));
    assert_eq!(
        candidate
            .notes
            .iter()
            .map(|n| n.program)
            .collect::<Vec<_>>(),
        [40, 0, 8, 8, 41]
    );
    let mut before = parsed_intervals(&baseline);
    let mut after = parsed_intervals(&candidate);
    before.sort_unstable();
    after.sort_unstable();
    assert_eq!(before, after);
    owners[2] = owners[0];
    assert!(bind_local_support(&contexts, &baseline, &owners, &support, 16000, &stop).is_err());
    let mut bad = evidence.clone();
    bad[1] = LocalEvidence::Supported(40);
    assert!(apply_local_support(&baseline, &bad, &stop).is_err());
    let nested = pairing_song((0., 2., 80), (0.5, 1., 100));
    assert_eq!(
        apply_local_support(&nested, &[LocalEvidence::Supported(40); 2], &stop).unwrap_err(),
        "midi-pairing-ambiguity"
    );
    stop.store(true, Ordering::Release);
    assert_eq!(
        apply_local_support(&baseline, &evidence, &stop).unwrap_err(),
        "cancelled"
    );
}

#[test]
fn frozen_fifo_keeps_ambiguous_routes_and_rejects_new_wire_drift() {
    let stop = AtomicBool::new(false);
    let mut baseline = pairing_song((0., 2., 80), (0.5, 1., 100));
    baseline.notes[1].program = 0;
    let mut third = event(2.1, false);
    third.note.pitch = 62;
    let mut incoming = event(2.2, false);
    incoming.program = 8;
    baseline.notes.extend([third, incoming]);
    let frozen = ambiguous_routes(&baseline, &stop).unwrap();
    assert_eq!(frozen, BTreeSet::from([(false, 0, 60)]));
    let evidence = [
        LocalEvidence::Supported(40),
        LocalEvidence::Supported(40),
        LocalEvidence::Supported(41),
        LocalEvidence::Supported(0),
    ];
    let candidate = apply_local_support_frozen(&baseline, &evidence, &frozen, &stop).unwrap();
    assert_eq!(
        candidate
            .notes
            .iter()
            .map(|n| n.program)
            .collect::<Vec<_>>(),
        [0, 0, 41, 8]
    );
    assert!(same_events(&baseline, &candidate));
    assert_eq!(
        wire_identity(&baseline, &stop).unwrap(),
        wire_identity(&candidate, &stop).unwrap()
    );
    assert_eq!(
        apply_local_support_frozen(&baseline, &evidence, &BTreeSet::new(), &stop).unwrap_err(),
        "wrong-frozen-fifo-routes"
    );
    let collision = pairing_song((0., 2., 80), (0.5, 1., 100));
    assert_eq!(
        apply_local_support_frozen(
            &collision,
            &[LocalEvidence::Supported(40); 2],
            &BTreeSet::new(),
            &stop
        )
        .unwrap_err(),
        "serialized-interval-change"
    );
    stop.store(true, Ordering::Release);
    assert_eq!(
        apply_local_support_frozen(&baseline, &evidence, &frozen, &stop).unwrap_err(),
        "cancelled"
    );
}
