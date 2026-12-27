//! Explicit local Assist choices. UI indices never become unvalidated levels.
//! Preparation changes no current take, score, saved review or source bytes.
use super::Training;
use crate::{keys, model::Chart};
use pianino_midi::{Project, ProjectSnapshot, Song};
use pianino_neon::manual::VisitIdentity;
use pianino_preview::practice::{Level, TakeIdentity};

pub(crate) const SKILL_LAYOUT_ERROR: &str = "Профиль навыков Virtual Piano относится к раскладке piano61-v1. Выберите Virtual Piano или отключите этот профиль";

/// The local source and stopped attempt that a preparation is allowed to
/// replace. Reopening equal bytes or restarting an equal empty score creates
/// a new owner; ordinary focus and history-display updates do not.
#[derive(Clone, Debug)]
pub(crate) struct PreparedOwner {
    project: ProjectSnapshot,
    training: Option<TrainingOwner>,
    manual: Option<VisitIdentity>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrainingOwner {
    take: TakeIdentity,
    owner: u64,
    layout: keys::Mapping,
    choice: Choice,
    skill: Option<Vec<u8>>,
    hints: bool,
    ordinary: bool,
}

impl TrainingOwner {
    fn capture(training: &Training) -> Self {
        Self {
            take: training.session.take_identity(),
            owner: training.reviews.owner,
            layout: training.layout,
            choice: Choice::current(training),
            skill: training.skill.as_ref().map(|skill| skill.identity_bytes()),
            hints: training.hints,
            ordinary: training.normal_controls,
        }
    }
}

impl PreparedOwner {
    pub fn capture(
        project: &Project,
        training: Option<&Training>,
        manual: Option<&VisitIdentity>,
    ) -> Self {
        Self {
            project: project.snapshot(),
            training: training.map(TrainingOwner::capture),
            manual: manual.cloned(),
        }
    }

    pub fn matches(
        &self,
        project: &Project,
        training: Option<&Training>,
        manual: Option<&VisitIdentity>,
    ) -> bool {
        self.project.matches(project)
            && self.manual.as_ref() == manual
            && self.training == training.map(TrainingOwner::capture)
    }
}

/// Owned preparation input shared by ordinary controls and explicit startup.
/// It contains no endpoint, window, profile writer or live scoring session.
pub(crate) struct Options {
    pub level: String,
    pub speed: u8,
    pub hints: bool,
    pub fixed: bool,
    pub keyboard: keys::Mapping,
    pub skill: Option<pianino_assist::fixed::Skill>,
}

impl Options {
    pub fn prepare(
        self,
        song: &Song,
        chart: &Chart,
        duration: u64,
        project: &Project,
    ) -> Result<Training, &'static str> {
        if self.skill.is_some() && self.keyboard != keys::Mapping::Virtual {
            return Err(SKILL_LAYOUT_ERROR);
        }
        // Admit against the selected profile first. A valid measured 61-key
        // part must not be rejected by the narrower generic preset en route.
        let session = if let Some(skill) = &self.skill {
            pianino_preview::practice::Session::with_skill(
                song,
                &self.level,
                self.speed,
                skill,
                &self.keyboard.record_keys(),
            )?
        } else {
            pianino_preview::practice::Session::new(song, &self.level, self.speed)?
        };
        let mut training = Training::from_session(song, chart, duration, session, self.hints);
        training.sheet_clock = crate::virtual_score::sheet_clock(project);
        training.bind_review_project(project)?;
        training.layout = self.keyboard;
        training.skill = self.skill;
        if self.fixed {
            training.fixed(self.keyboard, self.speed)?;
        }
        Ok(training)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub level: Level,
    pub fixed: bool,
    pub speed: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            level: Level::Medium,
            fixed: true,
            speed: 100,
        }
    }
}

impl Choice {
    pub fn current(training: &Training) -> Self {
        Self {
            level: training.session.ceiling(),
            fixed: training.session.fixed_song(),
            speed: training.session.speed(),
        }
    }

    pub fn selected(difficulty: usize, ceiling: usize, speed: usize) -> Option<Self> {
        let fixed = difficulty < Level::ALL.len();
        if difficulty > Level::ALL.len() {
            return None;
        }
        Some(Self {
            level: *Level::ALL.get(if fixed { difficulty } else { ceiling })?,
            fixed,
            speed: *crate::desk::SPEEDS.get(speed)?,
        })
    }

    pub fn difficulty(self) -> usize {
        if self.fixed { self.level as usize } else { 5 }
    }

    pub fn name(self) -> &'static str {
        ["beginner", "easy", "medium", "hard", "expert"][self.level as usize]
    }
}

/// An earned next-level preview is bound to this finished take. It is data
/// only: drawing, opening and cancelling it cannot accept or start a take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Offer {
    pub choice: Choice,
    pub previous_human: usize,
    owner: u64,
    generation: u64,
    current: Choice,
    next_total: usize,
    context: super::ReviewContext,
}

impl Offer {
    pub fn capture(
        training: &Training,
        phase: crate::runtime::Phase,
        keyboard: keys::Mapping,
        selected_skill: Option<&pianino_assist::fixed::Skill>,
    ) -> Option<Self> {
        if phase != crate::runtime::Phase::Finished
            || training.active
            || training.session.fixed_song()
            || training.layout != keyboard
            || training.skill_changed()
            || training.is_saved_clip_active()
            || training
                .desk
                .as_ref()
                .is_some_and(|desk| desk.backup.is_some())
            || selected_skill.map(|skill| skill.identity_bytes())
                != training
                    .session
                    .measured_skill()
                    .map(|skill| skill.identity_bytes())
        {
            return None;
        }
        let current = Choice::current(training);
        let next = training.session.offer()?;
        if next as u8 != current.level as u8 + 1 {
            return None;
        }
        let context = training.review_context();
        if training
            .review_binding
            .as_ref()
            .is_some_and(|binding| binding.context() != context)
        {
            return None;
        }
        Some(Self {
            choice: Choice {
                level: next,
                ..current
            },
            previous_human: training.raw_human_count_for_offer(),
            owner: training.reviews.owner,
            generation: training.preparation_generation,
            current,
            next_total: training.session.offer_total()?,
            context,
        })
    }

    pub fn matches(
        &self,
        training: &Training,
        phase: crate::runtime::Phase,
        keyboard: keys::Mapping,
        selected_skill: Option<&pianino_assist::fixed::Skill>,
    ) -> bool {
        Self::capture(training, phase, keyboard, selected_skill).as_ref() == Some(self)
    }

    pub fn label(&self) -> String {
        format!("Показать «{}»", self.choice.level.label())
    }

    pub fn preview_label(&self, human: usize, accompaniment: usize) -> String {
        format!(
            "«{}»: ваша партия {} → {human} нот. {}",
            self.choice.level.label(),
            self.previous_human,
            preview_label(human, accompaniment),
        )
    }
}

pub(crate) fn preview_label(human: usize, accompaniment: usize) -> String {
    let total = human.saturating_add(accompaniment);
    if total == 0 {
        return "На старте: в этой партии нет музыкальных нот.".into();
    }
    format!(
        "На старте: ваша партия {human} из {total} нот ({:.1}%); сопровождение {accompaniment} ({:.1}%).",
        100. * human as f64 / total as f64,
        100. * accompaniment as f64 / total as f64,
    )
}

#[cfg(all(test, windows))]
pub(crate) fn finished_offer_fixture() -> (Project, Training, crate::runtime::Player, Chart) {
    tests::finished_offer()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_hex(encoded: &str) -> Project {
        let encoded = encoded.trim();
        let bytes: Vec<u8> = (0..encoded.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&encoded[i..i + 2], 16).unwrap())
            .collect();
        Project::new(&bytes).unwrap()
    }

    fn short_native_project() -> Project {
        // Exact existing attempt_review_receipt.fixture_bytes(): one held
        // bass note and eight repeated attacks, with no borrowed song.
        from_hex(concat!(
            "4d546864000000060000000100644d54726b0000006800ff030e417474656d707420726576696577",
            "00ff510307a12000c0000090243c64903c5514803c0064903c5514803c0064903c5514803c00",
            "64903c5514803c0064903c5514803c0064903c5514803c0064903c5514803c0064903c551480240000803c0000ff2f00",
        ))
    }

    #[test]
    fn measured_inline_review_fixture_keeps_its_actual_profile_and_missing_attacks() {
        let project = short_native_project();
        let song = project.song();
        let length = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        // Exact r2_personal_assist_receipt.skill_bytes() semantics, including
        // its deliberately conservative synthetic rate/repeat/travel limits.
        let skill = pianino_assist::fixed::Skill::decode(br#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T09:00:00.0000000Z","NotesPerSecond":1,"RepeatGapMs":1000,"MaxTravel":1,"ChordKeys":1,"TimingOffsetMs":12.25,"TimingSpreadMs":10,"Correct":48,"Total":72,"Wrong":1,"VerifiedChords":[]}"#).unwrap();
        let mut training = Options {
            level: "expert".into(),
            speed: 70,
            hints: true,
            fixed: false,
            keyboard: keys::Mapping::Virtual,
            skill: Some(skill.clone()),
        }
        .prepare(
            song,
            &Chart::new(song),
            length + pianino_preview::RELEASE,
            &project,
        )
        .unwrap();
        let assignment = [false, true, false, true, false, true, false, true, false];
        assert_eq!(training.session.assigned(), assignment);
        let end = pianino_preview::scaled_frame(training.length, 70);
        // The actual producer lets its fixture clock reach Finished. Walk
        // the same clock so phrase transitions are not skipped by the test.
        for frame in (0..end).step_by(441) {
            training.session.advance(frame, end).unwrap();
        }
        training.session.advance(end, end).unwrap();
        training.session.finish().unwrap();
        assert_eq!(training.session.assigned(), assignment);
        assert_eq!(training.session.level(), Level::Expert);
        assert_eq!(training.session.ceiling(), Level::Expert);
        assert!(!training.session.fixed_song());
        assert_eq!(training.session.speed(), 70);
        assert_eq!(training.session.applied_offset_us(), Some(12_250));
        assert!(
            training
                .session
                .matches_skill(&skill, &keys::Mapping::Virtual.record_keys())
        );
        assert_eq!(training.session.score().points, 0);
        assert_eq!(training.session.score().results.miss, 4);
        assert_eq!(training.session.total(), 4);
        assert_eq!(training.session.events().len(), 4);
        for (event, frame) in training
            .session
            .events()
            .iter()
            .zip([31_500, 107_100, 182_700, 258_300])
        {
            assert_eq!(event.expected_frame, Some(frame));
            assert_eq!(event.expected_pitch, Some(60));
            assert_eq!(event.actual_frame, None);
            assert_eq!(event.actual_pitch, None);
            assert_eq!(event.error_ms, None);
            assert_eq!(event.grade, pianino_preview::practice::Grade::Miss);
        }
        let problems = training.session.review(song);
        assert_eq!(problems.len(), 2);
        assert_eq!(
            (problems[0].start, problems[0].end, problems[0].events.len()),
            (0, 176_400, 3)
        );
        assert_eq!(
            (problems[1].start, problems[1].end, problems[1].events.len()),
            (176_400, 211_680, 1)
        );
        let original = (
            training.session.take_identity(),
            training.session.score(),
            training.session.events().to_vec(),
            training.session.applied_timing(),
        );
        let mut desk = crate::desk::Desk::new(song, &training.session, true, false);
        desk.prepare_review(&project, song, &training.session)
            .unwrap();
        assert_eq!(
            desk.review_attacks(&project, &training.session),
            Some((4, 5))
        );
        desk.select_fragment(176_400..211_680).unwrap();
        training.desk = Some(desk);
        let mut chart = Chart::new(song);
        let mut player =
            crate::runtime::training_player_fixture(training.length, assignment.to_vec());
        let duration = training.start_clip(&mut chart, &mut player).unwrap();
        let end = duration;
        training
            .sync(
                &mut player,
                &mut chart,
                crate::runtime::Phase::Finished,
                end,
            )
            .unwrap();
        assert!(!training.active);
        assert_eq!(training.session.total(), 1);
        assert_eq!(training.session.events().len(), 1);
        assert_eq!(training.session.events()[0].expected_frame, Some(6_300));
        assert_eq!(training.session.events()[0].error_ms, None);
        assert_eq!(training.session.applied_timing(), original.3);
        assert!(training.session.has_measured_skill());
        assert_eq!(training.session.ceiling(), Level::Expert);
        assert!(!training.session.fixed_song());
        let desk = training.desk.as_mut().unwrap();
        desk.prepare_review(&project, song, &training.session)
            .unwrap();
        assert_eq!(
            desk.review_attacks(&project, &training.session),
            Some((1, 1))
        );
        assert_eq!(
            desk.review_range(&project, &training.session),
            Some(176_400..211_680)
        );
        assert_eq!(
            desk.review_clock(&project, &training.session),
            Some(0..50_400)
        );
        training.leave_clip(&mut chart, &mut player).unwrap();
        assert_eq!(
            (
                training.session.take_identity(),
                training.session.score(),
                training.session.events().to_vec(),
                training.session.applied_timing(),
            ),
            original
        );
    }

    fn synthetic_skill(rate: u8, repeat: u16) -> pianino_assist::fixed::Skill {
        // Existing synthetic stable vector, with explicit rate/repeat limits
        // for regression contrasts. It is not a physical assessment result.
        pianino_assist::fixed::Skill::decode(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-16T01:02:03.0000000Z","NotesPerSecond":{rate},"RepeatGapMs":{repeat},"MaxTravel":8,"ChordKeys":3,"TimingOffsetMs":20.125,"TimingSpreadMs":0,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":["0:69,84","0:69,84,85","0:73,80,89","0:82,85"]}}"#).as_bytes()).unwrap()
    }

    fn prepared(project: &Project, choice: Choice, keyboard: keys::Mapping) -> Training {
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        Options {
            level: choice.name().into(),
            speed: choice.speed,
            hints: true,
            fixed: choice.fixed,
            keyboard,
            skill: None,
        }
        .prepare(song, &Chart::new(song), duration, project)
        .unwrap()
    }

    fn measured(project: &Project, fixed: bool) -> Training {
        let song = project.song();
        Options {
            level: "easy".into(),
            speed: 100,
            hints: true,
            fixed,
            keyboard: keys::Mapping::Virtual,
            skill: Some(
                pianino_assist::fixed::Skill::decode(&super::super::profile::fixture(12.25))
                    .unwrap(),
            ),
        }
        .prepare(
            song,
            &Chart::new(song),
            song.duration_us * u64::from(pianino_preview::RATE) / 1_000_000,
            project,
        )
        .unwrap()
    }

    #[test]
    fn local_preparation_keeps_unchanged_clones_and_rejects_reopened_equal_bytes() {
        let project = short_native_project();
        let training = measured(&project, true);
        let owner = PreparedOwner::capture(&project, Some(&training), None);
        let source = project.bytes().to_vec();
        let clone = project.clone();
        assert!(owner.matches(&clone, Some(&training), None));

        // Previewing another level only creates a new candidate. It does
        // not mutate the captured project or original stopped attempt.
        let candidate = measured(&clone, false);
        assert!(owner.matches(&project, Some(&training), None));
        assert!(!owner.matches(&project, Some(&candidate), None));
        let reopened = Project::new(&source).unwrap();
        let encode = |p: &Project| {
            pianino_midi::project_file::encode_layers(p, [None, None], 0, "assist-setup").unwrap()
        };
        assert_eq!(encode(&project), encode(&reopened));
        assert!(!owner.matches(&reopened, Some(&training), None));
        assert_eq!(project.bytes(), source);

        let automatic = PreparedOwner::capture(&project, None, None);
        assert!(automatic.matches(&clone, None, None));
        assert!(!automatic.matches(&reopened, None, None));
        assert!(!automatic.matches(&project, Some(&training), None));
        assert!(!owner.matches(&project, None, None));
    }

    #[test]
    fn equal_sibling_edits_are_not_the_same_local_preparation_owner() {
        let base = short_native_project();
        let mut left = base.clone();
        let mut right = base;
        let edit = [(
            left.ids()[0],
            pianino_midi::Edit {
                transpose: 1,
                ..pianino_midi::Edit::default()
            },
        )];
        left.set(&edit).unwrap();
        right.set(&edit).unwrap();
        assert_eq!(left.song(), right.song());
        assert_eq!(left.revision(), right.revision());
        let owner = PreparedOwner::capture(&left, None, None);
        assert!(owner.matches(&left.clone(), None, None));
        assert!(!owner.matches(&right, None, None));
    }

    #[test]
    fn local_preparation_rejects_restarted_take_with_equal_owner_score_and_choice() {
        let project = short_native_project();
        let mut training = measured(&project, true);
        let owner = PreparedOwner::capture(&project, Some(&training), None);
        let original = training.reviews.owner;
        let score = training.session.score();
        let choice = Choice::current(&training);
        training.fixed(keys::Mapping::Virtual, 100).unwrap();
        assert_eq!(training.reviews.owner, original);
        assert_eq!(training.session.score(), score);
        assert_eq!(Choice::current(&training), choice);
        assert!(!owner.matches(&project, Some(&training), None));
        assert!(
            PreparedOwner::capture(&project, Some(&training), None).matches(
                &project,
                Some(&training),
                None
            )
        );
    }

    #[test]
    fn local_preparation_ignores_view_updates_but_rechecks_attempt_options() {
        let project = short_native_project();
        let mut training = measured(&project, true);
        let owner = PreparedOwner::capture(&project, Some(&training), None);
        training.focused = !training.focused;
        training.reviews.status = "История обновлена".into();
        assert!(owner.matches(&project, Some(&training), None));

        training.hints = !training.hints;
        assert!(!owner.matches(&project, Some(&training), None));
        training.hints = !training.hints;
        training.normal_controls = !training.normal_controls;
        assert!(!owner.matches(&project, Some(&training), None));
        training.normal_controls = !training.normal_controls;
        let skill = training.skill.take();
        assert!(!owner.matches(&project, Some(&training), None));
        training.skill = skill;
        assert!(owner.matches(&project, Some(&training), None));
    }

    #[test]
    fn local_preparation_is_bound_to_the_manual_visit_and_its_parked_take() {
        let project = short_native_project();
        let mut training = measured(&project, true);
        let visit = VisitIdentity::default();
        let owner = PreparedOwner::capture(&project, Some(&training), Some(&visit));
        assert!(owner.matches(&project.clone(), Some(&training), Some(&visit.clone())));
        assert!(!owner.matches(&project, Some(&training), None));
        assert!(!owner.matches(&project, Some(&training), Some(&VisitIdentity::default()),));
        assert!(!owner.matches(&project, None, Some(&visit)));
        training.fixed(keys::Mapping::Virtual, 100).unwrap();
        assert!(!owner.matches(&project, Some(&training), Some(&visit)));

        // Manual reached from Automatic has no parked Training. Its visit
        // still differs from leaving Manual or opening a second visit.
        let automatic = PreparedOwner::capture(&project, None, Some(&visit));
        assert!(automatic.matches(&project, None, Some(&visit)));
        assert!(!automatic.matches(&project, None, None));
        assert!(!automatic.matches(&project, None, Some(&VisitIdentity::default())));
    }

    #[test]
    fn ordinary_measured_assist_binds_profile_in_both_modes_without_starting() {
        let project = short_native_project();
        let bytes = project.bytes().to_vec();
        for fixed in [false, true] {
            let training = measured(&project, fixed);
            assert!(!training.active);
            assert!(training.session.has_measured_skill());
            assert!(training.session.matches_skill(
                training.skill.as_ref().unwrap(),
                &keys::Mapping::Virtual.record_keys(),
            ));
            assert_eq!(training.session.fixed_song(), fixed);
            assert_eq!(training.session.ceiling(), Level::Easy);
            assert_eq!(training.session.speed(), 100);
            assert_eq!(
                training.session.assigned().len(),
                project.song().notes.len()
            );
            assert_eq!(project.bytes(), bytes);
            assert_eq!(training.song, *project.song());
        }
    }

    #[test]
    fn measured_preparation_admits_the_full_keyboard_before_generic_preset_checks() {
        // Two close repeated attacks form an original boundary exercise.
        // The measured repeat gap delegates one attack to the accompaniment,
        // retaining both parts without requiring an unmapped backing note.
        for pitch in [36u8, 96] {
            let project = from_hex(&format!(
                "4d546864000000060000000100644d54726b000000140090{pitch:02x}640180{pitch:02x}000190{pitch:02x}640180{pitch:02x}0000ff2f00"
            ));
            for fixed in [false, true] {
                let training = measured(&project, fixed);
                assert_eq!(training.session.assigned().len(), 2);
                assert_eq!(
                    training
                        .session
                        .assigned()
                        .iter()
                        .filter(|&&human| human)
                        .count(),
                    1
                );
                assert_eq!(training.song, *project.song());
                assert_eq!(training.layout, keys::Mapping::Virtual);
                assert!(!training.active);
            }
        }
    }

    #[test]
    fn explicit_restart_rebinds_changed_skill_and_rejects_incompatible_layout() {
        let project = short_native_project();
        let mut training = measured(&project, false);
        let assigned = training.session.assigned().to_vec();
        training.adaptive(keys::Mapping::Virtual, 100).unwrap();
        assert_eq!(training.session.assigned(), assigned);
        training.skill = Some(
            pianino_assist::fixed::Skill::decode(&super::super::profile::fixture(-17.75)).unwrap(),
        );
        training.adaptive(keys::Mapping::Virtual, 85).unwrap();
        assert!(training.session.matches_skill(
            training.skill.as_ref().unwrap(),
            &keys::Mapping::Virtual.record_keys(),
        ));
        let assigned = training.session.assigned().to_vec();
        assert!(training.adaptive(keys::Mapping::Studio, 70).is_err());
        assert_eq!(training.session.speed(), 85);
        assert_eq!(training.session.assigned(), assigned);
        assert_eq!(training.layout, keys::Mapping::Virtual);
        training.skill = None;
        training.adaptive(keys::Mapping::Studio, 70).unwrap();
        assert!(!training.session.has_measured_skill());
        assert_eq!(training.session.speed(), 70);
        assert_eq!(training.session.ceiling(), Level::Easy);
    }

    fn offer_project() -> Project {
        fn delta(mut value: u64, bytes: &mut Vec<u8>) {
            let mut encoded = [0; 10];
            let mut index = encoded.len() - 1;
            encoded[index] = (value & 127) as u8;
            value >>= 7;
            while value != 0 {
                index -= 1;
                encoded[index] = (value & 127) as u8 | 128;
                value >>= 7;
            }
            bytes.extend(&encoded[index..]);
        }
        // Six synthetic five-pitch exercises. At 120 BPM and PPQ500 a tick
        // is one millisecond; the long rests are real safe phrase boundaries.
        let mut body = vec![0, 255, 81, 3, 7, 161, 32];
        let mut previous = 0;
        for phrase in 0..6 {
            for note in 0..16 {
                let at = phrase * 10_000 + note * 300;
                let pitch = 60 + (note % 5) as u8;
                delta(at - previous, &mut body);
                body.extend([144, pitch, 80, 100, 128, pitch, 0]);
                previous = at + 100;
            }
        }
        body.extend([0, 255, 47, 0]);
        let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk".to_vec();
        bytes.extend((body.len() as u32).to_be_bytes());
        bytes.extend(body);
        Project::new(&bytes).unwrap()
    }

    fn play_finished(training: &mut Training) {
        if let Some(offset) = training
            .session
            .measured_skill()
            .map(|skill| skill.offset_ms())
        {
            training.session.stage_skill(offset).unwrap();
        }
        for i in 0..training.original.len() {
            let frame =
                pianino_preview::scaled_frame(training.original[i].0, training.session.speed());
            training.session.advance(frame, frame + 2048).unwrap();
            if training.session.assigned()[i] {
                training
                    .session
                    .press(training.song.notes[i].pitch, frame)
                    .unwrap();
            }
        }
        let frame = pianino_preview::scaled_frame(training.length, training.session.speed())
            + u64::from(pianino_preview::RATE) / 2;
        training.session.advance(frame, frame + 2048).unwrap();
        training.session.finish().unwrap();
        training.capture_review(true);
        assert!(
            training.review_candidate.is_some(),
            "{}",
            training.reviews.status
        );
    }

    pub(super) fn finished_offer() -> (Project, Training, crate::runtime::Player, Chart) {
        let project = offer_project();
        let mut training = prepared(
            &project,
            Choice {
                level: Level::Easy,
                fixed: false,
                speed: 100,
            },
            keys::Mapping::Studio,
        );
        training.source = pianino_midi::project_file::sha256(project.bytes());
        training.title = "Synthetic offer exercise".into();
        let mut chart = Chart::new(project.song());
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        training.apply(&mut chart, &mut player).unwrap();
        play_finished(&mut training);
        assert_eq!(training.session.offer(), Some(Level::Medium));
        (project, training, player, chart)
    }

    #[test]
    fn earned_offer_and_preparation_owner_preserve_inline_review_navigation() {
        use crate::{
            desk::{Desk, review::Navigation},
            runtime::Phase,
        };
        let (project, mut training, _, _) = finished_offer();
        let owner = PreparedOwner::capture(&project, Some(&training), None);
        let offer =
            Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).unwrap();
        let score = training.session.score();
        let events = training.session.events().to_vec();
        let archive = training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap();
        let mut desk = Desk::new(&training.song, &training.session, true, false);
        desk.prepare_review(&project, &training.song, &training.session)
            .unwrap();
        desk.navigate_review(&project, &training.session, Navigation::NextNote);
        assert_eq!(desk.review_cursor, 1);
        let range = desk.review_range(&project, &training.session).unwrap();
        training.desk = Some(desk);
        for _ in 0..2 {
            assert!(owner.matches(&project, Some(&training), None));
            assert!(offer.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
            let preview = prepared(&project, offer.choice, keys::Mapping::Studio);
            assert_eq!(preview.session.ceiling(), Level::Medium);
            assert!(!preview.active);
        }
        let desk = training.desk.as_ref().unwrap();
        assert_eq!(desk.review_cursor, 1);
        assert_eq!(desk.review_range(&project, &training.session), Some(range));
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert_eq!(
            training
                .review_candidate
                .as_ref()
                .unwrap()
                .encode()
                .unwrap(),
            archive
        );
    }

    #[test]
    fn earned_offer_waits_for_return_from_the_review_fragment() {
        use crate::{desk::Desk, runtime::Phase};
        let (project, mut training, mut player, mut chart) = finished_offer();
        let offer =
            Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).unwrap();
        let score = training.session.score();
        let events = training.session.events().to_vec();
        let mut desk = Desk::new(&training.song, &training.session, true, false);
        desk.prepare_review(&project, &training.song, &training.session)
            .unwrap();
        training.desk = Some(desk);
        training.start_clip(&mut chart, &mut player).unwrap();
        assert!(training.desk.as_ref().unwrap().backup.is_some());
        // Even a stale outer Finished phase must not offer the parked take's
        // level while an exercise owns its source and original result.
        assert!(Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).is_none());
        training.leave_clip(&mut chart, &mut player).unwrap();
        assert!(!training.active);
        let returned = Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None)
            .expect("the returned original result still earns its next level");
        assert_eq!(returned.choice, offer.choice);
        assert!(!offer.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
    }

    #[test]
    fn earned_offer_remains_available_when_feedback_hints_are_disabled() {
        use crate::runtime::Phase;
        let (_, mut training, _, _) = finished_offer();
        let score = training.session.score();
        let mask = training.session.assigned().to_vec();
        training.hints = false;
        training.session.set_hints(false);
        assert_eq!(training.session.message(), None);
        let offer = Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None)
            .expect("quiet feedback does not disable the earned result action");
        assert_eq!(offer.choice.level, Level::Medium);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.assigned(), mask);
        assert!(!training.active);
    }

    #[test]
    fn earned_offer_raw_count_is_cached_only_for_the_finished_preparation() {
        use crate::runtime::Phase;
        let (_, mut training, mut player, mut chart) = finished_offer();
        assert_eq!(training.offer_human_count.get(), None);
        assert_eq!(training.offer_count_passes.get(), 0);
        assert!(Offer::capture(&training, Phase::Playing, keys::Mapping::Studio, None).is_none());
        assert_eq!(training.offer_count_passes.get(), 0);
        let first =
            Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).unwrap();
        assert_eq!(first.previous_human, 48);
        for _ in 0..8 {
            assert_eq!(
                Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None),
                Some(first.clone())
            );
            assert!(first.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
        }
        assert_eq!(
            training.offer_count_passes.get(),
            1,
            "paint/hit/UIA reuse one raw-mask count"
        );
        let generation = training.preparation_generation;
        training.session.accept_offer().unwrap();
        training.apply(&mut chart, &mut player).unwrap();
        assert_ne!(training.preparation_generation, generation);
        assert_eq!(training.offer_human_count.get(), None);
        assert!(Offer::capture(&training, Phase::Ready, keys::Mapping::Studio, None).is_none());
        assert_eq!(training.offer_count_passes.get(), 1);
        play_finished(&mut training);
        let second =
            Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).unwrap();
        assert_eq!(second.previous_human, 72);
        assert_ne!(second.previous_human, first.previous_human);
        assert_eq!(training.offer_count_passes.get(), 2);
        assert!(!first.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
        assert_eq!(training.offer_count_passes.get(), 2);
    }

    #[test]
    fn earned_offer_preview_cancel_and_refusal_leave_the_finished_result_immutable() {
        use crate::runtime::Phase;
        let (project, training, _, _) = finished_offer();
        let offer =
            Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).unwrap();
        let score = training.session.score();
        let mask = training.session.assigned().to_vec();
        let events = training.session.events().to_vec();
        let archive = training
            .review_candidate
            .as_ref()
            .unwrap()
            .encode()
            .unwrap();
        assert_eq!(
            offer.choice,
            Choice {
                level: Level::Medium,
                fixed: false,
                speed: 100
            }
        );
        assert_eq!(
            offer.previous_human,
            mask.iter().filter(|&&human| human).count()
        );
        assert_eq!(offer.label(), "Показать «Средний»");
        for accept in [false, true] {
            let mut next = prepared(&project, offer.choice, keys::Mapping::Studio);
            let human = next
                .session
                .assigned()
                .iter()
                .filter(|&&human| human)
                .count();
            let label = offer.preview_label(human, next.session.assigned().len() - human);
            assert!(label.contains("Средний"));
            assert!(label.contains(&format!("{} → {human}", offer.previous_human)));
            assert!(label.contains('%'));
            assert!(!next.active);
            if accept {
                // Exact production Player::configure refusal. A candidate's
                // rejected mask must never consume the completed take.
                let mut refused = crate::runtime::training_player_fixture(next.length, vec![]);
                assert!(
                    next.apply(&mut Chart::new(project.song()), &mut refused)
                        .is_err()
                );
                assert_eq!(refused.read().0, Phase::Ready);
            }
            drop(next);
            assert_eq!(training.session.score(), score);
            assert_eq!(training.session.assigned(), mask);
            assert_eq!(training.session.events(), events);
            assert_eq!(
                training
                    .review_candidate
                    .as_ref()
                    .unwrap()
                    .encode()
                    .unwrap(),
                archive
            );
            assert!(offer.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
        }
        let mut next = prepared(&project, offer.choice, keys::Mapping::Studio);
        let mut player =
            crate::runtime::training_player_fixture(next.length, next.session.assigned().to_vec());
        next.apply(&mut Chart::new(project.song()), &mut player)
            .unwrap();
        assert_eq!(Choice::current(&next), offer.choice);
        assert_eq!(player.read().0, Phase::Ready);
        assert!(!next.active);
        assert_eq!(next.session.applied_timing(), None);
        assert!(next.session.events().is_empty());
        assert_eq!(training.session.score(), score);
    }

    #[test]
    fn earned_offer_rejects_stale_result_layout_profile_and_source() {
        use crate::runtime::Phase;
        let (project, mut training, mut player, mut chart) = finished_offer();
        let offer =
            Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).unwrap();
        for phase in [
            Phase::Ready,
            Phase::Stopped,
            Phase::Error,
            Phase::Paused,
            Phase::Playing,
        ] {
            assert!(Offer::capture(&training, phase, keys::Mapping::Studio, None).is_none());
        }
        assert!(!offer.matches(&training, Phase::Finished, keys::Mapping::Virtual, None));
        training.layout = keys::Mapping::Virtual;
        assert!(Offer::capture(&training, Phase::Finished, keys::Mapping::Virtual, None).is_none());
        training.layout = keys::Mapping::Studio;
        training.calibrate(125, 7);
        assert!(Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).is_none());
        training.calibrate(0, 0);
        let skill = synthetic_skill(1, 1000);
        assert!(
            Offer::capture(
                &training,
                Phase::Finished,
                keys::Mapping::Studio,
                Some(&skill)
            )
            .is_none()
        );
        training.skill = Some(skill);
        assert!(Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).is_none());
        training.skill = None;
        training.hints = false;
        assert!(Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).is_some());
        training.hints = true;
        training.review_project = Some([7; 32]);
        assert!(!offer.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
        training.bind_review_project(&project).unwrap();
        assert!(offer.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
        training.restart(keys::Mapping::Studio, 100).unwrap();
        training.apply(&mut chart, &mut player).unwrap();
        assert_eq!(
            training.session.ceiling(),
            Level::Easy,
            "Repeat does not accept the offer"
        );
        assert_eq!(player.read().0, Phase::Ready);
        assert!(!offer.matches(&training, Phase::Finished, keys::Mapping::Studio, None));
        play_finished(&mut training);
        assert_eq!(training.session.offer(), Some(Level::Medium));
        assert!(
            !offer.matches(&training, Phase::Finished, keys::Mapping::Studio, None),
            "a later identical result has a different preview owner generation"
        );
        assert!(Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).is_some());
        training.session.cancel();
        assert!(Offer::capture(&training, Phase::Finished, keys::Mapping::Studio, None).is_none());
    }

    #[test]
    fn earned_offer_native_fixture_requires_two_real_measured_clean_repeats() {
        use crate::runtime::Phase;
        let project = from_hex(include_str!("../../../../fixtures/assist-next-level.hex"));
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        let skill = synthetic_skill(1, 1000);
        let options = |level| Options {
            level,
            speed: 100,
            hints: true,
            fixed: false,
            keyboard: keys::Mapping::Virtual,
            skill: Some(skill.clone()),
        };
        let mut chart = Chart::new(song);
        let mut training = options("hard".into())
            .prepare(song, &chart, duration, &project)
            .unwrap();
        training.source = pianino_midi::project_file::sha256(project.bytes());
        training.title = "Synthetic measured offer".into();
        let mask = [false, true, false, true, false, true, false, true, false];
        assert_eq!(training.session.assigned(), mask);
        assert_eq!(
            song.notes
                .iter()
                .map(|note| note.start_us / 1000)
                .collect::<Vec<_>>(),
            [0, 500, 1560, 2620, 3680, 4740, 5800, 6860, 7920]
        );
        let mut player = crate::runtime::training_player_fixture(duration, mask.to_vec());
        training.apply(&mut chart, &mut player).unwrap();
        play_finished(&mut training);
        assert_eq!(training.session.score().results.perfect, 4);
        assert_eq!(training.session.score().results.miss, 0);
        assert_eq!(training.session.score().results.wrong, 0);
        assert_eq!(
            training.session.offer(),
            None,
            "one short result cannot offer a level"
        );
        training.restart(keys::Mapping::Virtual, 100).unwrap();
        training.apply(&mut chart, &mut player).unwrap();
        assert_eq!(training.session.ceiling(), Level::Hard);
        assert_eq!(training.session.assigned(), mask);
        play_finished(&mut training);
        assert_eq!(training.session.score().results.perfect, 4);
        assert_eq!(training.session.offer(), Some(Level::Expert));
        assert_eq!(training.session.offer_total(), Some(8));
        let offer = Offer::capture(
            &training,
            Phase::Finished,
            keys::Mapping::Virtual,
            Some(&skill),
        )
        .unwrap();
        assert_eq!(
            offer.choice,
            Choice {
                level: Level::Expert,
                fixed: false,
                speed: 100
            }
        );
        let score = training.session.score();
        let events = training.session.events().to_vec();
        let next = options(offer.choice.name().into())
            .prepare(song, &chart, duration, &project)
            .unwrap();
        assert_eq!(
            next.session.assigned(),
            [false, true, true, true, true, true, true, true, true]
        );
        assert_eq!(next.session.total(), 8);
        assert_eq!(next.session.ceiling(), Level::Expert);
        assert_eq!(next.session.speed(), 100);
        assert_eq!(next.session.score(), Default::default());
        assert_eq!(next.session.applied_timing(), None);
        assert!(!next.active);
        drop(next);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert_eq!(training.session.offer(), Some(Level::Expert));
    }

    #[test]
    fn measured_skill_uses_the_same_physical_keys_as_the_input_and_saved_records() {
        let actual = keys::Mapping::Virtual.record_keys();
        for pitch in 0..=127u8 {
            assert_eq!(
                pianino_assist::fixed::Skill::fingering(pitch)
                    .map(|key| (i32::from(key.key), i32::from(key.shift))),
                actual[usize::from(pitch)].map(|(key, shift, _)| (key, shift)),
            );
        }
    }

    #[test]
    fn measured_profile_selection_changes_the_next_start_without_reopening_options() {
        let project = short_native_project();
        let mut training = prepared(
            &project,
            Choice {
                level: Level::Medium,
                fixed: false,
                speed: 100,
            },
            keys::Mapping::Virtual,
        );
        let before = training.session.assigned().to_vec();
        let first = before.iter().position(|&human| human).unwrap();
        let at = training.original[first].0;
        training.session.advance(at, at + 2048).unwrap();
        training
            .session
            .press(training.song.notes[first].pitch, at)
            .unwrap();
        let events = training.session.events().to_vec();
        let score = training.session.score();
        assert!(score.results.hits() > 0);
        let skill = synthetic_skill(1, 1000);
        let identity = skill.identity_bytes();
        // This is the existing assessment Save/Select handoff. Selection
        // itself does not change the prepared mask or previously scored take.
        training.skill = Some(skill);
        assert_eq!(training.session.assigned(), before);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        assert!(training.session.measured_skill().is_none());
        assert_eq!(
            training.restart(keys::Mapping::Studio, 100),
            Err(SKILL_LAYOUT_ERROR)
        );
        assert_eq!(training.session.assigned(), before);
        assert_eq!(training.session.score(), score);
        assert_eq!(training.session.events(), events);
        // Ordinary Start now explicitly prepares this selected profile.
        training.restart(keys::Mapping::Virtual, 100).unwrap();
        assert_eq!(
            training.session.measured_skill().unwrap().identity_bytes(),
            identity
        );
        assert_ne!(training.session.assigned(), before);
        assert_eq!(training.session.score(), Default::default());
        assert!(training.session.events().is_empty());
        training.restart(keys::Mapping::Virtual, 70).unwrap();
        assert_eq!(
            training.session.measured_skill().unwrap().identity_bytes(),
            identity
        );
        assert_eq!(
            training.session.assigned(),
            [false, true, false, true, false, true, false, true, false]
        );
    }

    #[test]
    fn measured_fixed_route_preserves_legacy_allocation_and_declines_other_layout() {
        let project = short_native_project();
        let song = project.song();
        let duration = song
            .tempo_map
            .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
            .unwrap();
        let skill = synthetic_skill(8, 125);
        let make = |keyboard| {
            Options {
                level: "medium".into(),
                speed: 100,
                hints: true,
                fixed: true,
                keyboard,
                skill: Some(skill.clone()),
            }
            .prepare(song, &Chart::new(song), duration, &project)
        };
        assert_eq!(make(keys::Mapping::Studio).err(), Some(SKILL_LAYOUT_ERROR));
        let mut actual = make(keys::Mapping::Virtual).unwrap();
        let mut expected = crate::virtual_score::voices(song, None).unwrap();
        pianino_assist::fixed::with_skill(&mut expected, Level::Medium as i32, 100, &skill)
            .unwrap();
        assert_eq!(
            actual.session.assigned(),
            expected
                .iter()
                .map(|note| note.owner == 0)
                .collect::<Vec<_>>()
        );
        assert!(actual.session.fixed_song());
        let before = actual.session.assigned().to_vec();
        assert_eq!(
            actual.fixed(keys::Mapping::Studio, 100),
            Err(SKILL_LAYOUT_ERROR)
        );
        assert_eq!(actual.session.assigned(), before);
    }

    #[test]
    fn measured_stable_profile_keeps_the_leading_bass_under_the_playable_melody() {
        let project = short_native_project();
        let mut training = prepared(
            &project,
            Choice {
                level: Level::Easy,
                fixed: false,
                speed: 100,
            },
            keys::Mapping::Virtual,
        );
        training.skill = Some(synthetic_skill(8, 125));
        training.restart(keys::Mapping::Virtual, 100).unwrap();
        assert_eq!(
            training.session.assigned(),
            [false, true, true, true, true, true, true, true, true]
        );
        training.session.stage_skill(20.125).unwrap();
        training.session.advance(0, 2048).unwrap();
        assert_eq!(training.session.applied_timing(), Some((20.125, 0)));
    }

    #[test]
    fn measured_limited_profile_has_an_explicit_contrast_to_the_generic_plan_at_every_level() {
        let project = short_native_project();
        for (level, expected) in [
            (Level::Beginner, vec![1, 5]),
            (Level::Easy, vec![1, 5]),
            (Level::Medium, vec![1, 5]),
            (Level::Hard, vec![1, 3, 5, 7]),
            (Level::Expert, vec![1, 3, 5, 7]),
        ] {
            let mut training = prepared(
                &project,
                Choice {
                    level,
                    fixed: false,
                    speed: 100,
                },
                keys::Mapping::Virtual,
            );
            let generic = training.session.assigned().to_vec();
            training.skill = Some(synthetic_skill(1, 1000));
            training.restart(keys::Mapping::Virtual, 100).unwrap();
            assert_eq!(training.session.ceiling(), level);
            assert_eq!(training.session.level(), level);
            // The independent native receipt reader uses this exact digest
            // for Virtual Piano + the derived synthetic profile + no timing
            // calibration. Keep the existing PNREVIEW1 input recipe intact.
            assert_eq!(
                training
                    .review_context()
                    .input_digest
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect::<String>(),
                "4346133236e78577722e467a4af2d9b8fae45773a2a60df0d42ae54606b9d038"
            );
            assert_ne!(training.session.assigned(), generic);
            assert_eq!(
                training
                    .session
                    .assigned()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &human)| human.then_some(i))
                    .collect::<Vec<_>>(),
                expected,
                "{level:?}"
            );
        }
    }

    #[test]
    fn actual_preparation_keeps_selected_fixed_level_or_adaptive_ceiling_and_original_notes() {
        let project = from_hex(include_str!("../../../../fixtures/owner-assist-chords.hex"));
        let song = project.song();
        let bytes = project.bytes().to_vec();
        for keyboard in [keys::Mapping::Studio, keys::Mapping::Virtual] {
            for level in Level::ALL {
                for speed in crate::desk::SPEEDS {
                    for fixed in [false, true] {
                        let choice = Choice {
                            level,
                            fixed,
                            speed,
                        };
                        let training = prepared(&project, choice, keyboard);
                        assert_eq!(Choice::current(&training), choice);
                        assert_eq!(training.session.assigned().len(), song.notes.len());
                        assert!(training.session.assigned().iter().any(|&human| human));
                        assert!(training.session.assigned().iter().any(|&human| !human));
                        assert_eq!(training.song, *song);
                        assert_eq!(project.bytes(), bytes);
                        assert_eq!(training.session.score(), Default::default());
                        assert!(training.session.events().is_empty());
                        assert!(!training.active);
                    }
                }
            }
        }
    }

    #[test]
    fn short_native_fixture_has_both_parts_and_the_exact_easy_adaptive_review_plan() {
        let project = short_native_project();
        assert_eq!(project.song().notes.len(), 9);
        for level in Level::ALL {
            for fixed in [false, true] {
                let choice = Choice {
                    level,
                    fixed,
                    speed: 100,
                };
                let training = prepared(&project, choice, keys::Mapping::Studio);
                assert_eq!(Choice::current(&training), choice);
                let assigned = training.session.assigned();
                assert_eq!(
                    assigned.iter().filter(|&&human| human).count(),
                    if level == Level::Beginner { 4 } else { 8 }
                );
                assert!(assigned.iter().any(|&human| !human));
                assert!(!assigned[0], "the bass remains accompaniment");
                if level == Level::Easy && !fixed {
                    assert_eq!(
                        assigned,
                        &[false, true, true, true, true, true, true, true, true]
                    );
                }
                assert_eq!(training.length, 211_680);
            }
        }
        for speed in crate::desk::SPEEDS {
            let training = prepared(
                &project,
                Choice {
                    level: Level::Easy,
                    fixed: false,
                    speed,
                },
                keys::Mapping::Studio,
            );
            assert_eq!(
                training.session.assigned(),
                &[false, true, true, true, true, true, true, true, true]
            );
        }
    }

    #[test]
    fn first_prepared_start_and_quick_repeat_bind_the_same_selected_calibration() {
        let project = short_native_project();
        let choice = Choice {
            level: Level::Easy,
            fixed: false,
            speed: 100,
        };
        let mut training = prepared(&project, choice, keys::Mapping::Studio);
        training.source = pianino_midi::project_file::sha256(project.bytes());
        let mut chart = Chart::new(project.song());
        let mut player = crate::runtime::training_player_fixture(
            training.length,
            training.session.assigned().to_vec(),
        );
        training
            .apply_start(&mut chart, &mut player, (125, 7))
            .unwrap();
        let first = training.attempt_binding.clone().unwrap();
        assert_eq!(first.calibration, Some((125, 7)));
        // A rejected endpoint changes applied timing only. The comparison
        // identity must still say which calibration the user chose at Start.
        training.calibrate(0, 0);
        assert_eq!(training.attempt_binding.as_ref().unwrap(), &first);
        training.session.restart(choice.speed).unwrap();
        training.calibrate(125, 7);
        training.apply(&mut chart, &mut player).unwrap();
        assert_eq!(training.attempt_binding.as_ref().unwrap(), &first);
        assert_eq!(Choice::current(&training), choice);
    }

    #[test]
    fn ordinary_choice_survives_stop_quick_restart_and_saved_exercise_return() {
        use super::super::reviews;
        use crate::session::attempt_review::Receipt;
        use pianino_midi::project_file::sha256;

        let project = short_native_project();
        for level in Level::ALL {
            for fixed in [false, true] {
                let choice = Choice {
                    level,
                    fixed,
                    speed: 85,
                };
                let mut training = prepared(&project, choice, keys::Mapping::Studio);
                training.normal_controls = true;
                training.title = "Assist fixture".into();
                training.source = sha256(project.bytes());
                training.calibrate(125, 7);
                let mut chart = Chart::new(project.song());
                let mut player = crate::runtime::training_player_fixture(
                    training.length,
                    training.session.assigned().to_vec(),
                );
                training.apply(&mut chart, &mut player).unwrap();
                assert_eq!(
                    training.attempt_binding.as_ref().unwrap().calibration,
                    Some((125, 7))
                );
                let original_mask = training.session.assigned().to_vec();
                training.active = true;
                training.session.stage_timing(125, 7).unwrap();
                training.session.advance(0, 2048).unwrap();
                training.session.press(84, 0).unwrap();
                training.cancel(&mut player);
                assert_eq!(Choice::current(&training), choice);
                assert!(!training.active);
                assert!(training.review_candidate.is_some());

                // The ordinary F2 path repeats the chosen mode and ceiling.
                // No new dialog and no accepted offer participate in restart.
                if fixed {
                    training.fixed(keys::Mapping::Studio, choice.speed).unwrap();
                } else {
                    training.session.restart(choice.speed).unwrap();
                }
                training.apply(&mut chart, &mut player).unwrap();
                assert_eq!(Choice::current(&training), choice);
                assert_eq!(training.session.assigned(), original_mask);
                assert!(training.session.events().is_empty());
                assert_eq!(
                    training.attempt_binding.as_ref().unwrap().calibration,
                    Some((125, 7))
                );

                training.session.stage_timing(125, 7).unwrap();
                training.session.advance(0, 2048).unwrap();
                training.session.press(84, 0).unwrap();
                training.capture_review(false);
                let detail = training.review_candidate.as_ref().unwrap().clone();
                let archive = detail.encode().unwrap();
                let receipt = Receipt {
                    id: detail.id,
                    bytes: archive.len() as u64,
                    digest: sha256(&archive),
                };
                training.reviews.problems = detail.snapshot.problems().unwrap();
                training.reviews.detail = Some((receipt, Box::new(detail)));
                training.reviews.view = reviews::View::Detail;
                let original_score = training.session.score();
                let original_events = training.session.events().to_vec();
                let clip = training.prepare_saved_clip(&project, false).unwrap();
                let mut clip_chart = Chart::new(project.song());
                let (id, _) = training
                    .commit_saved_clip(clip, &project, &mut clip_chart)
                    .unwrap();
                assert!(
                    !training.review_enabled(0x703),
                    "saved exercise cannot change the selected choice"
                );
                training.exit_saved_clip(id, &project).unwrap();
                assert!(training.normal_controls);
                assert_eq!(Choice::current(&training), choice);
                assert_eq!(training.session.assigned(), original_mask);
                assert_eq!(training.session.score(), original_score);
                assert_eq!(training.session.events(), original_events);
                assert_eq!(
                    training
                        .reviews
                        .detail
                        .as_ref()
                        .unwrap()
                        .1
                        .encode()
                        .unwrap(),
                    archive
                );
            }
        }
    }

    #[test]
    fn one_difficulty_list_distinguishes_every_fixed_level_from_each_adaptive_ceiling() {
        for (index, level) in Level::ALL.into_iter().enumerate() {
            for (speed_index, speed) in crate::desk::SPEEDS.into_iter().enumerate() {
                let fixed = Choice::selected(index, 4, speed_index).unwrap();
                assert_eq!(
                    (fixed.level, fixed.fixed, fixed.speed),
                    (level, true, speed)
                );
                let adaptive = Choice::selected(5, index, speed_index).unwrap();
                assert_eq!(
                    (adaptive.level, adaptive.fixed, adaptive.speed),
                    (level, false, speed)
                );
                assert_eq!(fixed.difficulty(), index);
                assert_eq!(adaptive.difficulty(), 5);
            }
        }
        assert!(Choice::selected(6, 2, 3).is_none());
        assert!(Choice::selected(5, 5, 3).is_none());
        assert!(Choice::selected(2, 2, 4).is_none());
    }

    #[test]
    fn preview_describes_initial_exact_ownership_without_claiming_an_adaptive_final_share() {
        assert_eq!(
            preview_label(2, 7),
            "На старте: ваша партия 2 из 9 нот (22.2%); сопровождение 7 (77.8%)."
        );
        assert_eq!(
            preview_label(0, 0),
            "На старте: в этой партии нет музыкальных нот."
        );
    }
}
