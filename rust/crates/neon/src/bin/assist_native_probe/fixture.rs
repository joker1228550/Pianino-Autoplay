//! The native probe's synthetic source and explicitly decoded measurement.
//! Keeping this independent of Win32 lets the exact prepared input be checked
//! before a Windows run; these records are not a user's physical acceptance.
use pianino_assist::{
    fixed::Skill,
    game::{PianoKey, Projection},
};
use pianino_midi::{Note, Song};
use pianino_neon::keys::Mapping;
use pianino_preview::practice::{GameAttempt, Session};
use std::sync::atomic::AtomicBool;

// Same conservative synthetic measurement used by the game session tests.
// Skill::default() is deliberately unmeasured and must remain inadmissible.
const MEASUREMENT: &[u8] = br#"{
    "Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm",
    "TestedUtc":"2026-12-26T01:00:00.0000000Z","NotesPerSecond":3,
    "RepeatGapMs":200,"MaxTravel":8,"ChordKeys":1,
    "TimingOffsetMs":0,"TimingSpreadMs":1,"Correct":12,
    "Total":12,"Wrong":0,"VerifiedChords":[]
}"#;

fn source() -> Song {
    let mut song =
        pianino_midi::parse(b"MThd\0\0\0\x06\0\0\0\x01\x01\xf4MTrk\0\0\0\x04\0\xff\x2f\0").unwrap();
    for (ms, pitch, duration) in [(0, 60, 100), (1600, 62, 400)] {
        song.notes.push(Note {
            pitch,
            velocity: 80,
            release_velocity: 0,
            attack_order: song.notes.len() as u32,
            attack_event_order: 2 * song.notes.len() as u32,
            release_order: 0,
            release_event_order: 2 * song.notes.len() as u32 + 1,
            channel: 0,
            track: 0,
            port: 0,
            start_tick: ms,
            end_tick: ms + duration,
            start_us: ms * 1000,
            end_us: (ms + duration) * 1000,
        });
        song.duration_ticks = song.duration_ticks.max(ms + duration);
    }
    song.duration_us = song.duration_ticks * 1000;
    song
}

pub(super) fn attempt(fixed: bool) -> Result<GameAttempt, String> {
    let song = source();
    let skill = Skill::decode(MEASUREMENT).map_err(str::to_owned)?;
    let session = Session::with_skill(
        &song,
        "expert",
        100,
        &skill,
        &Mapping::Virtual.record_keys(),
    )
    .map_err(str::to_owned)?;
    // LocalPlan uses white-key ordinals. ASCII legends identify the measured
    // layout but must not become indices into its physical projection.
    let mut keys = [None; 128];
    for (position, &key) in b"1234567890QWERTYUIOPASDFGHJKLZXCVBNM".iter().enumerate() {
        keys[position] = PianoKey::from_legacy_vk(key);
    }
    let projection = Projection::new(keys).map_err(|e| format!("{e:?}"))?;
    let stop = AtomicBool::new(false);
    let attempt = if fixed {
        GameAttempt::prepare_fixed(session, &projection, 0, 300, &stop)
    } else {
        GameAttempt::prepare(session, &projection, 0, 300, &stop)
    }
    .map_err(|e| format!("{e:?}"))?;
    let ownership: Vec<_> = attempt
        .prepared()
        .phrases()
        .iter()
        .flat_map(|phrase| {
            phrase
                .variant(pianino_assist::Level::Expert)
                .expect("prepared selected game tier")
                .owners()
                .iter()
                .copied()
        })
        .collect();
    if attempt.total() != 1
        || ownership != [pianino_assist::Owner::Human, pianino_assist::Owner::Piano]
    {
        return Err("native fixture requires exactly one human and one automatic attack".into());
    }
    Ok(attempt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_assist::{Level, game::Action};

    #[test]
    fn native_fixture_keeps_human_attack_and_automatic_physical_hold_in_both_modes() {
        for fixed in [false, true] {
            let attempt = attempt(fixed).unwrap();
            let edges: Vec<_> = attempt
                .prepared()
                .phrases()
                .iter()
                .flat_map(|phrase| phrase.variant(Level::Expert).unwrap().edges())
                .map(|edge| (edge.at_us(), edge.key().scan_code().code(), edge.action()))
                .collect();
            assert_eq!(
                edges,
                [
                    (1_600_000, 0x15, Action::Down),
                    (2_000_000, 0x15, Action::Up)
                ],
                "fixed={fixed}"
            );
            assert_eq!(
                attempt.origin_frame(),
                u64::from(pianino_preview::RATE) * 300 / 1000
            );
        }
    }
}
