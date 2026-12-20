use super::*;
use crate::{BankSelection, compare};
use std::sync::atomic::{AtomicBool, Ordering};

fn bank_song(msb: u8, lsb: u8, channel: u8, program: u8) -> Song {
    song(
        &[
            (0, &[0xb0 | channel, 0, msb]),
            (0, &[0xb0 | channel, 32, lsb]),
            (0, &[0xc0 | channel, program]),
            (0, &[0xb0 | channel, 7, 96]),
            (0, &[0xb0 | channel, 11, 107]),
            (0, &[0xb0 | channel, 64, 127]),
            (0, &[0x90 | channel, 46, 90]),
            (500, &[0xe0 | channel, 0, 72]),
            (1000, &[0x80 | channel, 46, 0]),
            (1500, &[0xb0 | channel, 64, 0]),
        ],
        1500,
    )
}

#[test]
fn explicit_builtin_renders_the_same_program_without_changing_source_or_midi_controls() {
    let bank = test_bank();
    let source = bank_song(12, 34, 2, 40);
    let archived = source.clone();
    let expected = bank_song(0, 0, 2, 40);
    assert_eq!(bank_issue(&source).unwrap().channel, 2);
    for tone in [Tone::Classic, Tone::Expressive] {
        assert!(Preview::prepare_tone(&source, &bank, 100, None, None, tone).is_err());
        let mut preview = Preview::prepare_selected_bank(
            &source,
            &bank,
            100,
            None,
            None,
            tone,
            BankSelection::Builtin,
        )
        .unwrap();
        let actual = render(&mut preview, true);
        assert!(actual.iter().any(|&sample| sample != 0));
        assert_eq!(actual, render(&mut plan(&expected, &bank, tone), true));
        assert_ne!(
            actual,
            render(&mut plan(&bank_song(0, 0, 2, 0), &bank, tone), true)
        );
    }
    assert_eq!(source, archived);
    assert_eq!(source.controls(), archived.controls());
    assert!(
        Preview::prepare(&source, &bank).is_err(),
        "choice must never become global"
    );
}

#[test]
fn builtin_comparison_audition_and_export_use_one_plan_and_can_be_revoked() {
    let bank = test_bank();
    let source = bank_song(12, 34, 0, 0);
    let expected = bank_song(0, 0, 0, 0);
    let cancel = AtomicBool::new(false);
    assert!(compare::analyze_stereo(&source, &bank, &cancel).is_err());
    let levels =
        compare::analyze_stereo_selected_bank(&source, &bank, &cancel, BankSelection::Builtin)
            .unwrap();
    let native = compare::analyze_stereo(&expected, &bank, &cancel).unwrap();
    assert_eq!(levels.frames, native.frames);
    assert_eq!(levels.gains, native.gains);
    for tone in [Tone::Classic, Tone::Expressive] {
        let mut local = compare::plan_selected_bank(
            &source,
            &bank,
            levels,
            tone,
            BankSelection::Builtin,
        )
        .unwrap();
        let mut original = compare::plan(&expected, &bank, native, tone).unwrap();
        assert_eq!(render(&mut local, true), render(&mut original, true));
        assert!(compare::plan(&source, &bank, levels, tone).is_err());
    }
    cancel.store(true, Ordering::Release);
    assert_eq!(
        compare::analyze_stereo_selected_bank(&source, &bank, &cancel, BankSelection::Builtin)
            .unwrap_err(),
        crate::wav::CANCELLED
    );
}

#[test]
fn explicit_builtin_keeps_percussion_and_does_not_waive_invalid_note_validation() {
    let bank = test_bank();
    let source = bank_song(4, 2, 9, 8);
    let expected = bank_song(0, 0, 9, 8);
    assert_eq!(bank_issue(&source).unwrap().channel, 9);
    for tone in [Tone::Classic, Tone::Expressive] {
        let mut selected = Preview::prepare_selected_bank(
            &source,
            &bank,
            100,
            None,
            None,
            tone,
            BankSelection::Builtin,
        )
        .unwrap();
        assert!(selected.plan[0].voice.percussion());
        assert_eq!(
            render(&mut selected, true),
            render(&mut plan(&expected, &bank, tone), true)
        );
    }
    let mut invalid = source;
    invalid.notes[0].pitch = 128;
    assert!(
        Preview::prepare_selected_bank(
            &invalid,
            &bank,
            100,
            None,
            None,
            Tone::Classic,
            BankSelection::Builtin,
        )
        .is_err()
    );
}

#[test]
fn pending_and_silent_banks_do_not_require_substitution_and_selected_ranges_match() {
    let bank = test_bank();
    let source = song(
        &[
            (0, &[177, 0, 12]),
            (0, &[193, 40]), // silent channel
            (0, &[176, 32, 34]), // pending only, no Program Change
            (0, &[144, 60, 100]),
            (1500, &[128, 60, 0]),
        ],
        1500,
    );
    assert_eq!(bank_issue(&source), None);
    let mut strict = Preview::prepare(&source, &bank).unwrap();
    let mut selected = Preview::prepare_selected_bank(
        &source,
        &bank,
        100,
        None,
        None,
        Tone::Classic,
        BankSelection::Builtin,
    )
    .unwrap();
    assert_eq!(render(&mut strict, true), render(&mut selected, true));
    let missing = bank_song(12, 34, 2, 40);
    let expected = bank_song(0, 0, 2, 40);
    let mut selected = Preview::prepare_selected_bank(
        &missing,
        &bank,
        70,
        None,
        Some(200..1200),
        Tone::Expressive,
        BankSelection::Builtin,
    )
    .unwrap();
    let mut strict =
        Preview::prepare_tone(&expected, &bank, 70, None, Some(200..1200), Tone::Expressive)
            .unwrap();
    assert_eq!(render(&mut selected, true), render(&mut strict, true));
    assert!(Preview::prepare_queue(&missing, &bank, 115, Tone::Classic).is_err());
    let mut selected = Preview::prepare_queue_selected_bank(
        &missing,
        &bank,
        115,
        Tone::Classic,
        BankSelection::Builtin,
    )
    .unwrap();
    let mut strict = Preview::prepare_queue(&expected, &bank, 115, Tone::Classic).unwrap();
    assert_eq!(render(&mut selected, true), render(&mut strict, true));
}
