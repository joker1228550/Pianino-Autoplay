//! Preserve source time for unedited 3.x keyboard voices. Never pair a
//! changed projection with timings recovered by index from the archive.
use crate::keys::Mapping;
use pianino_assist::fixed::Assignment;
use pianino_midi::{Project, Song};

pub(crate) fn sheet_clock(project: &Project) -> Option<Vec<(f64, f64)>> {
    let sheet = project.sheet()?;
    let original = project.original();
    let current = project.song();
    if !project.edits().is_empty()
        || current.notes != original.notes
        || sheet.notes.len() != current.notes.len()
    {
        return None;
    }
    Some(
        sheet
            .notes
            .iter()
            .map(|n| (n.start_ms, n.duration_ms))
            .collect(),
    )
}

pub(crate) fn voices(
    song: &Song,
    clock: Option<&[(f64, f64)]>,
) -> Result<Vec<Assignment>, &'static str> {
    const BAD: &str = "Не удалось сопоставить время нот";
    if clock.is_some_and(|c| c.len() != song.notes.len()) {
        return Err(BAD);
    }
    let layout = Mapping::Virtual.record_keys();
    let mut notes = Vec::with_capacity(song.notes.len());
    for (i, n) in song.notes.iter().enumerate() {
        let mapped = layout.get(usize::from(n.pitch)).ok_or(BAD)?.as_ref();
        // A note outside the input range still belongs to the original local
        // accompaniment. This sentinel never describes a physical game key.
        let (key, modifier, key_position) = mapped.copied().unwrap_or((0, 0, -1));
        let (start_ms, duration_ms) = if let Some(c) = clock {
            c[i]
        } else {
            let start = song.tempo_map.legacy_millis(n.start_tick).ok_or(BAD)?;
            let end = song.tempo_map.legacy_millis(n.end_tick).ok_or(BAD)?;
            (start, end - start)
        };
        notes.push(Assignment {
            id: i as i64 + 1,
            pitch: i32::from(n.pitch),
            key,
            modifier,
            key_position,
            start_ms,
            duration_ms,
            owner: 1,
            auto_supported: mapped.is_some(),
        });
    }
    Ok(notes)
}

/// Preserve the strict legacy planner for all playable voices. Local audio
/// can render other pitches, but they must never become expected key presses.
/// The original order, MIDI identities and clock are retained in both paths.
pub(crate) fn allocate_local(
    notes: &mut [Assignment],
    level: i32,
    speed: u8,
    skill: &pianino_assist::fixed::Skill,
) -> Result<(), &'static str> {
    const BAD: &str = "Не удалось распределить партию Virtual Piano";
    if notes.iter().all(|n| n.auto_supported) {
        return pianino_assist::fixed::with_skill(notes, level, speed, skill).map_err(|_| BAD);
    }
    let mut mapped: Vec<_> = notes.iter().filter(|n| n.auto_supported).copied().collect();
    if mapped.is_empty() {
        return Err("Нет нот в диапазоне клавиатуры Virtual Piano (C2–C7).");
    }
    pianino_assist::fixed::with_skill(&mut mapped, level, speed, skill).map_err(|_| BAD)?;
    let multiplier = 100.0 / f64::from(speed);
    let mut selected = mapped.into_iter();
    for note in notes {
        if note.auto_supported {
            *note = selected.next().expect("same mapped voice inventory");
        } else {
            note.owner = 1;
            note.start_ms *= multiplier;
            note.duration_ms *= multiplier;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_assist::fixed::{conservative, identity};
    use pianino_preview::practice::Session;

    // Full unmodified .NET loader and planner output from run 49690206622.
    fn compare(data: &[u8], expected: [&str; 4]) {
        let project = Project::open(data).unwrap();
        let clock = sheet_clock(&project);
        for (speed, hash) in [100, 85, 70, 50].into_iter().zip(expected) {
            let mut notes = voices(project.song(), clock.as_deref()).unwrap();
            conservative(&mut notes, 1, speed).unwrap();
            let mut run = Session::new(project.song(), "easy", speed).unwrap();
            assert!(run.stage_skill(5.0).is_err());
            run.restart_virtual(speed, &notes).unwrap();
            run.stage_timing(40_000, 1).unwrap();
            run.stage_skill(-12.3456789).unwrap();
            assert!(run.stage_skill(f64::NAN).is_err());
            let mask: Vec<_> = notes.iter().map(|n| n.owner == 0).collect();
            assert_eq!(run.assigned(), mask);
            assert_eq!(run.total(), mask.iter().filter(|&&v| v).count());
            assert!(run.fixed_song());
            assert!(run.restart_virtual(speed, &notes[1..]).is_err());
            assert_eq!(run.assigned(), mask);
            run.advance(0, 0).unwrap();
            run.stage_timing(99_000, 2).unwrap();
            assert_eq!(run.applied_offset_ms(), Some(-12.3456789));
            assert_eq!(run.applied_offset_us(), Some(-12346));
            run.advance(2_000_000, 2_000_000).unwrap();
            run.finish().unwrap();
            assert_eq!(run.score().results.miss as usize, run.total());
            assert_eq!(
                identity(&notes, 1, 0.0).unwrap().hash,
                hash,
                "speed={speed}"
            );
        }
        assert_eq!(project.bytes(), data);
    }

    #[test]
    fn local_assist_keeps_out_of_range_notes_as_accompaniment() {
        let original = include_bytes!("../../../../fixtures/neon-etude.mid");
        let project = Project::open(original).unwrap();
        let mut notes = voices(project.song(), sheet_clock(&project).as_deref()).unwrap();
        assert!(notes.iter().any(|n| !n.auto_supported));
        assert!(notes.iter().any(|n| n.auto_supported));
        let source = notes.clone();
        allocate_local(&mut notes, 0, 85, &Default::default()).unwrap();
        let mut session = Session::new(project.song(), "beginner", 85).unwrap();
        session.restart_virtual(85, &notes).unwrap();
        assert!(session.total() > 0);
        for ((before, after), &human) in source.iter().zip(&notes).zip(session.assigned()) {
            assert_eq!((before.id, before.pitch), (after.id, after.pitch));
            assert_eq!(after.start_ms, before.start_ms * (100.0 / 85.0));
            if !before.auto_supported {
                assert_eq!(
                    (after.key, after.modifier, after.key_position, after.owner),
                    (0, 0, -1, 1)
                );
                assert!(!human);
            }
        }
        let bad = notes.iter().position(|n| !n.auto_supported).unwrap();
        notes[bad].owner = 0;
        let accepted = session.assigned().to_vec();
        assert!(session.restart_virtual(85, &notes).is_err());
        assert_eq!(session.assigned(), accepted);
        assert_eq!(project.bytes(), original);
    }

    #[test]
    fn restored_timed_scores() {
        compare(
            include_bytes!("../../../../progress/M1-legacy31/fixtures/timed.autoplay"),
            [
                "e0e9394a9d3ceb3329a06c53b9a290d12e070ac9a0cb1453dca5ff51a4225575",
                "93f248a34bbd0af49ced88d81920598002f4e9f25617054039a52506b0624224",
                "5cc94ffaaee37a5b65ef5390835a68acb56eee5ea1f8a395a103aca5c1f853fe",
                "f0c66150c7772f963320b26a4e4051128ff3d859a5b4c592078dfcddc3ea0fa4",
            ],
        );
        compare(
            include_bytes!("../../../../fixtures/t05-dusk.autoplay"),
            [
                "a7d6662d37dbf797dbf20622ecedfd5a24a490b31c9d1bf5b5e3d4bb4f92fea5",
                "b27a9dd106397618a708a7f8f5ca9fdbc12e1baf3023d8a9ac61a5ef5ec8dfec",
                "e08022e25f2a7fb6fed9dde09b9edc781aa993344945e64983939dd2fc268579",
                "262c3f1bb2ca4c6d9bd10c3c5a860fa4a748757d9bc37e93d868e03c9fa4c144",
            ],
        );
    }

    #[test]
    fn fractional_tick_chords() {
        let data = [
            77, 84, 104, 100, 0, 0, 0, 6, 0, 0, 0, 1, 0, 96, 77, 84, 114, 107, 0, 0, 0, 46, 96,
            144, 48, 70, 0, 144, 60, 82, 19, 128, 48, 0, 19, 128, 60, 0, 129, 15, 144, 61, 90, 24,
            128, 61, 0, 129, 15, 144, 48, 68, 0, 144, 60, 92, 19, 128, 48, 0, 0, 128, 60, 0, 24,
            255, 47, 0,
        ];
        compare(
            &data,
            [
                "be68e62aedd1ffef5dff0a89f21fc6d612124607cb24bced3716aece227e84dd",
                "f4b86039dea66969041905d32de14a97816f64f07f89df8952dd1297af8a3615",
                "cb53db84601a8c13b53283d619968d21222d7bede504806eaf4cbec4fb479853",
                "08f62614e0ca26fd4c5b39c28501d8372b7bc96b4a780b096edd7f622ca4a2cd",
            ],
        );
    }
}
