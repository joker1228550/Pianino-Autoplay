//! Isolated comparison of existing version 3.2 TimedNotes. The adapter
//! receives no raw MIDI beat grid. Do not infer one from the unit clock.
//! See M1-13.md for the five columns of the temporary input.
use pianino_assist::majestic::{Key, Profile, analyze, projection, sustain};
use pianino_midi::{Note, parse};
use std::{env, fs};
fn main() {
    let keys = b"1!2@34$5%6^78*9(0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm";
    // Verify each saved character against its pitch in this corpus only.
    // A bare '(' is ambiguous across layouts (MIDI 49 vs 51).
    let archive: Vec<char> = "1!2\"34¤5%6&78(9)0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm"
        .chars()
        .collect();
    let mut layout = [None; 128];
    for (i, c) in keys.iter().copied().enumerate() {
        let sym = b"!@#$%^&*()".iter().position(|v| *v == c);
        let code = sym.map_or(c.to_ascii_lowercase(), |i| b"1234567890"[i]);
        layout[i + 36] = Some(Key {
            code,
            shift: sym.is_some() || c.is_ascii_uppercase(),
        });
    }
    println!(
        "fixture,attacks,alternate_symbols,initial_ok,merged,shifted,after_grouping_ok,extra_candidates,dense_slots,near_conflicts,final_late_us,tempo_candidate_percent,at_candidate_late_us"
    );
    for path in env::args().skip(1) {
        let text = fs::read_to_string(&path).unwrap();
        let mut lines = text.lines();
        // One tick is one microsecond. This synthetic origin supplies no musical grid.
        let mut aliases = 0;
        let mut song = parse(
            b"MThd\0\0\0\x06\0\0\0\x01\x03\xe8MTrk\0\0\0\x0b\0\xff\x51\x03\0\x03\xe8\0\xff\x2f\0",
        )
        .unwrap();
        song.duration_ticks = lines.next().unwrap().parse().unwrap();
        song.duration_us = song.duration_ticks;
        for (i, line) in lines.enumerate() {
            let a: Vec<u64> = line
                .split_whitespace()
                .map(|v| v.parse().unwrap())
                .collect();
            let index = a[2] as usize - 36;
            assert_eq!(archive[index] as u64, a[4]);
            aliases += usize::from(keys[index] as u64 != a[4]);
            song.notes.push(Note {
                pitch: a[2] as u8,
                velocity: a[3] as u8,
                release_velocity: 0,
                release_order: i as u32,
                track: 0,
                channel: 0,
                port: 0,
                start_us: a[0],
                end_us: a[1],
                start_tick: a[0],
                end_tick: a[1],
            });
        }
        let score = |n: &[Note]| analyze(n, &layout, 100, Profile::Preparation).unwrap();
        let raw = score(&song.notes);
        let mut group = projection::group_only(&song, &layout, 100).unwrap();
        if !score(&group.notes).fits() {
            group = projection::project(&song, &layout, 100).unwrap()
        }
        let after = score(&group.notes);
        let proposed = (2..=100u16)
            .rev()
            .find_map(|speed| {
                let check = analyze(&group.notes, &layout, speed, Profile::Preparation).unwrap();
                check.fits().then_some((speed, check.late_us))
            })
            .unwrap_or((0, 0));
        let sustain = sustain::plan(&group.notes, &layout, None, 100, None).unwrap();
        println!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{}",
            std::path::Path::new(&path)
                .file_stem()
                .unwrap()
                .to_string_lossy(),
            song.notes.len(),
            aliases,
            u8::from(raw.fits()),
            group.merged,
            group.shifted,
            u8::from(after.fits()),
            sustain.repeats.len(),
            sustain.skipped_dense,
            sustain.skipped_conflict,
            after.late_us,
            proposed.0,
            proposed.1
        );
    }
}
