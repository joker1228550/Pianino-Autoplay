use pianino_assist::majestic::{self, Key, Layout, Profile};
use pianino_midi::{Note, legacy::ExecutionProfile};
use std::io::BufRead;
fn main() {
    let layout: Layout = std::array::from_fn(|pitch| {
        let shift = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
        Some(Key {
            code: pitch as u8 - u8::from(shift),
            shift,
        })
    });
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let mut parts = line.split(' ');
        let case = parts.next().unwrap();
        let p = ExecutionProfile {
            minimum_hold_ms: parts.next().unwrap().parse().unwrap(),
            minimum_key_gap_ms: parts.next().unwrap().parse().unwrap(),
            minimum_modifier_lead_ms: parts.next().unwrap().parse().unwrap(),
            maximum_chord_keys: parts.next().unwrap().parse().unwrap(),
            minimum_burst_gap_ms: parts.next().unwrap().parse().unwrap(),
            measured_timer_p99_ms: parts.next().unwrap().parse().unwrap(),
            measured_timer_max_ms: 100.,
            ..ExecutionProfile::default()
        };
        let notes = parts
            .map(|part| {
                let mut cols = part.split(',').map(|s| s.parse::<u64>().unwrap());
                let start = cols.next().unwrap();
                let length = cols.next().unwrap();
                let pitch = cols.next().unwrap() as u8;
                Note {
                    start_tick: start,
                    end_tick: start + length,
                    start_us: start,
                    end_us: start + length,
                    pitch,
                    velocity: 80,
                    release_order: 0,
                    release_velocity: 0,
                    channel: 0,
                    track: 0,
                    port: 0,
                }
            })
            .collect::<Vec<_>>();
        for (i, m) in [Profile::Preparation, Profile::Reliable]
            .into_iter()
            .enumerate()
        {
            let t = majestic::analyze_with_profile(&notes, &layout, 100, m, Some(&p)).unwrap();
            println!(
                "{case} {i} {} {} {} {} {} {} {}",
                t.hold_ms,
                t.late_us,
                t.dispatch_us,
                t.fits(),
                t.conflicts,
                t.peak_index,
                notes[t.peak_index].start_us
            );
        }
    }
}
