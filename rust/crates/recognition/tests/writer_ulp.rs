//! Original Dettato SMF tick-boundary controls. Synthetic source times only:
//! a matching one-tick MusicNet history does not prove that a real note had
//! this exact binary64 perturbation. No writer or model implementation edits.
use pianino_midi::parse;
use pianino_recognition::{
    Note,
    writer::{InstrumentNote, TICKS_PER_SECOND, dettato},
};

fn encode(start: f64, end: f64) -> (u64, u64, Vec<u8>) {
    let output = dettato(
        &[InstrumentNote {
            note: Note {
                start,
                end,
                pitch: 60,
                velocity: 80,
            },
            program: 42,
            drum: false,
            name: None,
        }],
        1.0,
    )
    .unwrap();
    assert_eq!(output.channel_masks.len(), 1);
    assert_eq!(output.melodic_notes, 1);
    assert_eq!(output.merged_unisons, 0);
    assert!(output.studio.is_none());
    let parsed = parse(&output.transcription).unwrap();
    assert_eq!((parsed.track_count, parsed.ppq), (2, 4800));
    assert_eq!(parsed.notes.len(), 1);
    assert_eq!(parsed.notes[0].pitch, 60);
    assert_eq!(parsed.notes[0].velocity, 80);
    (
        parsed.notes[0].start_tick,
        parsed.notes[0].end_tick,
        output.transcription,
    )
}

#[test]
fn synthetic_one_f64_ulp_over_original_half_tick_changes_midi_onset_only() {
    let rate = f64::from(TICKS_PER_SECOND);
    let half = 100.5 / rate;
    let above = f64::from_bits(half.to_bits() + 1);
    assert_eq!((half * rate).round_ties_even(), 100.);
    assert_eq!((above * rate).round_ties_even(), 101.);
    let old = encode(half, 500. / rate);
    let changed = encode(above, 500. / rate);
    assert_eq!((old.0, changed.0), (100, 101));
    assert_eq!((old.1, changed.1), (500, 500));
    assert_ne!(old.2, changed.2);
    assert!(above > half);
    assert!(above - half < 1e-15);
}

#[test]
fn synthetic_one_f64_ulp_over_original_half_tick_changes_midi_offset_only() {
    let rate = f64::from(TICKS_PER_SECOND);
    let half = 300.5 / rate;
    let above = f64::from_bits(half.to_bits() + 1);
    let old = encode(100. / rate, half);
    let changed = encode(100. / rate, above);
    assert_eq!((old.0, changed.0), (100, 100));
    assert_eq!((old.1, changed.1), (300, 301));
    assert_ne!(old.2, changed.2);
    assert!(above - half < 1e-15);
}

#[test]
fn synthetic_one_f64_ulp_away_from_boundary_keeps_identical_smf() {
    let rate = f64::from(TICKS_PER_SECOND);
    let interior = 100.25 / rate;
    let nearby = f64::from_bits(interior.to_bits() + 1);
    let before = encode(interior, 500. / rate);
    let after = encode(nearby, 500. / rate);
    assert_eq!((before.0, before.1), (100, 500));
    assert_eq!((after.0, after.1), (100, 500));
    assert_eq!(before.2, after.2);
    assert!(nearby > interior);
}
