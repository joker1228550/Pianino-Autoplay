//! Independent SMF fixtures for the current measured policy.
use pianino_assist::majestic::{
    Key, Layout, Profile, Tempo, TimingChoice, prepare, prepare_measured_with_timing,
};
use pianino_midi::{Project, parse};

fn layout() -> Layout {
    std::array::from_fn(|i| {
        (36..=96).contains(&i).then_some(Key {
            code: i as u8,
            shift: false,
        })
    })
}

fn fixture(notes: &[(u32, u32, u8)], end: u32) -> Vec<u8> {
    let mut events = Vec::new();
    for &(start, stop, pitch) in notes {
        events.push((start, [0x90, pitch, 90]));
        events.push((stop, [0x80, pitch, 0]));
    }
    events.sort_unstable();
    events.push((end, [255, 47, 0]));
    let mut body = Vec::new();
    let mut last = 0;
    for (at, event) in events {
        let delta = at - last;
        for shift in [21, 14, 7] {
            if delta >> shift > 0 {
                body.push(((delta >> shift) as u8 & 127) | 128);
            }
        }
        body.push(delta as u8 & 127);
        body.extend(event);
        last = at;
    }
    let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk".to_vec();
    midi.extend((body.len() as u32).to_be_bytes());
    midi.extend(body);
    midi
}

fn measured(p: &Project) -> pianino_assist::majestic::Review {
    prepare_measured_with_timing(
        p,
        &layout(),
        Tempo::Keep,
        Profile::Preparation,
        None,
        TimingChoice::Automatic,
    )
    .unwrap()
}

#[test]
fn measured_two_second_boundary_round_trips_without_changing_the_source() {
    for (end, expected) in [(1999, 0), (2000, 0), (3999, 0), (4000, 1), (5999, 1), (6000, 2), (8000, 3)] {
        let bytes = fixture(&[(0, end, 60)], end);
        let p = Project::new(&bytes).unwrap();
        let r = measured(&p);
        assert_eq!(r.report.added, expected, "{end}");
        assert_eq!(r.report.speed, 100);
        assert!(r.report.playable());
        assert_eq!(r.song.duration_us, u64::from(end) * 1000);
        assert_eq!(r.generated.iter().filter(|x| **x).count(), expected);
        for (index, n) in r.song.notes.iter().enumerate() {
            assert_eq!(n.start_us, index as u64 * 2_000_000);
        }
        assert_eq!(p.bytes(), bytes);
        assert!(p.edits().is_empty());
        assert_eq!(parse(r.midi().unwrap()).unwrap(), r.song);
        let reopened = Project::new(r.midi().unwrap()).unwrap();
        let again = measured(&reopened);
        assert_eq!(again.report.restored, expected);
        assert_eq!(again.midi().unwrap(), r.midi().unwrap());
        let model = r.report.sound_model.unwrap();
        if end == 4000 || end == 6000 || end == 8000 {
            assert_eq!((model.long_segments, model.short_segments, model.uncovered_us, model.excess_us), (0, 0, 0, 0));
        }
        if end == 3999 {
            assert_eq!(model.uncovered_us, 1_999_000);
        }
        if end == 1999 {
            assert_eq!(model.excess_us, 1000);
        }
        let old = prepare(&p, &layout(), Tempo::Keep).unwrap();
        assert!(old.report.sound_model.is_none());
        if end == 4000 {
            assert_eq!(old.report.added, 0);
        }
    }
}

#[test]
fn measured_policy_preserves_fast_authored_repeats_and_full_chord_safety() {
    let source = fixture(&[(0, 200, 60), (300, 400, 60), (800, 900, 60), (0, 4000, 64), (0, 3999, 67)], 4000);
    let p = Project::new(&source).unwrap();
    let r = measured(&p);
    assert!(r.report.playable());
    assert_eq!(r.report.added, 0);
    assert_eq!(r.song.notes.len(), 5);
    assert_eq!(r.report.sound_model.unwrap().close_authored_attacks, 2);
    for (before, after) in p.song().notes.iter().zip(&r.song.notes) {
        assert_eq!((before.start_us, before.end_us, before.pitch), (after.start_us, after.end_us, after.pitch));
    }
    assert_eq!(p.bytes(), source);
}
