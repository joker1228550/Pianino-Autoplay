use super::*;
use crate::acapella::{
    chord_hint::{ChordHint, CueState},
    commands::ControlPhase,
    input::Edge,
};
use pianino_midi::Project;
use std::cell::{Cell, RefCell};

struct Keyboard {
    current: Cell<bool>,
    held: RefCell<Vec<PhysicalKey>>,
    reads: Cell<usize>,
    lose_at: Cell<Option<usize>>,
    failed: Cell<bool>,
}

impl Default for Keyboard {
    fn default() -> Self {
        Self {
            current: Cell::new(true),
            held: RefCell::new(Vec::new()),
            reads: Cell::new(0),
            lose_at: Cell::new(None),
            failed: Cell::new(false),
        }
    }
}

impl Keyboard {
    fn hold(&self, code: u16, down: bool) {
        let mut held = self.held.borrow_mut();
        held.retain(|&key| key != PhysicalKey(code));
        if down {
            held.push(PhysicalKey(code));
        }
    }

    fn pitch(&self, pitch: u8, down: bool) {
        let key = Mapping::Virtual.preparation()[usize::from(pitch)].unwrap();
        self.hold(0x2a, key.shift && down);
        self.hold(u16::from(key.code), down);
    }
}

impl InputBackend for Keyboard {
    fn target_current(&self) -> bool {
        self.current.get()
    }

    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
        let reads = self.reads.get() + 1;
        self.reads.set(reads);
        if self.lose_at.get() == Some(reads) {
            self.current.set(false);
        }
        if self.failed.get() {
            return Err("fixture keyboard unavailable".into());
        }
        Ok(self.held.borrow().contains(&key))
    }

    fn send(&mut self, _: PhysicalKey, _: Edge) -> Result<(), String> {
        panic!("manual Guide must never emit a key, including Stop/cleanup")
    }
}

fn session() -> Session {
    let project = Project::open(include_bytes!("../../../../../fixtures/t10-chords.mid")).unwrap();
    Session::prepare(project.song(), Mapping::Virtual, &AtomicBool::new(false)).unwrap()
}

fn tap(session: &mut Session, keyboard: &Keyboard, pitch: u8) {
    keyboard.pitch(pitch, true);
    session.tick(keyboard).unwrap();
    keyboard.pitch(pitch, false);
    session.tick(keyboard).unwrap();
}

#[test]
fn one_keyboard_sample_cannot_complete_future_chords() {
    let project = Project::open(include_bytes!("../../../../../fixtures/t10-chords.mid")).unwrap();
    let mut song = project.song().clone();
    let mut positions: Vec<_> = Mapping::Virtual
        .preparation()
        .into_iter()
        .enumerate()
        .filter_map(|(pitch, key)| {
            key.filter(|key| !key.shift)
                .map(|key| (key.code, pitch as u8))
        })
        .collect();
    positions.sort_unstable();
    let pitches: Vec<_> = positions.iter().take(3).map(|(_, pitch)| *pitch).collect();
    let template = song.notes[0].clone();
    song.notes = pitches
        .iter()
        .enumerate()
        .map(|(index, &pitch)| {
            let mut note = template.clone();
            note.pitch = pitch;
            note.start_tick = index as u64 * 480;
            note.end_tick = note.start_tick + 240;
            note.start_us = song.tempo_map.tick_to_us(note.start_tick).unwrap();
            note.end_us = song.tempo_map.tick_to_us(note.end_tick).unwrap();
            note
        })
        .collect();
    song.duration_ticks = 1440;
    song.duration_us = song.tempo_map.tick_to_us(song.duration_ticks).unwrap();
    let mut session = Session::prepare(&song, Mapping::Virtual, &AtomicBool::new(false)).unwrap();
    let keyboard = Keyboard::default();
    session.start(&keyboard).unwrap();
    for &pitch in &pitches {
        keyboard.pitch(pitch, true);
    }
    session.tick(&keyboard).unwrap();
    assert_eq!(session.progress().chord, (1, 3));
    assert_eq!(session.progress().hits, 1);
    assert_eq!(session.progress().extras, 2);
    for _ in 0..3 {
        session.tick(&keyboard).unwrap();
        assert_eq!(session.progress().chord, (1, 3));
    }
    for &pitch in &pitches[1..] {
        keyboard.pitch(pitch, false);
        session.tick(&keyboard).unwrap();
        tap(&mut session, &keyboard, pitch);
    }
    assert_eq!(session.progress().state, State::Completed);
    assert_eq!(session.progress().hits, 3);
}

#[test]
fn explicit_start_seeds_held_keys_and_repeated_start_never_restarts_the_guide() {
    let mut session = session();
    let keyboard = Keyboard::default();
    keyboard.pitch(60, true);
    session.tick(&keyboard).unwrap();
    assert_eq!(keyboard.reads.get(), 0);
    session.start(&keyboard).unwrap();
    session.tick(&keyboard).unwrap();
    assert_eq!(session.progress().hits, 0);
    keyboard.pitch(60, false);
    session.tick(&keyboard).unwrap();
    tap(&mut session, &keyboard, 60);
    let before = session.progress();
    assert_eq!(before.hits, 1);
    assert!(session.start(&keyboard).is_err());
    assert_eq!(session.progress(), before);
    for _ in 0..1000 {
        session.tick(&keyboard).unwrap();
    }
    assert_eq!(session.progress(), before, "idle never advances a chord");
    session.stop();
    assert_eq!(session.progress().state, State::Stopped);
    let reads = keyboard.reads.get();
    session.tick(&keyboard).unwrap();
    assert_eq!(keyboard.reads.get(), reads);
    assert!(session.resume(&keyboard).is_err());
}

#[test]
fn pause_keeps_partial_chord_but_requires_release_and_fresh_attack_on_resume() {
    let mut session = session();
    let keyboard = Keyboard::default();
    session.start(&keyboard).unwrap();
    tap(&mut session, &keyboard, 60);
    session.pause().unwrap();
    keyboard.pitch(61, true);
    session.tick(&keyboard).unwrap();
    assert_eq!(session.progress().hits, 1);
    session.resume(&keyboard).unwrap();
    session.tick(&keyboard).unwrap();
    assert_eq!(session.progress().hits, 1);
    keyboard.pitch(61, false);
    session.tick(&keyboard).unwrap();
    tap(&mut session, &keyboard, 61);
    tap(&mut session, &keyboard, 64);
    assert_eq!(session.progress().chord, (1, 3));
    assert_eq!(session.progress().hits, 3);
}

#[test]
fn focus_loss_before_or_inside_sampling_stops_without_partial_chord_credit() {
    for read in [0, 1, 6, 7, 14] {
        let mut session = session();
        let keyboard = Keyboard::default();
        session.start(&keyboard).unwrap();
        keyboard.pitch(60, true);
        if read == 0 {
            keyboard.current.set(false);
        } else {
            keyboard.lose_at.set(Some(keyboard.reads.get() + read));
        }
        assert!(session.tick(&keyboard).is_err());
        assert_eq!(session.progress().state, State::Stopped);
        assert_eq!(session.progress().hits, 0);
        keyboard.current.set(true);
        session.tick(&keyboard).unwrap();
        assert!(
            session.resume(&keyboard).is_err(),
            "a lost target never auto-resumes"
        );
        assert_eq!(session.progress().hits, 0);
    }
}

#[test]
fn input_error_and_paused_target_loss_are_terminal_without_key_emission() {
    for paused in [false, true] {
        let mut session = session();
        let keyboard = Keyboard::default();
        session.start(&keyboard).unwrap();
        if paused {
            session.pause().unwrap();
            keyboard.current.set(false);
        } else {
            keyboard.failed.set(true);
        }
        assert!(session.tick(&keyboard).is_err());
        assert_eq!(session.progress().state, State::Stopped);
        session.stop();
    }
}

#[test]
fn system_modifiers_do_not_become_notes_and_shift_release_keeps_original_pitch() {
    for modifier in [0x1d, 0xe01d, 0x38, 0xe038, 0xe05b, 0xe05c] {
        let mut session = session();
        let keyboard = Keyboard::default();
        session.start(&keyboard).unwrap();
        keyboard.hold(modifier, true);
        keyboard.pitch(60, true);
        session.tick(&keyboard).unwrap();
        keyboard.hold(modifier, false);
        session.tick(&keyboard).unwrap();
        assert_eq!(session.progress().hits, 0);
        keyboard.pitch(60, false);
        session.tick(&keyboard).unwrap();
        tap(&mut session, &keyboard, 60);
        assert_eq!(session.progress().hits, 1);
    }
    let mut session = session();
    let keyboard = Keyboard::default();
    session.start(&keyboard).unwrap();
    keyboard.pitch(61, true);
    session.tick(&keyboard).unwrap();
    keyboard.hold(0x2a, false);
    session.tick(&keyboard).unwrap();
    keyboard.pitch(61, false);
    session.tick(&keyboard).unwrap();
    tap(&mut session, &keyboard, 60);
    tap(&mut session, &keyboard, 64);
    assert_eq!(session.progress().chord, (1, 3));
    assert_eq!(session.progress().extras, 0);
}

#[test]
fn paused_seek_clears_old_credit_and_completion_requires_every_current_chord() {
    let mut session = session();
    let keyboard = Keyboard::default();
    session.start(&keyboard).unwrap();
    tap(&mut session, &keyboard, 60);
    assert!(session.seek(0).is_err());
    session.pause().unwrap();
    session.seek(0).unwrap();
    assert_eq!(session.progress().hits, 0);
    session.resume(&keyboard).unwrap();
    while session.progress().state == State::Playing {
        let keys: Vec<_> = session.progress().chord_keys.unwrap().keys().collect();
        for (pitch, accepted) in keys {
            if !accepted {
                tap(&mut session, &keyboard, pitch);
            }
        }
    }
    let done = session.progress();
    assert_eq!(done.state, State::Completed);
    assert_eq!(done.chord.0, done.chord.1);
    assert_eq!(done.hits, done.total_notes);
    assert_eq!(done.frame, done.duration);
    session.stop();
    assert_eq!(session.progress(), done);
}

#[test]
fn existing_game_overlay_hint_has_every_key_and_keeps_partial_credit_on_pause() {
    let project = Project::open(include_bytes!("../../../../../fixtures/t10-wide.mid")).unwrap();
    let mut session =
        Session::prepare(project.song(), Mapping::Virtual, &AtomicBool::new(false)).unwrap();
    let keyboard = Keyboard::default();
    session.start(&keyboard).unwrap();
    tap(&mut session, &keyboard, 36);
    session.pause().unwrap();
    let state = session.progress();
    let hint = ChordHint::from_guide(
        Mapping::Virtual,
        ControlPhase::Paused,
        Some(state.chord),
        state.chord_keys,
        true,
    )
    .unwrap()
    .unwrap();
    assert_eq!(hint.state, CueState::Paused);
    assert_eq!(hint.keys().len(), 61);
    assert_eq!(hint.keys().iter().filter(|key| key.accepted).count(), 1);
    assert!(hint.keys().iter().all(|key| key.legend != 0));
}

#[test]
fn cancelled_or_unrepresentable_manual_plan_never_becomes_armed() {
    let project = Project::open(include_bytes!("../../../../../fixtures/t10-wide.mid")).unwrap();
    assert!(Session::prepare(project.song(), Mapping::Virtual, &AtomicBool::new(true)).is_err());
    assert!(Session::prepare(project.song(), Mapping::Studio, &AtomicBool::new(false)).is_err());
}

#[test]
fn reviewed_exercises_reach_the_manual_guide_with_every_chord_pitch() {
    use pianino_assist::majestic::{self, Tempo};
    let project = Project::open(include_bytes!("../../../../../fixtures/t10-chords.mid")).unwrap();
    let review = majestic::prepare(&project, &Mapping::Virtual.preparation(), Tempo::Keep).unwrap();
    let session =
        Session::prepare(&review.song, Mapping::Virtual, &AtomicBool::new(false)).unwrap();
    assert_eq!(session.progress().chord, (0, 3));
    assert_eq!(
        session
            .progress()
            .chord_keys
            .unwrap()
            .keys()
            .map(|(pitch, _)| pitch)
            .collect::<Vec<_>>(),
        [60, 61, 64]
    );

    let project = Project::open(include_bytes!("../../../../../fixtures/t10-wide.mid")).unwrap();
    let review = majestic::prepare(&project, &Mapping::Virtual.preparation(), Tempo::Keep).unwrap();
    let session =
        Session::prepare(&review.song, Mapping::Virtual, &AtomicBool::new(false)).unwrap();
    assert_eq!(session.progress().chord_keys.unwrap().total(), 61);
}
