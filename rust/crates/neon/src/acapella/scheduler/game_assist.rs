//! Consume a checked assignment without ever rebuilding the whole-song
//! automatic schedule. This is preparation only: the live Assist owner,
//! human-input observer and explicit Start still have to admit a session.
use super::*;
use pianino_assist::GameFixedPlan;
mod adaptive;
pub(crate) use adaptive::AdaptiveSchedule;

impl KeyPlan {
    /// Consume the exact Session assignment and its original end marker as
    /// one value. A future owner must revalidate PreparedGameFixed::matches
    /// and its own epoch/target immediately before committing a live start.
    pub fn prepare_fixed_game_session(
        prepared: &pianino_preview::practice::PreparedGameFixed,
        source_origin_ms: u16,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        Self::prepare_game_assist_cancellable(
            prepared.plan(),
            prepared.source_duration_frames(),
            source_origin_ms,
            stop,
        )
    }

    /// Prepare only the program's edges from an immutable fixed Assist plan.
    /// `source_origin_ms` is an explicit lead on the shared transport clock;
    /// it must accommodate any negative Shift edge. Source position zero is
    /// retained in `timeline().midi_start()`, including while seeking.
    /// The caller supplies the full duration on the same already-scaled source
    /// clock as the checked plan, including scaled trailing rests;
    /// the last assigned note is not a substitute for the original end marker.
    pub fn prepare_game_assist(
        checked: &GameFixedPlan,
        source_duration_frames: u64,
        source_origin_ms: u16,
    ) -> Result<Self, &'static str> {
        Self::prepare_game_assist_cancellable(
            checked,
            source_duration_frames,
            source_origin_ms,
            &AtomicBool::new(false),
        )
    }

    pub fn prepare_game_assist_cancellable(
        checked: &GameFixedPlan,
        source_duration_frames: u64,
        source_origin_ms: u16,
        stop: &AtomicBool,
    ) -> Result<Self, &'static str> {
        check(stop)?;
        let origin_us = u64::from(source_origin_ms) * 1000;
        let origin_frames = frames_ceil(origin_us)?;
        Timeline::midi_only_with_lead(source_duration_frames, origin_frames)?;
        let source_end = checked
            .source()
            .notes()
            .iter()
            .map(|note| note.end_us)
            .max()
            .ok_or(INVALID)?;
        let minimum_source_frames = u128::from(source_end) * u128::from(RATE) / 1_000_000;
        if source_duration_frames == 0 || u128::from(source_duration_frames) < minimum_source_frames
        {
            return Err("Длительность источника не покрывает подготовленную партию.");
        }
        let mut deadlines = Vec::new();
        deadlines
            .try_reserve_exact(checked.part().edges().len())
            .map_err(|_| INVALID)?;
        for (index, edge) in checked.part().edges().iter().enumerate() {
            if index % 256 == 0 {
                check(stop)?;
            }
            let at_us = i128::from(edge.at_us) + i128::from(origin_us);
            let at_us = u64::try_from(at_us)
                .map_err(|_| "До начала партии не хватает времени для подготовки Shift.")?;
            deadlines.push(KeyDeadline {
                at_us,
                code: edge.code,
                down: edge.down,
            });
        }
        // Assist has its own 15/12/8 ms contract. It does not inherit the
        // ordinary Automatic 20/20/2/4 profile or retime accepted notes.
        let timing = Timing {
            hold_ms: 15,
            key_gap_ms: 12,
            modifier_lead_ms: 8,
            max_notes_per_burst: 128,
            ..Timing::default()
        };
        let total_frames = source_duration_frames
            .checked_add(origin_frames)
            .ok_or(INVALID)?;
        let unplaced = Self::unplaced(&deadlines, total_frames, timing, stop)?;
        // These deadlines are already on the explicit shared clock. Calling
        // UnplacedPlan::place would add the lead a second time. Retain its
        // checked pairing/seek index and bind the original source origin.
        let release_tail_frames = unplaced
            .midi_frames
            .checked_sub(total_frames)
            .ok_or(INVALID)?;
        let timeline = Timeline::midi_only_with_lead_and_tail(
            source_duration_frames,
            origin_frames,
            release_tail_frames,
        )?;
        check(stop)?;
        Ok(Self {
            timeline,
            timing: unplaced.timing,
            events: unplaced.events,
            seek_masks: unplaced.seek_masks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Mapping;
    use pianino_assist::{Fingering, Level, LocalPlan, Owner, PartNote, PartProfile};

    #[test]
    fn fixed_session_bridge_uses_original_mask_clock_and_full_end_marker() {
        let mut track = vec![0, 255, 81, 3, 7, 161, 33, 0, 144, 36, 70];
        for _ in 0..8 {
            track.extend([100, 144, 60, 80, 20, 128, 60, 0]);
        }
        track.extend([0, 128, 36, 0, 100, 255, 47, 0]);
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
        bytes.extend((track.len() as u32).to_be_bytes());
        bytes.extend(track);
        let song = pianino_midi::parse(&bytes).unwrap();
        let rows: Vec<_> = song
            .notes
            .iter()
            .enumerate()
            .map(|(i, note)| pianino_assist::fixed::Assignment {
                id: i as i64 + 1,
                pitch: i32::from(note.pitch),
                key: if note.pitch == 36 { 49 } else { 84 },
                modifier: 0,
                key_position: if note.pitch == 36 { 0 } else { 14 },
                start_ms: note.start_us as f64 / 1000.,
                duration_ms: (note.end_us - note.start_us) as f64 / 1000.,
                owner: i32::from(note.pitch != 36),
                auto_supported: true,
            })
            .collect();
        for speed in [50, 70, 85, 100] {
            let mut session =
                pianino_preview::practice::Session::new(&song, "medium", speed).unwrap();
            session.restart_virtual(speed, &rows).unwrap();
            let prepared = session
                .prepare_game_fixed_virtual(
                    &song,
                    &Mapping::Virtual.preparation(),
                    (0., 0),
                    &AtomicBool::new(false),
                )
                .unwrap();
            let plan = KeyPlan::prepare_fixed_game_session(&prepared, 10, &AtomicBool::new(false))
                .unwrap();
            assert_eq!(
                plan.timeline().midi_frames(),
                prepared.source_duration_frames()
            );
            assert_eq!(plan.timeline().midi_start(), 441);
            assert_eq!(plan.events().len(), 16);
            let piano_code = Mapping::Virtual.preparation()[60].unwrap().code;
            let human_code = Mapping::Virtual.preparation()[36].unwrap().code;
            assert!(
                plan.events()
                    .iter()
                    .all(|edge| edge.code == piano_code && edge.code != human_code)
            );
            let expected: Vec<_> = song
                .notes
                .iter()
                .filter(|note| note.pitch == 60)
                .flat_map(|note| [note.start_tick, note.end_tick])
                .map(|tick| {
                    441 + pianino_preview::scaled_frame(
                        song.tempo_map.tick_to_frame(tick, RATE).unwrap(),
                        speed,
                    )
                })
                .collect();
            assert_eq!(
                plan.events()
                    .iter()
                    .map(|edge| edge.frame)
                    .collect::<Vec<_>>(),
                expected
            );
            assert!(prepared.matches(&session, &song, (0., 0)));
            assert!(session.events().is_empty());
            assert!(
                KeyPlan::prepare_fixed_game_session(&prepared, 10, &AtomicBool::new(true)).is_err()
            );
        }
    }

    fn fixture(shifted: bool) -> GameFixedPlan {
        fixture_with_tail(shifted, false)
    }

    fn fixture_with_tail(shifted: bool, terminal_shift: bool) -> GameFixedPlan {
        let mut rows = vec![
            (11, if shifted { 37 } else { 36 }, 0, 15_000, false),
            (12, 60, 500_000, 560_000, true),
            (13, 36, 1_000_000, 1_020_000, false),
            (14, 60, 1_500_000, 1_560_000, true),
        ];
        if terminal_shift {
            rows.push((15, 37, 2_000_000, 2_015_000, false));
        }
        let notes = rows
            .into_iter()
            .map(|(id, pitch, start_us, end_us, human)| PartNote {
                id,
                pitch,
                start_us,
                end_us,
                input: human.then_some(Fingering {
                    key: 14,
                    shift: false,
                }),
                melody: human,
                piano_supported: true,
            })
            .collect::<Vec<_>>();
        let profile = PartProfile {
            notes_per_second: 4.,
            held_keys: 1,
            repeat_ms: 90.,
            lowest: 36,
            highest: 96,
            travel_us: 0,
            shift_us: 0,
            chords: vec![u128::MAX],
        };
        let local = LocalPlan::prepare(&notes, &profile, 100, Some(Level::Medium)).unwrap();
        let mut owners = vec![Owner::Piano, Owner::Human, Owner::Piano, Owner::Human];
        if terminal_shift {
            owners.push(Owner::Piano);
        }
        assert_eq!(local.fixed(Level::Medium), owners);
        GameFixedPlan::from_local(&local, Level::Medium, &Mapping::Virtual.preparation(), 0.)
            .unwrap()
    }

    #[test]
    fn checked_game_plan_sends_only_its_program_edges_on_one_explicit_clock() {
        let game = fixture(true);
        let original_notes = game.source().notes().to_vec();
        let original_edges = game.part().edges().to_vec();
        assert_eq!(original_edges[0].at_us, -8_000);
        let plan =
            KeyPlan::prepare_game_assist(&game, frames_ceil(2_000_000).unwrap(), 10).unwrap();
        assert_eq!(plan.timeline().midi_start(), 441);
        assert_eq!(plan.timeline().midi_position(440), None);
        assert_eq!(plan.timeline().midi_position(441), Some(0));
        assert_eq!(plan.timeline().vocal_frames(), 0);
        assert_eq!(
            plan.timeline().midi_frames(),
            frames_ceil(2_000_000).unwrap()
        );
        assert_eq!(plan.events().len(), 6);
        assert_eq!(plan.timing.hold_ms, 15);
        assert_eq!(plan.timing.key_gap_ms, 12);
        assert_eq!(plan.timing.modifier_lead_ms, 8);
        for (event, original) in plan.events().iter().zip(&original_edges) {
            assert_eq!(
                event.frame,
                frames_ceil((original.at_us + 10_000) as u64).unwrap()
            );
            assert_eq!((event.code, event.down), (original.code, original.down));
            assert!(original.note_id.is_none_or(|id| id == 11 || id == 13));
        }
        let events = plan.events().to_vec();
        let duration = plan.timeline().duration();
        let mut driver = plan.driver(12).unwrap();
        let mut sent = Vec::new();
        for event in &events {
            driver
                .advance(
                    event.frame,
                    || event.frame * 1000 / u64::from(RATE),
                    |key, edge| {
                        sent.push((key.0 as u8, edge == Edge::Down));
                        Ok(())
                    },
                )
                .unwrap();
        }
        driver
            .advance(
                duration,
                || duration * 1000 / u64::from(RATE),
                |_, _| panic!("human-only tail or completion generated an extra key edge"),
            )
            .unwrap();
        assert!(driver.finished());
        assert_eq!(
            sent,
            events
                .iter()
                .map(|event| (event.code, event.down))
                .collect::<Vec<_>>()
        );
        assert_eq!(game.source().notes(), original_notes);
        assert_eq!(game.part().edges(), original_edges);
    }

    #[test]
    fn seek_into_a_human_note_restores_no_human_or_expired_program_key() {
        let game = fixture(true);
        let plan =
            KeyPlan::prepare_game_assist(&game, frames_ceil(2_000_000).unwrap(), 10).unwrap();
        let target = plan.timeline().midi_start() + frames_ceil(520_000).unwrap();
        let mut driver = plan.driver(12).unwrap();
        driver.pause(530);
        driver.seek(target).unwrap();
        driver.resume();
        driver
            .advance(
                target,
                || 530,
                |_, _| panic!("a human note was treated as an automatic held key"),
            )
            .unwrap();
        assert_eq!(driver.held, 0);
        assert_eq!(driver.stats().restored, 0);
        assert!(driver.stats().skipped > 0);
    }

    #[test]
    fn missing_lead_and_cancelled_preparation_leave_the_checked_source_intact() {
        let game = fixture(true);
        let before = game.part().edges().to_vec();
        let duration = frames_ceil(2_000_000).unwrap();
        assert!(KeyPlan::prepare_game_assist(&game, duration, 0).is_err());
        assert!(KeyPlan::prepare_game_assist(&game, duration, 7).is_err());
        assert!(KeyPlan::prepare_game_assist(&game, duration, 8).is_ok());
        assert!(KeyPlan::prepare_game_assist(&game, 1, 10).is_err());
        assert!(
            KeyPlan::prepare_game_assist_cancellable(&game, duration, 10, &AtomicBool::new(true))
                .is_err()
        );
        assert_eq!(game.part().edges(), before);
        let unshifted = fixture(false);
        assert!(KeyPlan::prepare_game_assist(&unshifted, duration, 0).is_ok());
    }

    #[test]
    fn final_shift_release_drains_after_the_unchanged_source_end() {
        let game = fixture_with_tail(true, true);
        // A canonical source clock may end on the lower integral frame;
        // physical releases retain their independently rounded deadlines.
        let source_frames = 2_015_000 * u64::from(RATE) / 1_000_000;
        let plan = KeyPlan::prepare_game_assist(&game, source_frames, 10).unwrap();
        let timeline = plan.timeline();
        let source_end = timeline.midi_start() + source_frames;
        assert_eq!(timeline.midi_frames(), source_frames);
        assert_eq!(
            timeline.midi_position(source_end - 1),
            Some(source_frames - 1)
        );
        assert_eq!(timeline.midi_position(source_end), None);
        assert!(timeline.duration() > source_end);
        let last = plan.events().last().unwrap();
        assert_eq!((last.code, last.down), (SHIFT, false));
        assert_eq!(timeline.duration(), last.frame + 1);
        let events = plan.events().to_vec();
        let mut driver = plan.driver(12).unwrap();
        let mut sent = Vec::new();
        for event in &events {
            driver
                .advance(
                    event.frame,
                    || event.frame * 1000 / u64::from(RATE),
                    |key, edge| {
                        sent.push((key.0 as u8, edge == Edge::Down));
                        Ok(())
                    },
                )
                .unwrap();
        }
        driver
            .advance(
                timeline.duration(),
                || timeline.duration() * 1000 / u64::from(RATE),
                |_, _| panic!("release drain generated an extra attack"),
            )
            .unwrap();
        assert!(driver.finished());
        assert_eq!(
            sent,
            events
                .iter()
                .map(|event| (event.code, event.down))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn explicit_source_lead_keeps_notes_only_duration_bounds() {
        let maximum = super::super::super::audio::MAX_PERFORMANCE_FRAMES;
        assert!(Timeline::midi_only_with_lead(0, 441).is_err());
        assert!(Timeline::midi_only_with_lead(1, u64::MAX).is_err());
        assert!(Timeline::midi_only_with_lead(maximum, 1).is_err());
        assert!(Timeline::midi_only_with_lead_and_tail(maximum - 441, 441, 1).is_err());
        let at_limit = Timeline::midi_only_with_lead(maximum - 441, 441).unwrap();
        assert_eq!(at_limit.duration(), maximum);
        assert_eq!(at_limit.midi_start(), 441);
        assert_eq!(at_limit.vocal_frames(), 0);
        assert_eq!(
            Timeline::midi_only(1000).unwrap(),
            Timeline::midi_only_with_lead(1000, 0).unwrap()
        );
    }
}
