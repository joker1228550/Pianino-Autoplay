use super::*;
use pianino_midi::Edit;
use pianino_preview::Tone;

fn bank() -> Arc<Bank> {
    let mut bytes = b"PNPIANO1".to_vec();
    bytes.extend(44_100_i32.to_le_bytes());
    bytes.extend(66_i32.to_le_bytes());
    bytes.extend(0.6_f64.to_le_bytes());
    for (low, high) in [(1, 80), (81, 127)] {
        for region in 0..33_i32 {
            let first = 21 + region * 88 / 33;
            let last = 20 + (region + 1) * 88 / 33;
            for n in [first, last, first, low, high, -1, -1, 2] {
                bytes.extend(n.to_le_bytes());
            }
            bytes.extend(0_f64.to_le_bytes());
            bytes.extend(1_f64.to_le_bytes());
            bytes.extend(100_i16.to_le_bytes());
            bytes.extend((-100_i16).to_le_bytes());
        }
    }
    Arc::new(Bank::decode(&bytes).unwrap())
}

fn project(channel: u8, bank: u8) -> Project {
    let body = [
        0,
        176 | channel,
        0,
        bank,
        0,
        192 | channel,
        0,
        0,
        144 | channel,
        46,
        100,
        100,
        128 | channel,
        46,
        0,
        0,
        255,
        47,
        0,
    ];
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x56\x22MTrk".to_vec();
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    Project::new(&bytes).unwrap()
}

#[test]
fn missing_audio_bank_prepares_an_editable_document_and_keeps_saved_source_bytes() {
    let bank = bank();
    let mut project = project(0, 12);
    let source = project.bytes().to_vec();
    let original = project.original().clone();
    let prepared = PreparedDocument::new(&project, bank.clone(), Tone::Classic).unwrap();
    assert_eq!(prepared.song, *project.song());
    assert_eq!(prepared.state.duration, 100);
    assert!(prepared.state.practice.is_none());
    assert!(Preview::prepare(&prepared.song, &bank).is_err());
    project
        .set(&[(
            project.ids()[0],
            Edit {
                transpose: 1,
                ..Edit::default()
            },
        )])
        .unwrap();
    let updated = PreparedDocument::new(&project, bank, Tone::Classic).unwrap();
    assert_eq!(updated.song.notes[0].pitch, 47);
    let saved = project_file::encode_layers(&project, [None, None], 0, "source.mid").unwrap();
    let loaded = project_file::decode(&saved).unwrap();
    assert_eq!(loaded.project.bytes(), source);
    assert_eq!(loaded.project.original(), &original);
}

#[test]
fn ordinary_document_preparation_keeps_percussion_and_its_real_rendered_tail() {
    let project = project(9, 0);
    let source = project.bytes().to_vec();
    let prepared = PreparedDocument::new(&project, bank(), Tone::Expressive).unwrap();
    assert_eq!(prepared.song.notes.len(), 1);
    assert_eq!(prepared.song.notes[0].channel, 9);
    assert_eq!(prepared.state.duration, 28_665);
    assert!(prepared.state.practice.is_none());
    assert_eq!(project.bytes(), source);
}

#[test]
fn owner_assist_chord_fixture_has_both_fixed_parts_and_preserves_source() {
    let encoded = include_str!("../../../../../fixtures/owner-assist-chords.hex").trim();
    let data: Vec<u8> = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
        .collect();
    let project = Project::new(&data).unwrap();
    let prepared = PreparedDocument::with_training(
        &project,
        bank(),
        Tone::Classic,
        Some(StartupTraining {
            level: "medium".into(),
            speed: 100,
            hints: true,
            fixed: true,
            keyboard: keys::Mapping::Virtual,
            skill: None,
        }),
    )
    .unwrap();
    let session = &prepared.state.practice.as_ref().unwrap().session;
    assert_eq!(session.assigned().len(), 12);
    assert!(session.fixed_song());
    assert!(session.assigned().iter().any(|&human| human));
    assert!(session.assigned().iter().any(|&human| !human));
    assert_eq!(project.bytes(), data);
}

#[test]
fn prepared_assist_keeps_one_payload_through_small_stack_finish_and_exchange() {
    // The native C13 failures all moved a prepared Assist through the library
    // completion chain. Model that call depth below half the Windows main
    // stack, using the actual finish/publication payload and idle player.
    assert!(size_of::<PreparedDocument>() <= 4 * 1024);
    assert!(size_of::<Take>() <= 4 * 1024);

    #[inline(never)]
    fn finish_at_depth(prepared: PreparedDocument, depth: usize) -> Take {
        let allocation = std::ptr::from_ref(prepared.state.as_ref()) as usize;
        let take = if depth == 0 {
            prepared
                .finish_player(true, Some("retained source"), Some((125, 7)))
                .unwrap()
        } else {
            finish_at_depth(std::hint::black_box(prepared), depth - 1)
        };
        // Keep the callers alive until finish returns; this is not a tail call.
        assert_eq!(
            std::ptr::from_ref(take.state.as_ref()) as usize,
            std::hint::black_box(allocation)
        );
        take
    }

    // The measured profile owns the 61-key Virtual Piano layout. This basic
    // chord fixture keeps every assigned pitch within that same production map.
    let encoded = include_str!("../../../../../fixtures/owner-assist-chords.hex").trim();
    let data: Vec<u8> = (0..encoded.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
        .collect();
    let project = Project::new(&data).unwrap();
    let original = project.bytes().to_vec();
    for (fixed, speed) in [(true, 85), (false, 70)] {
        let options = || StartupTraining {
            level: "easy".into(),
            speed,
            hints: true,
            fixed,
            keyboard: keys::Mapping::Virtual,
            skill: Some(
                pianino_assist::fixed::Skill::decode(&crate::training::profile::fixture(13.25))
                    .unwrap(),
            ),
        };
        let prepared =
            PreparedDocument::with_training(&project, bank(), Tone::Classic, Some(options()))
                .unwrap();
        let new_id = prepared
            .state
            .practice
            .as_ref()
            .unwrap()
            .session
            .take_identity();
        let new_assigned = prepared
            .state
            .practice
            .as_ref()
            .unwrap()
            .session
            .assigned()
            .as_ptr() as usize;
        let mut current =
            PreparedDocument::with_training(&project, bank(), Tone::Classic, Some(options()))
                .unwrap()
                .finish_player(true, Some("previous source"), None)
                .unwrap();
        current.ordinary_assist();
        let old_id = current
            .state
            .practice
            .as_ref()
            .unwrap()
            .session
            .take_identity();
        assert_ne!(new_id, old_id);
        let before = current.player.read();
        std::thread::Builder::new()
            .name("bounded source publication".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let mut next = finish_at_depth(prepared, 12);
                let training = next.state.practice.as_ref().unwrap();
                assert_eq!(training.session.take_identity(), new_id);
                assert_eq!(training.session.assigned().as_ptr() as usize, new_assigned);
                assert_eq!(training.session.speed(), speed);
                assert_eq!(training.session.fixed_song(), fixed);
                assert_eq!(training.skill.as_ref().unwrap().offset_ms(), 13.25);
                assert!(training.session.applied_timing().is_none());
                assert_eq!(next.player.read(), (Phase::Ready, 0));

                // The production publication swaps in place. Retiring or
                // returning to the old owner must retain its exact take and
                // cursor, without cloning a score or starting either player.
                let state = current.state.as_mut();
                next.exchange_fields(
                    &mut current.player,
                    &mut state.practice,
                    &mut state.chart,
                    &mut state.duration,
                );
                assert_eq!(
                    current
                        .state
                        .practice
                        .as_ref()
                        .unwrap()
                        .session
                        .take_identity(),
                    new_id
                );
                assert_eq!(
                    next.state
                        .practice
                        .as_ref()
                        .unwrap()
                        .session
                        .take_identity(),
                    old_id
                );
                assert!(next.state.practice.as_ref().unwrap().normal_controls);
                assert_eq!(next.player.read(), before);
                assert_eq!(current.player.read(), (Phase::Ready, 0));
                let state = current.state.as_mut();
                next.exchange_fields(
                    &mut current.player,
                    &mut state.practice,
                    &mut state.chart,
                    &mut state.duration,
                );
                assert_eq!(
                    current
                        .state
                        .practice
                        .as_ref()
                        .unwrap()
                        .session
                        .take_identity(),
                    old_id
                );
                assert_eq!(current.player.read(), before);
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(project.bytes(), original);
    }
}
