//! Compare to MusicWorkspaceService.DescribeTracks and RecommendTracks.
use pianino_midi::legacy::Event;
use std::collections::BTreeMap;

pub fn track(e: &Event) -> i32 {
    if e.track_index >= 0 {
        e.track_index
    } else {
        10_000 + i32::from(e.status & 15)
    }
}
#[derive(Debug)]
pub struct Voice {
    pub id: i32,
    pub count: usize,
    pub min: u8,
    pub max: u8,
    pub program: i16,
    pub drums: bool,
}
pub fn describe(events: &[Event]) -> Vec<Voice> {
    let mut programs = [-1; 16];
    let mut voices = BTreeMap::new();
    for e in events {
        let channel = usize::from(e.status & 15);
        if e.status >> 4 == 12 {
            programs[channel] = i16::from(e.data1);
        }
        if e.status >> 4 != 9 || e.data2 == 0 {
            continue;
        }
        let id = track(e);
        let v = voices.entry(id).or_insert_with(|| Voice {
            id,
            count: 0,
            min: 127,
            max: 0,
            program: programs[channel],
            drums: true,
        });
        v.count += 1;
        v.min = v.min.min(e.data1);
        v.max = v.max.max(e.data1);
        v.drums &= channel == 9;
    }
    voices.into_values().collect()
}

pub fn recommend(voices: &[Voice]) -> Vec<i32> {
    let mut pool = voices.iter().filter(|v| !v.drums).collect::<Vec<_>>();
    pool.sort_unstable_by_key(|v| v.id);
    if pool.len() <= 2 {
        return pool.iter().map(|v| v.id).collect();
    }
    let piano = |v: &&Voice| (0..=7).contains(&v.program);
    if pool.iter().any(piano) {
        pool.retain(piano);
    }
    let lead = pool
        .iter()
        .max_by_key(|v| (u16::from(v.min) + u16::from(v.max), v.count, -v.id))
        .unwrap();
    let mut result = vec![lead.id];
    if let Some(bass) = pool
        .iter()
        .filter(|v| v.min < lead.min)
        .max_by_key(|v| (v.count, -v.id))
    {
        result.push(bass.id);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(track_index: i32, status: u8, data1: u8, data2: u8) -> Event {
        Event {
            time_ms: 0.,
            track_index,
            status,
            data1,
            data2,
        }
    }
    #[test]
    fn first_program_per_voice_uses_the_channel_and_mixed_drums_stay_available() {
        let rows = describe(&[
            e(8, 0xc2, 7, 0),
            e(9, 0x92, 45, 80),
            e(8, 0xc2, 18, 0),
            e(9, 0x92, 60, 90),
            e(4, 0x99, 48, 90),
            e(4, 0x91, 69, 90),
            e(-1, 0x99, 36, 72),
            e(44, 0x91, 69, 0),
        ]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].program, 7);
        assert!(rows[2].drums);
        assert_eq!(rows[2].id, 10009);
        assert_eq!(recommend(&rows), [4, 9]);
    }
    #[test]
    fn ties_prefer_low_id_and_bass_needs_a_lower_minimum() {
        let mut events = vec![e(2, 0x90, 36, 80), e(1, 0x90, 72, 80), e(0, 0x90, 84, 80)];
        assert_eq!(recommend(&describe(&events)), [0, 1]);
        events.insert(0, e(5, 0xc4, 7, 0));
        events.push(e(-1, 0x94, 30, 91));
        assert_eq!(recommend(&describe(&events)), [10004]);
        let tied = [e(6, 0x90, 60, 80), e(5, 0x90, 60, 80), e(4, 0x90, 60, 80)];
        assert_eq!(recommend(&describe(&tied)), [4]);
        assert!(recommend(&describe(&[e(-1, 0x99, 42, 75)])).is_empty());
    }
}
