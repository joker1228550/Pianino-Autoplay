use super::*;

fn source() -> Song {
    let mut song = crate::practice::session::tests::song((0..8).flat_map(|phrase| {
        (0..8).flat_map(move |beat| {
            let at = phrase * 10_000 + beat * 500;
            [(at, 48), (at, 60)]
        })
    }));
    song.duration_ticks += 1000;
    song.duration_us += 1_000_000;
    song
}
fn mapping() -> Layout {
    const SCANS: [u8; 36] = [
        2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 30, 31, 32, 33, 34,
        35, 36, 37, 38, 44, 45, 46, 47, 48, 49, 50,
    ];
    std::array::from_fn(|pitch| {
        Skill::virtual_fingering(pitch as u8).map(|key| pianino_assist::majestic::Key {
            code: SCANS[usize::from(key.key)],
            shift: key.shift,
        })
    })
}
fn prepare(session: &Session, song: &Song) -> PreparedGameAdaptive {
    session
        .prepare_game_adaptive_virtual(song, &mapping(), (0.0, 0), 4000, &AtomicBool::new(false))
        .unwrap()
}

#[test]
fn adaptive_game_preparation_preserves_all_five_masks_and_exact_frames_without_starting() {
    let song = source();
    let original = song.clone();
    for measured in [false, true] {
        let skill = Skill::default();
        let session =
            Session::adaptive_virtual(&song, Level::Medium, measured.then_some(&skill)).unwrap();
        let prepared = prepare(&session, &song);
        assert_eq!(prepared.plan().checked_variants(), 40);
        assert_eq!(prepared.plan().commit_ahead_ms(), 4250);
        assert!(prepared.matches(&session, &song, (0.0, 0)));
        assert_eq!(
            prepared.plan().source().skill_identity().is_some(),
            measured
        );
        for phrase in 0..8 {
            for level in Level::ALL {
                let part = prepared.plan().phrase(phrase, level).unwrap();
                assert_eq!(
                    part.owners(),
                    &session.take.plan.as_ref().unwrap().fixed(level)[part.range()]
                );
            }
        }
        for (index, note) in prepared.plan().source().notes().iter().enumerate() {
            assert_eq!(
                (u128::from(note.start_us) * u128::from(RATE)).div_ceil(1_000_000) as u64,
                session.source.frames[index]
            );
            assert_eq!(
                (u128::from(note.end_us) * u128::from(RATE)).div_ceil(1_000_000) as u64,
                session.source.ends[index]
            );
        }
        assert_eq!(session.assigned(), prepared.assigned());
        assert!(session.events().is_empty());
        assert!(session.applied_timing().is_none());
    }
    assert_eq!(song, original);
}

#[test]
fn adaptive_game_rejects_changed_source_used_take_and_oversized_horizon() {
    let song = source();
    let mut session = Session::adaptive_virtual(&song, Level::Medium, None).unwrap();
    let prepared = prepare(&session, &song);
    let mut other = song.clone();
    other.notes[0].velocity += 1;
    assert!(!prepared.matches(&session, &other, (0.0, 0)));
    assert!(
        session
            .prepare_game_adaptive_virtual(
                &song,
                &mapping(),
                (0.0, 0),
                8251,
                &AtomicBool::new(false)
            )
            .is_err()
    );
    assert!(
        session
            .prepare_game_adaptive_virtual(
                &song,
                &mapping(),
                (0.0, 0),
                4000,
                &AtomicBool::new(true)
            )
            .is_err()
    );
    session.advance(0, 0).unwrap();
    assert!(!prepared.matches(&session, &song, (0.0, 0)));
    assert!(
        session
            .prepare_game_adaptive_virtual(
                &song,
                &mapping(),
                (0.0, 0),
                4000,
                &AtomicBool::new(false)
            )
            .is_err()
    );
}

#[test]
fn adaptive_signed_opening_is_separate_from_fixed_admission_and_keeps_actual_attack() {
    let song = source();
    let mut session = Session::adaptive_virtual(&song, Level::Medium, None).unwrap();
    let prepared = prepare(&session, &song);
    session
        .stage_prepared_game_adaptive_timing(&prepared, &song, (0.0, 0))
        .unwrap();
    let frame = -i64::from(RATE) * 40 / 1000;
    assert!(
        session.advance_game_pre_roll(frame).is_err(),
        "fixed entry still rejects adaptive take"
    );
    session
        .advance_game_adaptive_pre_roll(&prepared, frame)
        .unwrap();
    let pitch = prepared
        .plan()
        .source()
        .notes()
        .iter()
        .zip(prepared.plan().phrase(0, Level::Medium).unwrap().owners())
        .find(|(note, owner)| note.start_us == 0 && **owner == Owner::Human)
        .unwrap()
        .0
        .pitch;
    let hit = session
        .press_game_adaptive_pre_roll(&prepared, pitch, frame)
        .unwrap()
        .unwrap();
    assert_eq!(hit.grade, crate::practice::Grade::Perfect);
    assert_eq!(session.events()[0].actual_source_frame(), Some(frame));
    session.advance(0, 0).unwrap();
    assert!(
        session
            .advance_game_adaptive_pre_roll(&prepared, frame)
            .is_err()
    );
}
