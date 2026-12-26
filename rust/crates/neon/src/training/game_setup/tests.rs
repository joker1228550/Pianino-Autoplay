use super::*;
use crate::{model::Chart, training::setup::Options};
use pianino_assist::{Level, Owner, majestic};
use std::{fs, path::PathBuf, sync::atomic::AtomicU64};

fn project(bass_end: u32) -> Project {
    // A short original ten-note exercise: two bass attacks and eight C4
    // repetitions. A long-bass variant deliberately becomes unsafe after
    // accepted Review subdivision; the positive fixture uses real rests.
    let mut events = vec![
        (0, 0x90, 36, 60),
        (0, 0x90, 43, 60),
        (bass_end, 0x80, 36, 0),
        (50, 0x80, 43, 0),
    ];
    for index in 0..8 {
        let tick = 100 + index * 120;
        events.push((tick, 0x90, 60, 85));
        events.push((tick + 20, 0x80, 60, 0));
    }
    events.sort_unstable();
    let mut track = vec![0, 0xff, 0x51, 3, 7, 0xa1, 0x20];
    let mut previous = 0;
    for (tick, status, pitch, velocity) in events {
        let mut delta = tick - previous;
        let mut variable = vec![(delta & 127) as u8];
        delta >>= 7;
        while delta != 0 {
            variable.push(((delta & 127) as u8) | 128);
            delta >>= 7;
        }
        track.extend(variable.iter().rev());
        track.extend([status, pitch, velocity]);
        previous = tick;
    }
    track.extend([0, 0xff, 0x2f, 0]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\0\x64MTrk".to_vec();
    bytes.extend((track.len() as u32).to_be_bytes());
    bytes.extend(track);
    Project::new(&bytes).unwrap()
}

struct Fixture {
    project: Project,
    review: Arc<Review>,
}

impl Fixture {
    fn new() -> Self {
        Self::from_project(project(50))
    }

    fn from_project(project: Project) -> Self {
        let review = Arc::new(
            majestic::prepare_with_timing(
                &project,
                &keys::Mapping::Virtual.preparation(),
                majestic::Tempo::Keep,
                majestic::Profile::Preparation,
                None,
                majestic::TimingChoice::Manual(majestic::ManualTiming {
                    hold_ms: 24,
                    modifier_lead_ms: 12,
                    max_notes_per_burst: 6,
                    burst_gap_ms: 19,
                }),
            )
            .unwrap(),
        );
        assert!(review.report.playable());
        Self { project, review }
    }

    fn current<'a>(&'a self, training: Option<&'a Training>) -> Current<'a> {
        Current {
            project: &self.project,
            review: &self.review,
            keyboard: keys::Mapping::Virtual,
            training,
            calibration: (-8_750, 17),
        }
    }

    fn input(&self, fixed: bool) -> Input {
        Input::capture_current(self.current(None), Profile::Base, parameters(fixed)).unwrap()
    }

    fn training(&self) -> Training {
        Options {
            level: "medium".into(),
            speed: 100,
            hints: false,
            fixed: true,
            keyboard: keys::Mapping::Virtual,
            skill: None,
        }
        .prepare(
            self.project.song(),
            &Chart::new(self.project.song()),
            self.project.song().duration_us * u64::from(pianino_preview::RATE) / 1_000_000,
            &self.project,
        )
        .unwrap()
    }
}

fn parameters(fixed: bool) -> Parameters {
    Parameters {
        choice: Choice {
            level: Level::Medium,
            fixed,
            speed: 100,
        },
        lookahead_ms: 5000,
    }
}

struct ProfileFile(PathBuf);

impl ProfileFile {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "pianino-game-assist-profile-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        let value = Self(path);
        fs::write(value.path(), profile::fixture(12.25)).unwrap();
        value
    }

    fn path(&self) -> PathBuf {
        self.0.join("skill.json")
    }

    fn selected(&self) -> Profile {
        Profile::Measured(profile::Selection::load(&self.path(), keys::Mapping::Virtual).unwrap())
    }
}

impl Drop for ProfileFile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn context_error(result: Result<(), Error>, message: &'static str) {
    assert!(matches!(result, Err(Error::Context(actual)) if actual == message));
}

#[test]
fn fixed_and_adaptive_preflight_keep_the_accepted_notes_and_physical_mapping() {
    let fixture = Fixture::new();
    let before = fixture.project.bytes().to_vec();
    let reviewed = fixture.review.midi().unwrap().to_vec();
    let cancel = AtomicBool::new(false);
    for fixed in [true, false] {
        let input = fixture.input(fixed);
        let prepared = input.prepare(&cancel).unwrap();
        let plan = prepared.plan();
        assert_eq!(plan.notes().len(), fixture.review.song.notes.len());
        for note in plan.notes() {
            let reviewed = &fixture.review.song.notes[note.id as usize];
            assert_eq!(
                (note.pitch, note.start_us, note.end_us),
                (reviewed.pitch, reviewed.start_us, reviewed.end_us),
            );
        }
        assert_eq!(plan.settings().timing, fixture.review.report.after);
        assert_eq!(plan.settings().offset_us, -8_750);
        assert_eq!(plan.commit_horizon_ms(), 5250);
        assert_eq!(
            plan.physical_layout(),
            &keys::Mapping::Virtual.preparation()
        );
        assert!(plan.initial_counts().human > 0 && plan.initial_counts().piano > 0);
        assert_eq!(plan.initial_counts().unavailable, 0);
        let keyboard = if fixed {
            assert_eq!(plan.checked_variants(), 1);
            plan.fixed().unwrap()
        } else {
            assert_eq!(plan.checked_variants(), plan.phrases().len() * 5);
            assert!(plan.phrase(0, Level::Hard).is_none());
            plan.phrase(0, Level::Medium).unwrap()
        };
        for edge in keyboard.edges().iter().filter(|edge| edge.down) {
            if let Some(id) = edge.note_id {
                let note = plan.notes().iter().find(|note| note.id == id).unwrap();
                assert_eq!(
                    edge.code,
                    keys::Mapping::Virtual.preparation()[note.pitch as usize]
                        .unwrap()
                        .code,
                );
                assert_eq!(edge.at_us, note.start_us as i64);
            }
        }
        // The conservative base never claims the low bass as human skill;
        // its program key is physical scan2, not calibrated ordinal/pitch36.
        let bass = plan
            .notes()
            .iter()
            .position(|note| note.pitch == 36)
            .unwrap();
        assert_eq!(plan.initial_owners()[bass], Owner::Piano);
        assert!(keyboard.edges().iter().any(|edge| {
            edge.down && edge.note_id == Some(plan.notes()[bass].id) && edge.code == 2
        }));
        prepared
            .input
            .verify_current(fixture.current(None), &cancel)
            .unwrap();
    }
    assert_eq!(fixture.project.bytes(), before);
    assert_eq!(fixture.review.midi().unwrap(), reviewed);
}

#[test]
fn measured_profile_uses_exact_file_and_its_own_correction_without_retiming() {
    let fixture = Fixture::new();
    let file = ProfileFile::new();
    let bytes = fs::read(file.path()).unwrap();
    let input =
        Input::capture_current(fixture.current(None), file.selected(), parameters(true)).unwrap();
    assert_eq!(input.profile().bytes(), Some(bytes.as_slice()));
    assert_eq!(
        input.identity().profile_file,
        Some(project_file::sha256(&bytes))
    );
    let prepared = input.prepare(&AtomicBool::new(false)).unwrap();
    assert_eq!(prepared.plan().settings().offset_us, 12_250);
    for note in prepared.plan().notes() {
        assert_eq!(
            note.start_us,
            fixture.review.song.notes[note.id as usize].start_us
        );
    }
    assert_eq!(fs::read(file.path()).unwrap(), bytes);
    assert_eq!(prepared.input().profile().bytes(), Some(bytes.as_slice()));
}

#[test]
fn same_bytes_reopened_project_and_equal_recomputed_review_are_different_owners() {
    let fixture = Fixture::new();
    let input = fixture.input(true);
    let cancel = AtomicBool::new(false);
    let reopened = Project::new(fixture.project.bytes()).unwrap();
    context_error(
        input.verify_current(
            Current {
                project: &reopened,
                ..fixture.current(None)
            },
            &cancel,
        ),
        SOURCE,
    );
    let replacement = Arc::new(
        majestic::prepare_with_timing(
            &fixture.project,
            &keys::Mapping::Virtual.preparation(),
            majestic::Tempo::Keep,
            majestic::Profile::Preparation,
            None,
            fixture.review.report.after.choice,
        )
        .unwrap(),
    );
    assert_eq!(replacement.midi().unwrap(), fixture.review.midi().unwrap());
    context_error(
        input.verify_current(
            Current {
                review: &replacement,
                ..fixture.current(None)
            },
            &cancel,
        ),
        SOURCE,
    );
    let mut edited = fixture.project.clone();
    let id = edited.id_at(1).unwrap();
    let mut change = edited.edit(id);
    change.transpose = 2;
    edited.set(&[(id, change)]).unwrap();
    assert_eq!(edited.bytes(), fixture.project.bytes());
    context_error(
        input.verify_current(
            Current {
                project: &edited,
                ..fixture.current(None)
            },
            &cancel,
        ),
        SOURCE,
    );
    input
        .verify_current(fixture.current(None), &cancel)
        .unwrap();
}

#[test]
fn changed_take_profile_layout_and_calibration_cannot_admit_an_old_preflight() {
    let fixture = Fixture::new();
    let mut training = fixture.training();
    let input = Input::capture_current(
        fixture.current(Some(&training)),
        Profile::Base,
        parameters(true),
    )
    .unwrap();
    let before = training.session.score();
    let owner = training.reviews.owner;
    let cancel = AtomicBool::new(false);
    let prepared = input.prepare(&cancel).unwrap();
    input
        .verify_current(fixture.current(Some(&training)), &cancel)
        .unwrap();
    context_error(input.verify_current(fixture.current(None), &cancel), OWNER);
    let another = fixture.training();
    assert_ne!(another.reviews.owner, owner);
    context_error(
        input.verify_current(fixture.current(Some(&another)), &cancel),
        OWNER,
    );
    training.skill = Some(Skill::decode(&profile::fixture(1.5)).unwrap());
    context_error(
        input.verify_current(fixture.current(Some(&training)), &cancel),
        OWNER,
    );
    training.skill = None;
    context_error(
        input.verify_current(
            Current {
                calibration: (-8_750, 18),
                ..fixture.current(Some(&training))
            },
            &cancel,
        ),
        LAYOUT,
    );
    // A changed physical mapping first invalidates Review provenance.
    context_error(
        input.verify_current(
            Current {
                keyboard: keys::Mapping::Studio,
                ..fixture.current(Some(&training))
            },
            &cancel,
        ),
        SOURCE,
    );
    training.active = true;
    context_error(
        input.verify_current(fixture.current(Some(&training)), &cancel),
        BUSY,
    );
    training.active = false;
    prepared
        .input
        .verify_current(fixture.current(Some(&training)), &cancel)
        .unwrap();
    assert_eq!(training.session.score(), before);
    assert_eq!(training.reviews.owner, owner);
    assert!(!training.hints && training.skill.is_none());
}

#[test]
fn changed_profile_bytes_and_cancellation_preserve_the_existing_take_and_selection() {
    let fixture = Fixture::new();
    let training = fixture.training();
    let file = ProfileFile::new();
    let input = Input::capture_current(
        fixture.current(Some(&training)),
        file.selected(),
        parameters(false),
    )
    .unwrap();
    let before = training.session.score();
    let owner = training.reviews.owner;
    let original = input.profile().bytes().unwrap().to_vec();
    let cancel = AtomicBool::new(true);
    assert!(matches!(
        input.prepare(&cancel),
        Err(Error::Feasibility(Rejection {
            reason: game_plan::Reason::Cancelled,
            ..
        }))
    ));
    cancel.store(false, Ordering::Release);
    let prepared = input.prepare(&cancel).unwrap();
    // Same decoded skill, different exact selected bytes: no silent refresh.
    let mut changed = original.clone();
    changed.push(b'\n');
    assert_eq!(
        Skill::decode(&changed).unwrap().identity_bytes(),
        Skill::decode(&original).unwrap().identity_bytes()
    );
    fs::write(file.path(), &changed).unwrap();
    assert!(matches!(input.prepare(&cancel), Err(Error::Context(_))));
    assert!(matches!(
        prepared
            .input
            .verify_current(fixture.current(Some(&training)), &cancel),
        Err(Error::Context(_))
    ));
    assert_eq!(input.profile().bytes(), Some(original.as_slice()));
    assert_eq!(
        prepared.input().profile().bytes(),
        Some(original.as_slice())
    );
    assert_eq!(fs::read(file.path()).unwrap(), changed);
    assert_eq!(training.session.score(), before);
    assert_eq!(training.reviews.owner, owner);
    assert!(!training.active && training.skill.is_none());
}

#[test]
fn capture_rejects_extra_speed_and_mutated_review_before_any_preparation() {
    let mut fixture = Fixture::new();
    let mut slow = parameters(true);
    slow.choice.speed = 75;
    assert!(matches!(
        Input::capture_current(fixture.current(None), Profile::Base, slow),
        Err(Error::Context(TEMPO))
    ));
    Arc::get_mut(&mut fixture.review).unwrap().song.notes[0].velocity -= 1;
    assert!(matches!(
        Input::capture_current(fixture.current(None), Profile::Base, parameters(true)),
        Err(Error::Context(SOURCE))
    ));
    let mut fixture = Fixture::new();
    Arc::get_mut(&mut fixture.review)
        .unwrap()
        .report
        .after
        .hold_ms += 1;
    assert!(matches!(
        Input::capture_current(fixture.current(None), Profile::Base, parameters(true)),
        Err(Error::Context(SOURCE))
    ));
}

#[test]
fn retained_input_keeps_review_immutable_and_the_local_fixed_session_unconsumed() {
    let mut fixture = Fixture::new();
    let training = fixture.training();
    assert!(training.session.fixed_song());
    assert!(training.session.prepared_plan().is_none());
    let input = Input::capture_current(
        fixture.current(Some(&training)),
        Profile::Base,
        parameters(true),
    )
    .unwrap();
    assert!(Arc::get_mut(&mut fixture.review).is_none());
    let prepared = input.prepare(&AtomicBool::new(false)).unwrap();
    assert!(prepared.plan().fixed().is_some());
    assert!(training.session.fixed_song());
    assert!(training.session.prepared_plan().is_none());
    assert!(!training.active);
}

#[test]
fn restarting_the_same_training_with_an_equal_empty_score_retires_the_preflight() {
    let fixture = Fixture::new();
    let mut training = fixture.training();
    let current = fixture.current(Some(&training));
    let input = Input::capture_current(current, Profile::Base, parameters(true)).unwrap();
    let prepared = input.prepare(&AtomicBool::new(false)).unwrap();
    let owner = training.reviews.owner;
    let score = training.session.score();
    let choice = Choice::current(&training);
    let previous = training.session.take_identity();
    training.fixed(keys::Mapping::Virtual, 100).unwrap();
    assert_eq!(training.reviews.owner, owner);
    assert_eq!(training.session.score(), score);
    assert_eq!(Choice::current(&training), choice);
    assert_ne!(training.session.take_identity(), previous);
    context_error(
        prepared
            .input
            .verify_current(fixture.current(Some(&training)), &AtomicBool::new(false)),
        OWNER,
    );
    let next = Input::capture_current(
        fixture.current(Some(&training)),
        Profile::Base,
        parameters(true),
    )
    .unwrap();
    next.prepare(&AtomicBool::new(false)).unwrap();
}

#[test]
fn playable_review_with_contiguous_program_holds_is_refused_without_repair() {
    let fixture = Fixture::from_project(project(960));
    let training = fixture.training();
    let source = fixture.project.bytes().to_vec();
    let midi = fixture.review.midi().unwrap().to_vec();
    let score = training.session.score();
    let take = training.session.take_identity();
    assert!(fixture.review.report.playable());
    // Review preparation splits the authored hold into repeated attacks.
    // Accepting its MIDI-only timing does not prove shared Assist key safety.
    assert!(
        fixture
            .review
            .song
            .notes
            .iter()
            .filter(|n| n.pitch == 36)
            .count()
            > 1
    );
    let input = Input::capture_current(
        fixture.current(Some(&training)),
        Profile::Base,
        parameters(true),
    )
    .unwrap();
    assert!(matches!(
        input.prepare(&AtomicBool::new(false)),
        Err(Error::Feasibility(Rejection {
            reason: game_plan::Reason::KeyConflict,
            ..
        }))
    ));
    assert_eq!(fixture.project.bytes(), source);
    assert_eq!(fixture.review.midi().unwrap(), midi);
    assert_eq!(training.session.score(), score);
    assert_eq!(training.session.take_identity(), take);
    assert!(!training.active && training.skill.is_none());
}

#[test]
fn actual_native_short_bass_fixture_prepares_all_six_measured_game_choices() {
    let text = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/game-assist-short-bass.hex"
    ));
    let bytes: Vec<u8> = text
        .trim()
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    assert_eq!(bytes.len(), 126);
    let project = Project::new(&bytes).unwrap();
    assert_eq!(project.song().notes.len(), 9);
    assert_eq!(project.song().notes[0].end_us, 250_000);
    let review = Arc::new(
        majestic::prepare_measured_with_timing(
            &project,
            &keys::Mapping::Virtual.preparation(),
            majestic::Tempo::Keep,
            majestic::Profile::Preparation,
            None,
            majestic::TimingChoice::Automatic,
        )
        .unwrap(),
    );
    assert!(review.report.playable());
    assert_eq!(review.song.notes.len(), 9);
    let fixture = Fixture { project, review };
    let profile_bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../baseline/fixtures/unified-r2-skill.json"
    ))
    .to_vec();
    // Ordinary local preparation uses the same exact source and measured
    // file before any game Review is accepted. The first C2 attack is
    // reachable; its white-key ordinal 0 cannot jump to C4 ordinal 14 under
    // this fixture's MaxTravel 8, even after automatic attacks or rests.
    let local = Options {
        level: "hard".into(),
        speed: 100,
        hints: true,
        fixed: false,
        keyboard: keys::Mapping::Virtual,
        skill: Some(Skill::decode(&profile_bytes).unwrap()),
    }
    .prepare(
        fixture.project.song(),
        &Chart::new(fixture.project.song()),
        fixture.project.song().duration_us * u64::from(pianino_preview::RATE) / 1_000_000,
        &fixture.project,
    )
    .unwrap();
    assert_eq!(local.session.total(), 1);
    assert_eq!(
        local.session.assigned(),
        &[true, false, false, false, false, false, false, false, false]
    );
    assert!(!local.active);
    assert_eq!(local.session.score(), Default::default());
    let profile = Profile::Retained {
        skill: Skill::decode(&profile_bytes).unwrap(),
        bytes: profile_bytes,
    };
    let cancel = AtomicBool::new(false);
    for fixed in [true, false] {
        for level in Level::ALL {
            let input = Input::capture_current(
                fixture.current(None),
                profile.clone(),
                Parameters {
                    choice: Choice {
                        level,
                        fixed,
                        speed: 100,
                    },
                    lookahead_ms: 5000,
                },
            )
            .unwrap();
            let prepared = input.prepare(&cancel).unwrap();
            let plan = prepared.plan();
            assert_eq!(
                (plan.initial_counts().human, plan.initial_counts().piano),
                (1, 8)
            );
            assert_eq!(plan.settings().offset_us, 20_125);
            assert_eq!(plan.notes().len(), 9);
            assert_eq!(fixture.project.bytes(), bytes);
        }
    }
}

#[test]
fn retained_profile_binds_exact_bytes_without_substituting_an_equal_measurement() {
    let fixture = Fixture::new();
    let file = ProfileFile::new();
    let raw = fs::read(file.path()).unwrap();
    let skill = Skill::decode(&raw).unwrap();
    let input = Input::capture_current(
        fixture.current(None),
        Profile::Retained {
            bytes: raw.clone(),
            skill: skill.clone(),
        },
        parameters(true),
    )
    .unwrap();
    let ready = input.prepare(&AtomicBool::new(false)).unwrap();
    assert_eq!(ready.input().profile().bytes(), Some(raw.as_slice()));
    assert_eq!(
        ready.input().identity().profile_file,
        Some(project_file::sha256(&raw))
    );
    let mut changed = raw.clone();
    changed.push(b' ');
    let changed_skill = Skill::decode(&changed).unwrap();
    assert_eq!(changed_skill.identity_bytes(), skill.identity_bytes());
    let other = Input::capture_current(
        fixture.current(None),
        Profile::Retained {
            bytes: changed.clone(),
            skill: changed_skill,
        },
        parameters(true),
    )
    .unwrap();
    assert_ne!(input.identity().profile_file, other.identity().profile_file);
    let mut invalid = raw;
    invalid[0] = b'[';
    assert!(
        Input::capture_current(
            fixture.current(None),
            Profile::Retained {
                bytes: invalid,
                skill
            },
            parameters(true),
        )
        .is_err()
    );
    input
        .verify_current(fixture.current(None), &AtomicBool::new(false))
        .unwrap();
}

#[test]
fn live_preparation_uses_the_accepted_review_song_timing_and_original_take() {
    let fixture = Fixture::new();
    let training = fixture.training();
    let original_take = training.session.take_identity();
    let raw = profile::fixture(12.25);
    let skill = Skill::decode(&raw).unwrap();
    let cancel = AtomicBool::new(false);
    for fixed in [true, false] {
        let input = Input::capture_current(
            fixture.current(Some(&training)),
            Profile::Retained {
                bytes: raw.clone(),
                skill: skill.clone(),
            },
            Parameters {
                lookahead_ms: super::super::game::LOOKAHEAD_MS,
                ..parameters(fixed)
            },
        )
        .unwrap();
        let game = super::super::game::Input::accepted_fixture(
            &fixture.project,
            &fixture.review,
            skill.clone(),
            input.clone(),
        );
        let ready = game.prepare(parameters(fixed).choice, &cancel).unwrap();
        assert!(ready.attempt.is_fresh());
        assert_eq!(
            ready.attempt.prepared().accepted_timing(),
            Some(fixture.review.report.after)
        );
        assert_eq!(
            ready.attempt.prepared().notes().len(),
            fixture.review.song.notes.len()
        );
        for note in ready.attempt.prepared().notes() {
            let accepted = &fixture.review.song.notes[note.id as usize];
            assert_eq!(
                (note.pitch, note.start_us, note.end_us),
                (accepted.pitch, accepted.start_us, accepted.end_us)
            );
        }
        input
            .verify_current(fixture.current(Some(&training)), &cancel)
            .unwrap();
        assert_eq!(training.session.take_identity(), original_take);
        assert!(training.session.events().is_empty());
    }
}
