//! Standalone fixture reader for the executable legacy keyboard-plan oracle.
//! It only prepares immutable plans. It has no playback or OS-input adapter.
use pianino_assist::{
    Fingering, GameFixedPlan, GameIssue, GameReport, Level, LocalPlan, Owner, PartNote,
    PartProfile, majestic::Key,
};
use std::{fmt::Write, fs};

fn virtual_key(scan: u8) -> u8 {
    match scan {
        2..=11 => b"1234567890"[usize::from(scan - 2)],
        16..=25 => b"QWERTYUIOP"[usize::from(scan - 16)],
        30..=38 => b"ASDFGHJKL"[usize::from(scan - 30)],
        44..=50 => b"ZXCVBNM"[usize::from(scan - 44)],
        0x2a => 0xa0,
        _ => panic!("fixture contains a non-piano scan code"),
    }
}

fn report(out: &mut String, name: &str, ready: bool, value: GameReport, edges: usize) {
    writeln!(
        out,
        "CASE {name} {} {} {} {} {} {} {} {} {edges}",
        u8::from(ready),
        value.human,
        value.program,
        value.unsupported,
        value.short_holds,
        value.key_conflicts,
        value.shift_conflicts,
        u8::from(value.too_large)
    )
    .unwrap();
}

fn main() {
    let path = std::env::args().nth(1).expect("fixture path");
    let text = fs::read_to_string(path).expect("read original technical fixtures");
    let mut rows = text.lines();
    let mut out = String::new();
    while let Some(header) = rows.next() {
        let words: Vec<_> = header.split_whitespace().collect();
        assert_eq!(words.len(), 4, "fixture header shape");
        assert_eq!(words[0], "INPUT");
        let name = words[1];
        let offset: f64 = words[2].parse().expect("offset");
        let count: usize = words[3].parse().expect("note count");
        assert!((1..=16).contains(&count));
        let mut mapping = [None; 128];
        let mut source = Vec::with_capacity(count);
        let mut expected = Vec::with_capacity(count);
        for _ in 0..count {
            let fields: Vec<_> = rows
                .next()
                .expect("fixture note")
                .split_whitespace()
                .collect();
            assert_eq!(fields.len(), 8, "fixture note shape");
            let id: u64 = fields[0].parse().unwrap();
            let pitch: u8 = fields[1].parse().unwrap();
            let scan: u8 = fields[2].parse().unwrap();
            let shift = match fields[3] {
                "0" => false,
                "1" => true,
                _ => panic!("shift"),
            };
            let ordinal: u8 = fields[4].parse().unwrap();
            let start_us: u64 = fields[5].parse().unwrap();
            let end_us: u64 = fields[6].parse().unwrap();
            let owner = match fields[7] {
                "H" => Owner::Human,
                "P" => Owner::Piano,
                _ => panic!("owner"),
            };
            let physical = Key { code: scan, shift };
            let slot = &mut mapping[usize::from(pitch)];
            assert!(
                slot.is_none() || *slot == Some(physical),
                "fixture remapped a pitch"
            );
            *slot = Some(physical);
            virtual_key(scan);
            source.push(PartNote {
                id,
                pitch,
                start_us,
                end_us,
                input: (owner == Owner::Human).then_some(Fingering {
                    key: ordinal,
                    shift,
                }),
                melody: owner == Owner::Human,
                piano_supported: true,
            });
            expected.push((id, owner));
        }
        // LocalPlan takes time-ordered attacks. The independent legacy gate
        // also receives deliberately reversed rows in the order fixture.
        source.sort_by_key(|note| (note.start_us, note.id));
        let original = source.clone();
        let profile = PartProfile {
            notes_per_second: 30.0,
            held_keys: 10,
            repeat_ms: 15.0,
            lowest: 0,
            highest: 127,
            travel_us: 0,
            shift_us: 0,
            chords: vec![u128::MAX],
        };
        let local = LocalPlan::prepare(&source, &profile, 100, Some(Level::Expert))
            .expect("explicit accepted fixture assignment");
        let intended: Vec<_> = source
            .iter()
            .map(|note| expected.iter().find(|(id, _)| *id == note.id).unwrap().1)
            .collect();
        assert_eq!(
            local.fixed(Level::Expert),
            intended,
            "fixture allocation changed: {name}"
        );
        assert_eq!(
            local.notes(),
            original,
            "preflight changed original note times: {name}"
        );
        match GameFixedPlan::from_local(&local, Level::Expert, &mapping, offset) {
            Ok(plan) => {
                report(
                    &mut out,
                    name,
                    true,
                    plan.part().report(),
                    plan.part().edges().len(),
                );
                for edge in plan.part().edges() {
                    writeln!(
                        out,
                        "EDGE {name} {} {} {} {} {}",
                        edge.at_us,
                        virtual_key(edge.code),
                        u8::from(edge.down),
                        u8::from(edge.note_id.is_none()),
                        edge.note_id.unwrap_or(0)
                    )
                    .unwrap();
                }
                assert_eq!(
                    plan.source().notes(),
                    original,
                    "frozen source changed: {name}"
                );
                assert_eq!(
                    plan.source().mapping(),
                    &mapping,
                    "frozen layout changed: {name}"
                );
            }
            Err(error) if error.issue == GameIssue::InvalidOffset => {
                writeln!(out, "INVALID {name} invalid-offset").unwrap();
            }
            Err(error) => {
                assert!(
                    matches!(
                        error.issue,
                        GameIssue::KeyboardConflict | GameIssue::MissingPart
                    ),
                    "unexpected fixture failure {name}: {error:?}"
                );
                report(&mut out, name, false, error.report, 0);
            }
        }
        assert_eq!(source, original, "source changed: {name}");
    }
    print!("{out}");
}
