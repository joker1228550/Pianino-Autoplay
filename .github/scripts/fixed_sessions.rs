//! Replay identical chart assignments and physical events through the Rust core.
use pianino_assist::fixed::{Assignment, Record, Session, identity};
use pianino_assist::{Attack, Grade, Rhythm};
use std::collections::HashMap;

fn main() {
    let input = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let mut rows = input
        .lines()
        .map(|x| x.split_whitespace().collect::<Vec<_>>());
    let mut prior = HashMap::<String, Record>::new();
    while let Some(h) = rows.next() {
        let level = h[0].parse().unwrap();
        let offset = h[1].parse().unwrap();
        let mode = match h[2] {
            "fixed" => Session::CompletedFixedLocal,
            "stopped" => Session::Stopped,
            "incomplete" => Session::Incomplete,
            "adaptive" => Session::Adaptive,
            "untimed" => Session::Untimed,
            _ => panic!(),
        };
        let mut notes = vec![];
        let mut attacks = vec![];
        for _ in 0..h[3].parse::<usize>().unwrap() {
            let row = rows.next().unwrap();
            let pitch: i32 = row[1].parse().unwrap();
            let note = Assignment {
                id: row[0].parse().unwrap(),
                pitch,
                key: pitch + 1,
                modifier: 0,
                key_position: -1,
                start_ms: row[2].parse().unwrap(),
                duration_ms: 37.5,
                owner: row[3].parse().unwrap(),
                auto_supported: true,
            };
            if note.owner == 0 {
                attacks.push(Attack {
                    id: note.id.try_into().unwrap(),
                    pitch: pitch.try_into().unwrap(),
                    time_ms: note.start_ms,
                });
            }
            notes.push(note);
        }
        let chart = identity(&notes, level, offset).unwrap();
        let mut player = Rhythm::new(attacks, offset).unwrap();
        let mut hits = String::new();
        for id in 1..=h[4].parse::<u64>().unwrap() {
            let r = rows.next().unwrap();
            player.set_paused(r[2] == "paused");
            let edge = !matches!(r[2], "repeat" | "injected");
            let result = player
                .observe(id, r[0].parse().unwrap(), r[1].parse().unwrap(), edge)
                .unwrap();
            hits.push(match result.map(|x| x.grade) {
                Some(Grade::Perfect) => 'P',
                Some(Grade::Great) => 'G',
                Some(Grade::Good) => 'O',
                Some(Grade::Wrong) => 'W',
                Some(Grade::Miss) => panic!(),
                None => 'I',
            });
        }
        let p = player.finish().unwrap();
        let r = p.results;
        let verdict = if let Some(record) = chart.record(mode, p) {
            let improves = prior
                .get(&chart.hash)
                .is_none_or(|old| record.improves(old).unwrap());
            if improves {
                prior.insert(chart.hash.clone(), record);
            }
            let label = if improves { "better" } else { "kept" };
            format!("{label}-{:?}", r.rank().unwrap())
        } else {
            String::from("excluded")
        };
        println!(
            "{} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            chart.hash,
            chart.user_notes,
            chart.program_notes,
            chart.expected_attacks,
            hits,
            p.points,
            p.combo,
            p.best_combo,
            r.perfect,
            r.great,
            r.good,
            r.miss,
            r.wrong,
            verdict
        );
    }
}
