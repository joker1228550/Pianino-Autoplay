use super::*;
use crate::{model::Chart, training::Training};
use pianino_midi::{Project, project_file};
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(std::env::temp_dir().join(format!(
            "pianino-assist-choice-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
    fn path(&self) -> PathBuf {
        self.0.join(NAME)
    }
    fn state(&self) -> State {
        State::open(Some(self.path()), false)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn profile(rate: u8, gap: u16) -> Profile {
    Profile::read(format!(r#"{{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-26T01:02:03.0000000Z","NotesPerSecond":{rate},"RepeatGapMs":{gap},"MaxTravel":8,"ChordKeys":3,"TimingOffsetMs":20.125,"TimingSpreadMs":0,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":["0:69,84","0:69,84,85","0:73,80,89","0:82,85"]}}"#).into_bytes()).unwrap()
}

fn project() -> Project {
    // Existing synthetic nine-note regression, with no external song.
    let hex = concat!(
        "4d546864000000060000000100644d54726b0000006800ff030e417474656d707420726576696577",
        "00ff510307a12000c0000090243c64903c5514803c0064903c5514803c0064903c5514803c00",
        "64903c5514803c0064903c5514803c0064903c5514803c0064903c5514803c0064903c551480240000803c0000ff2f00"
    );
    let bytes: Vec<_> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    Project::new(&bytes).unwrap()
}

fn prepare(
    settings: &Settings,
    project: &Project,
    layout: keys::Mapping,
) -> Result<Training, &'static str> {
    let song = project.song();
    let duration = song
        .tempo_map
        .tick_to_frame(song.duration_ticks, pianino_preview::RATE)
        .unwrap();
    settings
        .options(layout)
        .prepare(song, &Chart::new(song), duration, project)
}

#[test]
fn reading_and_cancelled_drafts_never_create_preferences() {
    let root = Root::new();
    let state = root.state();
    assert!(state.warning.is_none());
    let original = state.settings().encode().unwrap();
    let mut draft = state.settings().clone();
    draft.profile = Some(profile(8, 125));
    draft.choice.fixed = false;
    drop(draft);
    assert_eq!(state.settings().encode().unwrap(), original);
    assert!(!root.0.exists());
}

#[test]
fn every_ordinary_choice_and_exact_selected_profile_survives_a_fresh_process_state() {
    let root = Root::new();
    for fixed in [false, true] {
        for level in Level::ALL {
            for speed in crate::desk::SPEEDS {
                let mut state = root.state();
                let value = Settings {
                    choice: Choice {
                        level,
                        fixed,
                        speed,
                    },
                    hints: false,
                    profile: Some(profile(8, 125)),
                };
                let raw = value.encode().unwrap();
                state.save(value).unwrap();
                drop(state);
                let reopened = root.state();
                assert_eq!(reopened.settings().encode().unwrap(), raw);
                assert_eq!(reopened.settings().skill().unwrap().offset_ms(), 20.125);
            }
        }
    }
}

#[test]
fn choose_exit_reenter_and_restart_preserve_selection_without_relabelling_old_take() {
    let root = Root::new();
    let mut state = root.state();
    let mut settings = state.settings().clone();
    settings.choice.fixed = false;
    settings.choice.level = Level::Hard;
    settings.profile = Some(profile(8, 125));
    state.save(settings).unwrap();
    let project = project();
    let mut old = prepare(state.settings(), &project, keys::Mapping::Virtual).unwrap();
    old.attach_history_digest("fixture", true, project_file::sha256(project.bytes()));
    old.bind_review_project(&project).unwrap();
    let mut player =
        crate::runtime::training_player_fixture(old.length, old.session.assigned().to_vec());
    let mut chart = Chart::new(&old.song);
    old.apply(&mut chart, &mut player).unwrap();
    let original_context = old.review_context();
    let original_identity = old.session.measured_skill().unwrap().identity_bytes();
    let original_mask = old.session.assigned().to_vec();
    let first = original_mask.iter().position(|&human| human).unwrap();
    let at = old.original[first].0;
    old.session.advance(at, at + 2048).unwrap();
    old.session.press(old.song.notes[first].pitch, at).unwrap();
    let events = old.session.events().to_vec();
    let score = old.session.score();
    state.select_profile(Some(profile(1, 1000))).unwrap();
    old.skill = state.settings().skill();
    assert_eq!(
        old.session.measured_skill().unwrap().identity_bytes(),
        original_identity
    );
    assert_eq!(old.session.assigned(), original_mask);
    assert_eq!(old.session.score(), score);
    assert_eq!(old.session.events(), events);
    old.active = true;
    old.cancel(&mut player);
    let review = old.review_candidate.as_ref().unwrap();
    assert_eq!(review.context, original_context);
    assert_eq!(review.snapshot.events, events);
    let old_review = review.encode().unwrap();
    // Leaving Assist discards its Training, not the next selection.
    drop(old);
    let next = prepare(state.settings(), &project, keys::Mapping::Virtual).unwrap();
    assert!(!next.active);
    assert!(!next.session.fixed_song());
    assert_eq!(next.session.ceiling(), Level::Hard);
    assert_ne!(next.session.assigned(), original_mask);
    assert_ne!(
        next.session.measured_skill().unwrap().identity_bytes(),
        original_identity
    );
    let next_mask = next.session.assigned().to_vec();
    drop(next);
    drop(state);
    let reopened = root.state();
    let after_restart = prepare(reopened.settings(), &project, keys::Mapping::Virtual).unwrap();
    assert_eq!(after_restart.session.assigned(), next_mask);
    assert_eq!(
        prepare(reopened.settings(), &project, keys::Mapping::Studio).err(),
        Some(crate::training::setup::SKILL_LAYOUT_ERROR)
    );
    assert!(crate::session::attempt_review::Detail::decode(&old_review).is_ok());
}

#[test]
fn reset_profile_is_explicit_and_survives_reentry() {
    let root = Root::new();
    let mut state = root.state();
    state.select_profile(Some(profile(8, 125))).unwrap();
    let chosen = fs::read(root.path()).unwrap();
    assert!(state.settings().profile.is_some());
    assert!(Profile::read(b"{}".to_vec()).is_err());
    assert_eq!(fs::read(root.path()).unwrap(), chosen);
    state.select_profile(None).unwrap();
    let reopened = root.state();
    assert!(reopened.settings().skill().is_none());
    assert_eq!(reopened.settings().choice, Choice::default());
}

#[test]
fn stale_writer_and_busy_file_keep_active_preferences_and_can_retry_on_reopen() {
    let root = Root::new();
    let mut a = root.state();
    let mut b = root.state();
    a.select_profile(Some(profile(8, 125))).unwrap();
    assert_eq!(b.select_profile(None), Err(CHANGED));
    assert!(b.settings().skill().is_none());
    b.retry_read().unwrap();
    assert_eq!(
        b.settings().skill().unwrap().identity_bytes(),
        a.settings().skill().unwrap().identity_bytes()
    );
    let before = fs::read(root.path()).unwrap();
    fs::write(
        root.path().with_file_name(format!("{NAME}.writing")),
        b"previous owner",
    )
    .unwrap();
    assert_eq!(b.select_profile(None), Err(BUSY));
    assert_eq!(fs::read(root.path()).unwrap(), before);
    assert!(b.settings().skill().is_some());
    assert_eq!(
        fs::read(root.path().with_file_name(format!("{NAME}.writing"))).unwrap(),
        b"previous owner"
    );
}

#[test]
fn malformed_unknown_truncated_and_oversized_records_are_never_replaced() {
    let settings = Settings {
        profile: Some(profile(8, 125)),
        ..Settings::default()
    };
    let good = settings.encode().unwrap();
    for mut bad in [
        good[..15].to_vec(),
        good[..good.len() - 1].to_vec(),
        vec![0; LIMIT + 1],
        good.clone(),
    ] {
        if bad.len() == good.len() {
            bad[6] = b'9';
        }
        let root = Root::new();
        fs::create_dir_all(&root.0).unwrap();
        fs::write(root.path(), &bad).unwrap();
        let mut state = root.state();
        assert!(state.warning.is_some());
        assert!(state.select_profile(None).is_err());
        assert_eq!(fs::read(root.path()).unwrap(), bad);
        assert!(state.settings().skill().is_none());
    }
    for (index, value) in [(8, 5), (9, 2), (10, 99), (11, 2)] {
        let mut bad = good.clone();
        bad[index] = value;
        assert!(Settings::decode(&bad).is_err());
    }
}

#[test]
fn legacy_choice_is_read_only_until_explicit_save_and_both_callers_share_one_codec() {
    let root = Root::new();
    fs::create_dir_all(&root.0).unwrap();
    let mut legacy = MAGIC.to_vec();
    legacy.extend([Level::Hard as u8, 0, 70]);
    fs::write(root.path(), &legacy).unwrap();
    let mut state = root.state();
    assert!(state.warning.is_none());
    assert_eq!(
        state.settings().choice,
        Choice {
            level: Level::Hard,
            fixed: false,
            speed: 70
        }
    );
    assert!(state.settings().profile.is_none());
    assert_eq!(fs::read(root.path()).unwrap(), legacy);
    let selected = profile(8, 125);
    let exact = selected.raw.clone();
    state.select_profile(Some(selected)).unwrap();
    let canonical = fs::read(root.path()).unwrap();
    assert_eq!(&canonical[16..], exact);
    assert_eq!(
        crate::training::preferences::load(&root.path()).unwrap(),
        Some(state.settings().choice)
    );
    let next = Choice {
        level: Level::Easy,
        fixed: true,
        speed: 85,
    };
    crate::training::preferences::save(&root.path(), next).unwrap();
    let reopened = root.state();
    assert_eq!(reopened.settings().choice, next);
    assert_eq!(reopened.settings().profile.as_ref().unwrap().bytes(), exact);
    assert!(state.verify_current().is_err());
    assert_eq!(state.settings().choice.speed, 70);
    assert_eq!(state.settings().profile.as_ref().unwrap().bytes(), exact);
}

#[test]
fn exact_disk_change_refuses_admission_even_when_the_decoded_skill_is_equal() {
    let root = Root::new();
    let mut state = root.state();
    state.select_profile(Some(profile(8, 125))).unwrap();
    state.verify_current().unwrap();
    let mut next = state.settings().clone();
    let mut raw = next.profile.as_ref().unwrap().bytes().to_vec();
    raw.push(b' ');
    next.profile = Some(Profile::read(raw).unwrap());
    assert_eq!(
        next.skill().unwrap().identity_bytes(),
        state.settings().skill().unwrap().identity_bytes()
    );
    fs::write(root.path(), next.encode().unwrap()).unwrap();
    assert_eq!(state.verify_current(), Err(CHANGED));
    assert_eq!(state.select_profile(None), Err(CHANGED));
    assert_eq!(fs::read(root.path()).unwrap(), next.encode().unwrap());
}
