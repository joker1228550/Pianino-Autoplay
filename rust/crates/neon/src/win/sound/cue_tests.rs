//! These tests also compile against the unmodified C38 sound panel. The
//! before/after check grafts only this module and its cfg(test) declaration.
use super::*;
use pianino_assist::majestic::{self, Key, Tempo};
use std::time::{Duration, Instant};

fn project() -> Project {
    // Existing numerical scheduling exercise: a held note and eighteen
    // repeated pulses overload one key. Two tempo segments, 500 PPQ.
    // No external file, recorded performance or protected musical phrase.
    let mut body = vec![
        0, 255, 81, 3, 7, 161, 32, 0, 192, 0, 0, 176, 64, 127, 0, 144, 48, 90, 0, 146, 82, 75,
    ];
    for pulse in 0..18 {
        body.extend([if pulse == 0 { 0 } else { 4 }, 145, 66, 70, 8, 129, 66, 0]);
    }
    body.extend([
        0x82, 32, 130, 82, 12, 0x83, 16, 176, 64, 0, 100, 255, 81, 3, 11, 113, 176, 0xae, 112, 128,
        48, 3, 0x81, 72, 255, 47, 0,
    ]);
    let mut bytes = b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk".to_vec();
    bytes.extend((body.len() as u32).to_be_bytes());
    bytes.extend(body);
    let mut project = Project::new(&bytes).unwrap();
    let mut mix = project.mix().clone();
    mix.current.muted.insert(10002);
    mix.current.set_octave(10000, 1).unwrap();
    project.set_mix(mix).unwrap();
    project
}

fn wait(panel: &mut Panel) {
    let until = Instant::now() + Duration::from_secs(20);
    while panel.job.is_some() {
        assert!(Instant::now() < until, "sound preparation did not finish");
        panel.poll();
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert!(!panel.error, "sound preparation failed: {}", panel.status);
    assert!(!panel.matching && !panel.exporting);
    assert!(panel.player.is_none(), "analysis must not start audition");
}

fn ready() -> App {
    let mut app = super::super::modal_lifetime_test_support::app();
    let project = project();
    let layout = std::array::from_fn(|i| {
        (36..=96).contains(&i).then_some(Key {
            code: i as u8,
            shift: false,
        })
    });
    let review = majestic::prepare(&project, &layout, Tempo::AllowSlower).unwrap();
    assert_eq!(review.report.speed, 44);
    assert!(review.report.playable());
    let tick = 2000;
    assert_eq!(
        project.original().tempo_map.tick_to_frame(tick, RATE),
        Some(110_250)
    );
    assert_eq!(
        review.song.tempo_map.tick_to_frame(tick, RATE),
        Some(250_568)
    );
    app.book.project = project;
    app.sound.game = Some(Arc::new(review));
    app.sound.play_version = false;
    app.sound
        .restore(37, None, 110_250, BankSelection::Requested);
    app.sound.choose(&app.book.project, &app.bank).unwrap();
    wait(&mut app.sound);
    assert!(!app.sound.edited);
    assert_eq!(app.sound.anchor, 110_250);
    app
}

#[test]
fn source_switch_keeps_reviewed_musical_position_and_round_trip() {
    let mut app = ready();
    let bytes = app.book.project.bytes().to_vec();
    let song = app.book.project.song().clone();
    let master = (app.player.volume(), app.player.read());
    let applied = app.sound.applied;
    let output = crate::runtime::selected_route();
    eprintln!("PN_SOUND_SOURCE_SWITCH_BOUNDARY source=110250 review=250568 tick=2000");
    for _ in 0..4 {
        key(0, &mut app, 0x53).unwrap();
        wait(&mut app.sound);
        assert!(app.sound.edited);
        assert_eq!(
            app.sound.anchor, 250_568,
            "PN_SOUND_SOURCE_SWITCH_LOST_MUSICAL_CUE"
        );
        assert_eq!(app.sound.frame, app.sound.anchor);
        key(0, &mut app, 0x53).unwrap();
        wait(&mut app.sound);
        assert!(!app.sound.edited);
        assert_eq!(app.sound.anchor, 110_250, "round trip drifted");
        assert_eq!(app.sound.volume, 37);
    }
    assert_eq!(app.book.project.bytes(), bytes);
    assert_eq!(app.book.project.song(), &song);
    assert_eq!((app.player.volume(), app.player.read()), master);
    assert_eq!(app.sound.applied, applied);
    assert!(!app.sound.play_version && app.game.active.is_none());
    assert_eq!(crate::runtime::selected_route(), output);
    eprintln!(
        "PN_SOUND_SOURCE_SWITCH_AFTER switches=8 same_tick=1 drift=0 no_start=1 unchanged_document=1 unchanged_master=1"
    );
}

#[test]
fn explicit_sound_seek_replaces_the_previous_comparison_cue() {
    let mut app = ready();
    key(0, &mut app, 0x24).unwrap();
    assert_eq!(app.sound.anchor, 0);
    for _ in 0..2 {
        key(0, &mut app, 0x53).unwrap();
        wait(&mut app.sound);
        assert_eq!(app.sound.anchor, 0);
    }
    key(0, &mut app, 0x27).unwrap();
    assert_eq!(app.sound.anchor, 5 * u64::from(RATE));
    key(0, &mut app, 0x53).unwrap();
    wait(&mut app.sound);
    assert!(app.sound.anchor > 5 * u64::from(RATE));
    key(0, &mut app, 0x53).unwrap();
    wait(&mut app.sound);
    assert_eq!(app.sound.anchor, 5 * u64::from(RATE));
}
