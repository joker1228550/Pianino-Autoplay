use super::*;

#[test]
fn program_change_uses_exact_attack_order_and_independent_port_channel_routes() {
    let source = song(
        &[
            (0, &[144, 60, 100]),
            (0, &[192, 40]),
            (0, &[144, 64, 100]),
            (0, &[193, 44]),
            (0, &[145, 67, 100]),
            (0, &[255, 33, 1, 1]),
            (0, &[192, 72]),
            (0, &[144, 70, 100]),
            (1000, &[128, 70, 0]),
            (1000, &[255, 33, 1, 0]),
            (1000, &[128, 60, 0]),
            (1000, &[128, 64, 0]),
            (1000, &[129, 67, 0]),
        ],
        1000,
    );
    let bank = test_bank();
    let mut builder = Builder::new(&source);
    assert_eq!(
        source
            .notes
            .iter()
            .map(|n| builder.setup(n).program)
            .collect::<Vec<_>>(),
        [0, 40, 44, 72]
    );
    let first = &source.notes[0];
    let mut voice = builder
        .voice(first, &bank, Tone::Classic, BankSelection::Requested)
        .unwrap();
    assert!(matches!(voice, Voice::Piano(..)));
    assert_eq!(
        voice.sample(333., 333),
        bank.voice(60, 100).unwrap().sample(333)
    );
    for note in &source.notes[1..] {
        assert!(matches!(
            builder
                .voice(note, &bank, Tone::Classic, BankSelection::Requested)
                .unwrap(),
            Voice::Synth(_)
        ));
    }
}

#[test]
fn unsupported_committed_banks_report_exact_route_only_when_a_note_uses_them() {
    let source = song(
        &[
            (0, &[177, 0, 9]),
            (0, &[177, 32, 7]),
            (0, &[193, 80]), // Silent channel.
            (0, &[144, 60, 100]),
            (1, &[176, 0, 12]), // Pending bank: no Program yet.
            (2, &[144, 64, 100]),
            (3, &[192, 8]), // Held voices do not change patches.
            (20, &[128, 60, 0]),
            (20, &[128, 64, 0]),
        ],
        20,
    );
    assert_eq!(bank_issue(&source), None);
    assert!(Preview::prepare(&source, &test_bank()).is_ok());
    let data = bytes(
        &[
            (0, &[255, 33, 1, 3]),
            (0, &[178, 0, 12]),
            (0, &[178, 32, 34]),
            (0, &[194, 56]),
            (0, &[146, 69, 90]),
            (100, &[130, 69, 0]),
        ],
        100,
    );
    let project = Project::new(&data).unwrap();
    let issue = bank_issue(project.song()).unwrap();
    assert_eq!(
        issue,
        BankIssue {
            port: 3,
            channel: 2,
            bank_msb: 12,
            bank_lsb: 34,
            program: 56
        }
    );
    assert_eq!(
        issue.to_string(),
        "Нет локального банка MIDI 12:34; порт 3, канал 3, программа 56 (0–127)"
    );
    assert!(Preview::prepare(project.song(), &test_bank()).is_err());
    assert_eq!(project.bytes(), data);
    assert_eq!(project.song(), project.original());
}

#[test]
fn sostenuto_captures_only_already_down_notes_and_respects_same_tick_lift_order() {
    let bank = test_bank();
    let source = song(
        &[
            (0, &[144, 60, 100]),
            (0, &[176, 66, 64]),
            (0, &[144, 64, 100]),
            (1, &[176, 66, 127]), // Repeated down does not capture the later note.
            (20, &[128, 60, 0]),
            (20, &[128, 64, 0]),
            (40, &[176, 66, 63]),
        ],
        40,
    );
    assert_eq!(
        plan(&source, &bank, Tone::Expressive)
            .plan
            .iter()
            .map(|n| n.off)
            .collect::<Vec<_>>(),
        [40, 20]
    );
    assert_eq!(
        plan(&source, &bank, Tone::Classic)
            .plan
            .iter()
            .map(|n| n.off)
            .collect::<Vec<_>>(),
        [20, 20]
    );
    let source = song(
        &[
            (0, &[176, 66, 127]),
            (0, &[144, 60, 100]),
            (10, &[128, 60, 0]),
            (10, &[176, 66, 0]),
            (10, &[144, 64, 100]),
            (20, &[128, 64, 0]),
            (20, &[176, 66, 127]),
            (40, &[176, 66, 0]),
        ],
        40,
    );
    assert_eq!(
        plan(&source, &bank, Tone::Expressive)
            .plan
            .iter()
            .map(|n| n.off)
            .collect::<Vec<_>>(),
        [10, 20]
    );
}

#[test]
fn sostenuto_and_sustain_interlock_without_capturing_after_release() {
    let bank = test_bank();
    for (middle, expected) in [
        (vec![(20, &[176, 64, 127][..]), (30, &[176, 66, 0][..])], 40),
        (vec![(30, &[176, 64, 127][..]), (30, &[176, 66, 0][..])], 40),
        (vec![(30, &[176, 66, 0][..]), (30, &[176, 64, 127][..])], 30),
        (
            vec![(20, &[176, 121, 0][..]), (30, &[176, 64, 127][..])],
            20,
        ),
    ] {
        let mut events = vec![
            (0, &[144, 60, 100][..]),
            (1, &[176, 66, 127][..]),
            (10, &[128, 60, 0][..]),
        ];
        events.extend(middle);
        events.push((40, &[176, 64, 0]));
        let source = song(&events, 40);
        assert_eq!(plan(&source, &bank, Tone::Expressive).plan[0].off, expected);
    }
}

#[test]
fn soft_pedal_is_a_new_attack_response_and_reset_does_not_rewrite_held_voices() {
    let bank = test_bank();
    for program in [0, 40] {
        let source = song(
            &[
                (0, &[192, program]),
                (0, &[144, 69, 100]),
                (1, &[176, 67, 64]),
                (2, &[144, 69, 100]),
                (3, &[176, 67, 63]),
                (4, &[144, 69, 100]),
                (5, &[176, 67, 127]),
                (6, &[176, 121, 0]),
                (7, &[144, 69, 100]),
                (1000, &[128, 69, 0]),
                (1000, &[128, 69, 0]),
                (1000, &[128, 69, 0]),
                (1000, &[128, 69, 0]),
            ],
            1000,
        );
        for tone in [Tone::Classic, Tone::Expressive] {
            let mut p = plan(&source, &bank, tone);
            let values: Vec<_> = p
                .plan
                .iter_mut()
                .map(|e| e.voice.sample(333., 333))
                .collect();
            assert_eq!(values[0], values[2]);
            assert_eq!(values[0], values[3]);
            let factor = if tone == Tone::Expressive { 0.7 } else { 1. };
            assert!((values[1] - values[0] * factor).abs() < 0.000001);
        }
    }
}

#[test]
fn retained_aftertouch_and_unimplemented_cc_do_not_change_local_pcm() {
    let bank = test_bank();
    let base = one(40, 69, 0, 1000);
    let source = song(
        &[
            (0, &[192, 40]),
            (0, &[144, 69, 100]),
            (1, &[208, 127]),
            (2, &[160, 69, 127]),
            (3, &[176, 1, 127]),
            (4, &[176, 2, 127]),
            (1000, &[128, 69, 0]),
        ],
        1000,
    );
    assert_eq!(source.controls().len(), 5);
    for tone in [Tone::Classic, Tone::Expressive] {
        assert_eq!(
            render(&mut plan(&source, &bank, tone), true),
            render(&mut plan(&base, &bank, tone), true)
        );
    }
}

#[test]
fn an_unavailable_bank_allows_typed_document_edit_save_and_undo_without_substitution() {
    use pianino_midi::project_file;
    let bank = test_bank();
    let source = bytes(
        &[
            (0, &[176, 0, 12]),
            (0, &[176, 32, 34]),
            (0, &[192, 56]),
            (0, &[144, 69, 100]),
            (1000, &[128, 69, 0]),
        ],
        1500,
    );
    let mut project = Project::new(&source).unwrap();
    let before = project_file::encode_layers(&project, [None, None], 0, "source.mid").unwrap();
    let original = project.original().clone();
    let timing = crate::document_timing(project.song(), &bank, Tone::Expressive).unwrap();
    assert_eq!(timing.frames, 1500); // Source/EOT, never a guessed release tail.
    assert_eq!(timing.unavailable, bank_issue(project.song()));
    assert!(timing.unavailable.is_some());
    assert!(Preview::prepare(project.song(), &bank).is_err());
    project
        .set(&[(
            project.ids()[0],
            Edit {
                transpose: 1,
                ..Edit::default()
            },
        )])
        .unwrap();
    assert_eq!(
        crate::document_timing(project.song(), &bank, Tone::Classic)
            .unwrap()
            .frames,
        1500
    );
    let saved = project_file::encode_layers(&project, [None, None], 0, "source.mid").unwrap();
    let recovered = project_file::decode(&saved).unwrap().project;
    assert_eq!(recovered.bytes(), source);
    assert_eq!(recovered.original(), &original);
    assert_eq!(recovered.song().notes[0].pitch, 70);
    assert!(bank_issue(recovered.song()).is_some());
    project.undo().unwrap();
    assert_eq!(
        project_file::encode_layers(&project, [None, None], 0, "source.mid").unwrap(),
        before
    );
    assert_eq!(project.bytes(), source);
    let mut corrupt = recovered.song().clone();
    corrupt.notes[0].end_tick = corrupt.duration_ticks + 1;
    assert!(crate::document_timing(&corrupt, &bank, Tone::Classic).is_err());
    corrupt = recovered.song().clone();
    corrupt.duration_ticks = u64::MAX;
    assert!(crate::document_timing(&corrupt, &bank, Tone::Classic).is_err());
}

#[test]
fn drum_only_document_has_real_audio_duration_and_empty_keyboard_projection_has_only_source_time() {
    let bank = test_bank();
    let drums = one(0, 46, 9, 100);
    let timing = crate::document_timing(&drums, &bank, Tone::Expressive).unwrap();
    assert_eq!(timing.frames, 28_665);
    assert_eq!(timing.unavailable, None);
    assert_eq!(
        timing.frames,
        plan(&drums, &bank, Tone::Expressive).duration
    );
    let mut keyboard = drums.clone();
    keyboard.notes.clear();
    let empty = crate::document_timing(&keyboard, &bank, Tone::Expressive).unwrap();
    assert_eq!(empty.frames, 100);
    assert_eq!(drums.notes.len(), 1);
}
