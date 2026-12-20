use super::*;
use crate::{parse, project_file::sha256};
use std::{fmt::Write, fs};

const SOURCE: &[u8] = include_bytes!("../../../../fixtures/neon-etude.mid");

#[test]
fn t29_same_name_one_channel_pedal_disconnect_and_restore() {
    let ports = [("Клавиши", 7), ("Клавиши", 42)];
    let hash = sha256(SOURCE);
    assert_eq!(ports[0].0, ports[1].0);
    let port = ports[1].1;
    let mut t = Take::start(hash, port, 1 << 2).unwrap();
    assert!(!t.push(ports[0].1, 0, [0x92, 60, 127]).unwrap());
    assert!(!t.push(port, 0, [0x93, 60, 127]).unwrap());
    assert!(!t.push(port, 0, [0x82, 60, 17]).unwrap());
    assert!(t.smf().is_err());
    let input = [
        (4410, [0x92, 60, 84]),
        (4410, [0x92, 64, 60]),
        (4410, [0x92, 67, 100]),
        (8820, [0xb2, 64, 63]),
        (8820, [0x82, 64, 25]),
        (8820, [0xb2, 64, 64]),
        (8820, [0x92, 60, 0]),
        (13230, [0x92, 60, 97]),
        (17640, [0x82, 60, 31]),
    ];
    for (i, (frame, data)) in input.into_iter().enumerate() {
        assert!(t.push(port, frame, data).unwrap());
        if i == 4 {
            assert!(!t.pedal() && !t.sounding(64));
        }
        if i == 6 {
            assert!(t.pedal() && !t.held(60) && t.sounding(60));
        }
    }
    assert_eq!(t.attacks(), 4);
    assert!(t.held(67) && t.pedal() && !t.held(60) && t.sounding(60));
    t.finish(22050, true);
    t.finish(99999, false);
    for token in [7, 42, 43] {
        assert!(!t.push(token, 44100, [0x92, 72, 92]).unwrap());
    }
    assert!(!t.recording() && t.interrupted() && !t.pedal());
    assert!((0..128).all(|k| !t.sounding(k) && !t.held(k)));
    let events = t.events();
    assert_eq!(events.len(), input.len() + 2);
    for (e, (frame, data)) in events.iter().zip(input) {
        assert_eq!((e.frame, e.data, e.synthetic), (frame, data, false));
    }
    assert_eq!(events[9].data, [0x82, 67, 0]);
    assert_eq!(events[10].data, [0xb2, 64, 0]);
    assert!(events[9..].iter().all(|e| e.synthetic && e.frame == 22050));

    let dir = std::env::temp_dir().join(format!("pianino-t29-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let original = dir.join("Пьеса.mid");
    fs::write(&original, SOURCE).unwrap();
    assert!(t.save(&original).is_err());
    let path = dir.join("Неполный дубль.mid");
    t.save(&path).unwrap();
    assert!(t.save(&path).is_err());
    let bytes = fs::read(&path).unwrap();
    let unchanged = fs::read(&original).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    assert_eq!(sha256(&unchanged), hash);
    let restored = Take::decode(&bytes, hash).unwrap();
    assert!(!restored.recording() && restored.interrupted());
    assert_eq!(restored.events(), events);
    assert_eq!(restored.smf().unwrap(), bytes);

    let raw = parse(&bytes).unwrap();
    // The local take already folds pedal into note lengths when enabled.
    // Reapplying the archived CC64 here would defeat the off switch.
    let mut expected = raw.clone();
    assert_eq!(
        raw.controls()
            .iter()
            .map(|c| (c.tick, c.channel, c.prior_releases, c.message))
            .collect::<Vec<_>>(),
        [
            (8820, 2, 0, crate::ControlMessage::Change(64, 63)),
            (8820, 2, 1, crate::ControlMessage::Change(64, 64)),
            (22050, 2, 4, crate::ControlMessage::Change(64, 0))
        ]
    );
    // The piano projection removes those CC events from its own stream.
    // Retained note ordinals must close exactly the three removed positions,
    // while every musical field and the archived take remain unchanged.
    assert_eq!(
        raw.controls()
            .iter()
            .map(|c| c.event_order)
            .collect::<Vec<_>>(),
        [4, 6, 11]
    );
    for note in &mut expected.notes {
        note.attack_event_order -= raw
            .controls()
            .iter()
            .filter(|c| c.event_order < note.attack_event_order)
            .count() as u32;
        note.release_event_order -= raw
            .controls()
            .iter()
            .filter(|c| c.event_order < note.release_event_order)
            .count() as u32;
    }
    expected.tempo_map.controls = Default::default();
    assert_eq!(expected, restored.song(true, false).unwrap());
    assert_eq!(raw.duration_us, 500_000);
    assert_eq!(raw.notes.len(), 4);
    assert!(raw.notes.iter().all(|n| n.channel == 2));
    let no_pedal = raw.notes.iter().map(|n| n.end_tick).collect::<Vec<_>>();
    assert_eq!(no_pedal, [8820, 8820, 22050, 17640]);
    let piano = restored.song(true, true).unwrap();
    assert!(piano.controls().is_empty());
    let render = piano
        .notes
        .iter()
        .map(|n| (n.pitch, n.velocity, n.release_velocity, n.end_tick))
        .collect::<Vec<_>>();
    assert_eq!(
        render,
        [
            (60, 84, 0, 22050),
            (64, 60, 25, 8820),
            (67, 100, 0, 22050),
            (60, 97, 31, 22050)
        ]
    );
    assert!(
        restored
            .song(false, true)
            .unwrap()
            .notes
            .iter()
            .all(|n| n.velocity == 96)
    );
    assert_eq!(restored.smf().unwrap(), bytes);

    if let Some(output) = std::env::var_os("PIANINO_TAKE_REPORT") {
        let mut report =
            String::from("port,frame,status,key_or_cc,value,synthetic,interrupted,source_sha256\n");
        let hash = hash.map(|b| format!("{b:02x}")).concat();
        for e in restored.events() {
            let [status, k, v] = e.data;
            writeln!(
                report,
                "{port},{},{status:02X},{k},{v},{},{},{hash}",
                e.frame,
                e.synthetic,
                restored.interrupted()
            )
            .unwrap();
        }
        fs::write(output, report).unwrap();
    }
    if let Some(output) = std::env::var_os("PIANINO_TAKE_MIDI") {
        fs::write(output, bytes).unwrap();
    }
}

#[test]
fn overlapping_keys_fifo_and_pedal_are_channel_local() {
    let mut t = Take::start([0; 32], 0, u16::MAX).unwrap();
    for (frame, data) in [
        (0, [0x99, 127, 1]),
        (0, [0x9f, 127, 64]),
        (0, [0x9f, 127, 127]),
        (1, [0xbf, 64, 127]),
        (2, [0x8f, 127, 37]),
        (2, [0x89, 127, 17]),
    ] {
        assert!(t.push(0, frame, data).unwrap());
    }
    assert!(t.held(127));
    assert!(t.push(0, 3, [0xbf, 64, 63]).unwrap());
    assert!(t.held(127) && !t.pedal());
    t.push(0, 4, [0x8f, 127, 38]).unwrap();
    assert!(!t.sounding(127));
    t.finish(5, false);
    let notes = t.song(true, true).unwrap().notes;
    assert_eq!(notes[0].channel, 0);
    let ends = notes
        .iter()
        .map(|n| (n.end_tick, n.release_velocity))
        .collect::<Vec<_>>();
    assert_eq!(ends, [(2, 17), (3, 37), (4, 38)]);
    assert_eq!(parse(&t.smf().unwrap()).unwrap().notes[0].channel, 9);
}

#[test]
fn invalid_input_and_clock_regression_seal_only_the_accepted_prefix() {
    assert!(Take::start([0; 32], 1, 0).is_err());
    let mut t = Take::start([0; 32], 1, 1).unwrap();
    for data in [
        [0xf0, 0, 0],
        [0x90, 255, 1],
        [0x90, 0, 128],
        [0xb0, 7, 127],
        [0x80, 0, 2],
    ] {
        assert!(!t.push(1, 20, data).unwrap());
    }
    assert!(t.push(1, 10, [0x90, 0, 17]).unwrap());
    assert!(!t.push(2, 0, [0x90, 1, 127]).unwrap());
    assert!(t.push(1, 9, [0x80, 0, 1]).is_err());
    assert!(t.interrupted() && !t.held(0) && !t.sounding(255));
    assert_eq!(t.events().len(), 2);
    let preview = t.song(true, true).unwrap();
    assert_eq!(preview.notes[0].end_tick, 11);
    assert_eq!(preview.duration_ticks, 11);
    assert_eq!(parse(&t.smf().unwrap()).unwrap().notes[0].end_tick, 10);
}

#[test]
fn long_gaps_are_lossless_and_foreign_or_damaged_files_are_rejected() {
    let mut t = Take::start([3; 32], u64::MAX, 1).unwrap();
    let at = MAX_FRAME - 1;
    t.push(u64::MAX, at, [0x90, 1, 1]).unwrap();
    assert!(t.push(u64::MAX, MAX_FRAME, [0x90, 2, 1]).is_err());
    assert!(t.interrupted());
    let bytes = t.smf().unwrap();
    let s = parse(&bytes).unwrap();
    assert_eq!(
        s.tempo_map.tick_to_frame(s.notes[0].start_tick, 44100),
        Some(at)
    );
    assert_eq!(s.duration_us, 14_400_000_000);
    assert_eq!(Take::decode(&bytes, [3; 32]).unwrap().events(), t.events());
    assert!(Take::decode(&bytes, [2; 32]).is_err());
    for i in 0..bytes.len() {
        assert!(Take::decode(&bytes[..i], [3; 32]).is_err());
        let mut invalid = bytes.clone();
        invalid[i] ^= 1;
        assert!(Take::decode(&invalid, [3; 32]).is_err());
    }
}

#[test]
fn maximum_note_and_input_limits_reserve_space_for_cleanup() {
    let mut t = Take::start([0; 32], 0, 1).unwrap();
    for _ in 0..MAX_NOTES {
        assert!(t.push(0, 0, [0x90, 60, 2]).unwrap());
    }
    assert!(t.push(0, 1, [0x90, 60, 2]).is_err());
    assert!(t.interrupted() && !t.held(60));
    assert_eq!(t.events().len(), MAX_NOTES * 2);
    let mut t = Take::start([1; 32], 0, 1).unwrap();
    for _ in 0..MAX_INPUT {
        assert!(t.push(0, 0, [0xb0, 64, 64]).unwrap());
    }
    assert!(t.push(0, 1, [0xb0, 64, 64]).is_err());
    assert!(t.interrupted() && !t.pedal());
    assert_eq!(t.events().len(), MAX_INPUT + 1);
}
