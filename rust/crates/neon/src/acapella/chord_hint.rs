//! Bounded, read-only presentation of manual Guide/Continuous cues and the
//! scored Assist human onset. No clock, advancing cursor or command authority.
use super::{
    commands::ControlPhase,
    continuous_cue::{ContinuousCue, CuePosition},
    manual_sync::ChordKeys,
};
use crate::keys::Mapping;

const INVALID: &str = "Подсказка аккорда не соответствует текущей раскладке.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CueState {
    Waiting,
    Upcoming,
    Current,
    BeforeMidi,
    Rest,
    Paused,
    Completed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyHint {
    pub pitch: u8,
    /// The physical US key legend, independent of the Windows language.
    pub legend: u8,
    pub shifted: bool,
    pub accepted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChordHint {
    pub state: CueState,
    pub completed: usize,
    pub total: usize,
    continuous_position: Option<CuePosition>,
    game_onset: Option<u64>,
    keys: [KeyHint; 61],
    len: usize,
}

impl ChordHint {
    pub fn from_guide(
        mapping: Mapping,
        phase: ControlPhase,
        progress: Option<(usize, usize)>,
        keys: Option<ChordKeys>,
        waiting: bool,
    ) -> Result<Option<Self>, &'static str> {
        if !matches!(phase, ControlPhase::Playing | ControlPhase::Paused) {
            return Ok(None);
        }
        let Some((completed, total)) = progress else {
            return Ok(None);
        };
        if total == 0 || completed > total {
            return Err(INVALID);
        }
        let state = if completed == total {
            CueState::Completed
        } else if phase == ControlPhase::Paused {
            CueState::Paused
        } else if waiting {
            CueState::Waiting
        } else {
            CueState::Upcoming
        };
        let mut hint = Self {
            state,
            completed,
            total,
            continuous_position: None,
            game_onset: None,
            keys: [KeyHint::default(); 61],
            len: 0,
        };
        if state == CueState::Completed {
            // Stale key data must not turn completed Guide progress into
            // another invitation to press an already finished chord.
            return Ok(Some(hint));
        }
        let Some(keys) = keys else {
            // A transport transition may publish no active Guide yet.
            // It is not a completed chord and is not an invented next one.
            return Ok(None);
        };
        hint.set_keys(mapping, keys.keys())?;
        Ok(Some(hint))
    }

    pub fn from_continuous(
        mapping: Mapping,
        phase: ControlPhase,
        cue: Option<ContinuousCue>,
    ) -> Result<Option<Self>, &'static str> {
        if !matches!(phase, ControlPhase::Playing | ControlPhase::Paused) {
            return Ok(None);
        }
        let Some(cue) = cue else {
            return Ok(None);
        };
        if cue.total == 0 || cue.ordinal > cue.total {
            return Err(INVALID);
        }
        let empty = matches!(cue.position, CuePosition::Rest | CuePosition::Completed);
        if empty != (cue.ordinal == cue.total) {
            return Err(INVALID);
        }
        let state = if cue.position == CuePosition::Completed {
            CueState::Completed
        } else if phase == ControlPhase::Paused {
            CueState::Paused
        } else {
            match cue.position {
                CuePosition::BeforeMidi => CueState::BeforeMidi,
                CuePosition::Upcoming => CueState::Upcoming,
                CuePosition::Current => CueState::Current,
                CuePosition::Rest => CueState::Rest,
                CuePosition::Completed => CueState::Completed,
            }
        };
        let mut hint = Self {
            state,
            completed: cue.ordinal,
            total: cue.total,
            continuous_position: Some(cue.position),
            game_onset: None,
            keys: [KeyHint::default(); 61],
            len: 0,
        };
        if !empty {
            hint.set_keys(mapping, cue.keys().map(|pitch| (pitch, false)))?;
        }
        Ok(Some(hint))
    }

    /// The game scorer supplies only the next unresolved human onset from
    /// its committed assignment. Presentation cannot advance the attempt,
    /// manufacture an accepted key, or turn accompaniment into a prompt.
    pub fn from_assist(
        mapping: Mapping,
        phase: ControlPhase,
        cue: Option<pianino_preview::practice::GameCue>,
        frame: u64,
    ) -> Result<Option<Self>, &'static str> {
        if !matches!(phase, ControlPhase::Playing | ControlPhase::Paused) {
            return Ok(None);
        }
        let Some(cue) = cue else {
            return Ok(None);
        };
        if cue.pitches == 0 || cue.remaining == 0 || cue.remaining & !cue.pitches != 0 {
            return Err(INVALID);
        }
        let state = if phase == ControlPhase::Paused {
            CueState::Paused
        } else if frame >= cue.frame {
            CueState::Current
        } else {
            CueState::Upcoming
        };
        let mut hint = Self {
            state,
            completed: 0,
            total: 0,
            continuous_position: None,
            game_onset: Some(cue.frame),
            keys: [KeyHint::default(); 61],
            len: 0,
        };
        hint.set_keys(
            mapping,
            (0..128u8)
                .filter(|&pitch| cue.pitches & (1u128 << pitch) != 0)
                .map(|pitch| (pitch, cue.remaining & (1u128 << pitch) == 0)),
        )?;
        Ok(Some(hint))
    }

    fn set_keys(
        &mut self,
        mapping: Mapping,
        keys: impl Iterator<Item = (u8, bool)>,
    ) -> Result<(), &'static str> {
        let layout = mapping.preparation();
        for (pitch, accepted) in keys {
            let key = layout[usize::from(pitch)].ok_or(INVALID)?;
            let base = mapping
                .pitch(isize::from(key.code) << 16, false)
                .and_then(|pitch| mapping.label(pitch))
                .filter(|legend| legend.len() == 1 && legend.is_ascii())
                .ok_or(INVALID)?;
            *self.keys.get_mut(self.len).ok_or(INVALID)? = KeyHint {
                pitch,
                legend: base.as_bytes()[0].to_ascii_uppercase(),
                shifted: key.shift,
                accepted,
            };
            self.len += 1;
        }
        if self.len == 0 {
            return Err(INVALID);
        }
        Ok(())
    }

    pub fn keys(&self) -> &[KeyHint] {
        &self.keys[..self.len]
    }

    pub fn accepted(&self) -> usize {
        self.keys().iter().filter(|key| key.accepted).count()
    }

    pub fn remaining(&self) -> usize {
        self.len - self.accepted()
    }

    pub fn title(&self) -> &'static str {
        if self.game_onset.is_some() {
            return match self.state {
                CueState::Paused => "Ваша партия · пауза",
                CueState::Current => "Ваша партия · сейчас",
                _ => "Ваша партия · следующее нажатие",
            };
        }
        if let Some(position) = self.continuous_position {
            return match (self.state, position) {
                (CueState::Paused, CuePosition::BeforeMidi) => "Пауза · до начала MIDI",
                (CueState::Paused, CuePosition::Upcoming) => "Пауза · следующий аккорд",
                (CueState::Paused, CuePosition::Current) => "Пауза · текущий аккорд",
                (CueState::Paused, CuePosition::Rest) => "Пауза · остаток MIDI",
                (_, CuePosition::BeforeMidi) => "До MIDI · следующий аккорд",
                (_, CuePosition::Upcoming) => "Следующий аккорд",
                (_, CuePosition::Current) => "Сейчас",
                (_, CuePosition::Rest) => "Аккорды закончились · MIDI ещё идёт",
                (_, CuePosition::Completed) => "MIDI завершён",
            };
        }
        match self.state {
            CueState::Waiting => "Нажмите оставшиеся",
            CueState::Upcoming => "Следующий аккорд",
            CueState::Paused => "Пауза · клавиши не засчитываются",
            CueState::Completed => "Аккорды сыграны",
            // These states belong exclusively to the Continuous source.
            CueState::Current | CueState::BeforeMidi | CueState::Rest => "Ориентир MIDI",
        }
    }

    pub fn detail(&self, phase: ControlPhase) -> String {
        if self.game_onset.is_some() {
            return format!(
                "Нажатие по ритму · принято {}/{} · осталось {}",
                self.accepted(),
                self.keys().len(),
                self.remaining()
            );
        }
        if let Some(position) = self.continuous_position {
            return if matches!(position, CuePosition::Rest | CuePosition::Completed) {
                "Ориентир · без ожидания".to_owned()
            } else {
                format!(
                    "Ориентир · без ожидания · аккорд {}/{}",
                    self.completed + 1,
                    self.total
                )
            };
        }
        if self.state == CueState::Completed {
            format!(
                "Сыграно {}/{} · {}",
                self.completed,
                self.total,
                if phase == ControlPhase::Paused {
                    "транспорт на паузе"
                } else {
                    "ждём окончания дорожек"
                },
            )
        } else {
            format!(
                "Аккорд {}/{} · принято {}/{} · осталось {}",
                self.completed + 1,
                self.total,
                self.accepted(),
                self.keys().len(),
                self.remaining(),
            )
        }
    }

    pub fn footer(&self) -> &'static str {
        if self.game_onset.is_some() {
            return if self.state == CueState::Paused {
                "↑ = Shift + клавиша · сначала продолжите"
            } else {
                "↑ = Shift + клавиша · нужны новые нажатия"
            };
        }
        if self.continuous_position.is_some() {
            return if self.state == CueState::Paused {
                "↑ = Shift + клавиша · транспорт на паузе"
            } else {
                "↑ = Shift + клавиша · без проверки нажатий"
            };
        }
        match self.state {
            CueState::Waiting => "↑ = Shift + клавиша · нужны новые нажатия",
            CueState::Upcoming => "↑ = Shift + клавиша · дождитесь остановки",
            CueState::Paused => "↑ = Shift + клавиша · сначала продолжите",
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acapella::{
        audio::Timeline, continuous_cue::ContinuousCuePlan, manual_sync::ManualPlan,
    };
    use pianino_midi::{Project, Song};

    #[test]
    fn game_hint_preserves_scorer_owned_partial_chord_and_never_claims_a_manual_wait() {
        let cue = pianino_preview::practice::GameCue {
            frame: 44_100,
            pitches: (1u128 << 60) | (1u128 << 64),
            remaining: 1u128 << 64,
        };
        let upcoming =
            ChordHint::from_assist(Mapping::Virtual, ControlPhase::Playing, Some(cue), 44_000)
                .unwrap()
                .unwrap();
        assert_eq!(
            upcoming
                .keys()
                .iter()
                .map(|key| (key.pitch, key.accepted))
                .collect::<Vec<_>>(),
            [(60, true), (64, false)]
        );
        assert_eq!(upcoming.remaining(), 1);
        assert_eq!(upcoming.title(), "Ваша партия · следующее нажатие");
        assert!(!upcoming.footer().contains("остановки"));
        let now = ChordHint::from_assist(
            Mapping::Virtual,
            ControlPhase::Playing,
            Some(cue),
            cue.frame,
        )
        .unwrap()
        .unwrap();
        assert_eq!(now.title(), "Ваша партия · сейчас");
        let paused =
            ChordHint::from_assist(Mapping::Virtual, ControlPhase::Paused, Some(cue), cue.frame)
                .unwrap()
                .unwrap();
        assert_eq!(paused.keys(), now.keys());
        assert_eq!(paused.title(), "Ваша партия · пауза");
        assert!(
            ChordHint::from_assist(
                Mapping::Virtual,
                ControlPhase::Unavailable,
                Some(cue),
                cue.frame
            )
            .unwrap()
            .is_none()
        );
        assert!(
            ChordHint::from_assist(Mapping::Virtual, ControlPhase::Playing, None, cue.frame)
                .unwrap()
                .is_none()
        );
        assert!(
            ChordHint::from_assist(
                Mapping::Virtual,
                ControlPhase::Playing,
                Some(pianino_preview::practice::GameCue {
                    remaining: 1u128 << 62,
                    ..cue
                }),
                cue.frame
            )
            .is_err()
        );
    }

    fn song() -> Song {
        Project::open(include_bytes!("../../../../fixtures/t10-chords.mid"))
            .unwrap()
            .song()
            .clone()
    }

    fn plan(song: &Song, mapping: Mapping) -> ManualPlan {
        ManualPlan::prepare(song, mapping, Timeline::from_midi(song, 44_100, 0).unwrap()).unwrap()
    }

    fn hint(plan: &ManualPlan, phase: ControlPhase, waiting: bool) -> ChordHint {
        ChordHint::from_guide(
            Mapping::Virtual,
            phase,
            Some(plan.progress()),
            plan.chord_keys(),
            waiting,
        )
        .unwrap()
        .unwrap()
    }

    #[test]
    fn active_partial_pause_and_next_use_only_the_existing_guide() {
        let mut plan = plan(&song(), Mapping::Virtual);
        let initial = hint(&plan, ControlPhase::Playing, true);
        assert_eq!(initial.state, CueState::Waiting);
        assert_eq!(initial.remaining(), 3);
        assert_eq!(
            initial
                .keys()
                .iter()
                .map(|k| (k.legend, k.shifted))
                .collect::<Vec<_>>(),
            [(b'T', false), (b'T', true), (b'U', false)]
        );
        // An early held T is not credited merely by showing the wait cue.
        assert!(!plan.observe(false, 60, true, false));
        assert!(!plan.observe(true, 60, true, false));
        assert_eq!(hint(&plan, ControlPhase::Playing, true), initial);
        assert!(!plan.observe(true, 61, true, false));
        let partial = hint(&plan, ControlPhase::Playing, true);
        assert_eq!(
            (
                partial.keys().len(),
                partial.accepted(),
                partial.remaining()
            ),
            (3, 1, 2)
        );
        assert!(partial.keys()[1].accepted);
        let paused = hint(&plan, ControlPhase::Paused, true);
        assert_eq!(paused.state, CueState::Paused);
        assert_eq!(paused.keys(), partial.keys());
        // Paused attacks only update physical holds in the same Guide.
        assert!(!plan.observe(false, 64, true, false));
        assert_eq!(
            hint(&plan, ControlPhase::Paused, false).keys(),
            paused.keys()
        );
        assert!(!plan.observe(true, 60, false, false));
        assert!(!plan.observe(true, 60, true, false));
        assert!(!plan.observe(true, 64, false, false));
        assert!(plan.observe(true, 64, true, false));
        let next = hint(&plan, ControlPhase::Playing, false);
        assert_eq!(next.state, CueState::Upcoming);
        assert_eq!(next.completed, 1);
    }

    #[test]
    fn wide_chords_retain_all_physical_positions_and_explicit_shift() {
        let mut song = song();
        song.notes = (36..=96)
            .map(|pitch| pianino_midi::Note {
                pitch,
                ..song.notes[0].clone()
            })
            .collect();
        let mut plan = plan(&song, Mapping::Virtual);
        let all = hint(&plan, ControlPhase::Playing, true);
        let wide_keys = plan.chord_keys();
        assert_eq!(all.keys().len(), 61);
        assert_eq!(all.keys().iter().filter(|key| key.shifted).count(), 25);
        assert_eq!(
            (
                all.keys()[0].legend,
                all.keys()[1].legend,
                all.keys()[1].shifted
            ),
            (b'1', b'1', true)
        );
        for pitch in 36..=96 {
            plan.observe(true, pitch, true, false);
        }
        let completed = hint(&plan, ControlPhase::Playing, false);
        assert_eq!(completed.state, CueState::Completed);
        assert_eq!((completed.completed, completed.total), (1, 1));
        assert!(completed.keys().is_empty());
        assert_eq!(completed.remaining(), 0);
        assert!(
            ChordHint::from_guide(
                Mapping::Studio,
                ControlPhase::Playing,
                Some((0, 1)),
                wide_keys,
                true
            )
            .is_err()
        );
    }

    #[test]
    fn missing_guide_and_inactive_phases_are_not_fabricated_completion() {
        for phase in [
            ControlPhase::Unavailable,
            ControlPhase::AwaitingStart,
            ControlPhase::ManualReady,
            ControlPhase::Seeking,
        ] {
            assert!(
                ChordHint::from_guide(Mapping::Virtual, phase, Some((3, 3)), None, false)
                    .unwrap()
                    .is_none()
            );
        }
        assert!(
            ChordHint::from_guide(Mapping::Virtual, ControlPhase::Playing, None, None, false)
                .unwrap()
                .is_none()
        );
        assert!(
            ChordHint::from_guide(
                Mapping::Virtual,
                ControlPhase::Playing,
                Some((0, 3)),
                None,
                true
            )
            .unwrap()
            .is_none()
        );
        assert!(
            ChordHint::from_guide(
                Mapping::Virtual,
                ControlPhase::Playing,
                Some((4, 3)),
                None,
                false
            )
            .is_err()
        );
        let complete = ChordHint::from_guide(
            Mapping::Virtual,
            ControlPhase::Paused,
            Some((3, 3)),
            None,
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(complete.state, CueState::Completed);
    }

    #[test]
    fn studio_legend_uses_the_actual_mapping_without_virtual_shift_conventions() {
        let plan = plan(&song(), Mapping::Studio);
        let view = ChordHint::from_guide(
            Mapping::Studio,
            ControlPhase::Playing,
            Some(plan.progress()),
            plan.chord_keys(),
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            view.keys().iter().map(|key| key.legend).collect::<Vec<_>>(),
            [b'Q', b'W', b'T']
        );
        assert!(view.keys().iter().all(|key| !key.shifted && !key.accepted));
        assert_eq!(view.remaining(), 3);
    }

    #[test]
    fn continuous_is_a_read_only_orientation_including_pause_lead_and_completion() {
        let song = song();
        let timeline = Timeline::from_midi(&song, 10 * 44_100, -1000).unwrap();
        let plan = ContinuousCuePlan::prepare(&song, Mapping::Virtual, timeline).unwrap();
        let render = |phase, frame| {
            ChordHint::from_continuous(Mapping::Virtual, phase, Some(plan.at(frame)))
                .unwrap()
                .unwrap()
        };
        let lead = render(ControlPhase::Playing, 0);
        assert_eq!(lead.state, CueState::BeforeMidi);
        assert!(lead.title().starts_with("До MIDI"));
        let current = render(ControlPhase::Playing, timeline.midi_start());
        assert_eq!(current.state, CueState::Current);
        assert_eq!(current.title(), "Сейчас");
        assert_eq!(current.keys(), lead.keys());
        assert_eq!(current.keys().len(), 3);
        assert_eq!(current.keys()[1].legend, b'T');
        assert!(current.keys()[1].shifted);
        let paused = render(ControlPhase::Paused, timeline.midi_start());
        assert_eq!(paused.state, CueState::Paused);
        assert_eq!(paused.keys(), current.keys());
        assert!(paused.title().starts_with("Пауза"));
        for view in [&lead, &current, &paused] {
            assert!(view.keys().iter().all(|key| !key.accepted));
            assert_eq!(view.accepted(), 0);
            let detail = view.detail(ControlPhase::Playing);
            assert!(detail.contains("Ориентир · без ожидания"));
            assert!(!detail.contains("принято") && !detail.contains("осталось"));
            assert!(!view.footer().contains("дождитесь остановки"));
        }
        for phase in [ControlPhase::Playing, ControlPhase::Paused] {
            let completed = render(phase, timeline.midi_start() + timeline.midi_frames());
            assert_eq!(completed.state, CueState::Completed);
            assert_eq!(completed.title(), "MIDI завершён");
            assert!(completed.keys().is_empty());
            assert!(!completed.detail(phase).contains("Сыграно"));
        }
        assert!(
            ChordHint::from_continuous(
                Mapping::Virtual,
                ControlPhase::Seeking,
                Some(plan.at(timeline.midi_start()))
            )
            .unwrap()
            .is_none()
        );
        assert!(
            ChordHint::from_continuous(Mapping::Virtual, ControlPhase::Playing, None)
                .unwrap()
                .is_none()
        );
    }
}
