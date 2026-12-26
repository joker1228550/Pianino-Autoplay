//! The finite visual test from PerformanceTimeline3187 and CalibrationRun3187.
//! Only physical positions in the focused Virtual Piano view are observed.
#[cfg_attr(not(windows), allow(dead_code))]
pub mod surface;
use crate::keys::Mapping;
use pianino_assist::fixed::Skill;
use std::fs;
use std::io::Write;
use std::path::Path;

pub const COUNT: usize = 72;
const CHORDS: [&[i32]; 4] = [&[12, 14], &[13, 16], &[12, 14, 16], &[15, 17, 19]];
const RATES: [u8; 4] = [2, 4, 6, 8];

pub struct Target {
    pub key: u8,
    pub pitch: u8,
    pub shift: bool,
    pos: i32,
    attack: Option<f64>,
}

pub struct Group {
    pub time: f64,
    pub window: f64,
    pub rate: u8,
    pub notes: Vec<Target>,
    error: Option<f64>,
}

pub struct Run {
    pub groups: Vec<Group>,
    held: [Option<u8>; 128],
    last: f64,
    pub wrong: u16,
    pub end: f64,
}

pub struct ResultCard {
    pub rate: u8,
    pub gap: f64,
    pub travel: i32,
    pub width: usize,
    pub offset: f64,
    pub spread: f64,
    pub correct: usize,
    pub wrong: u16,
    pub chords: Vec<String>,
}

fn median(data: &mut [f64]) -> f64 {
    data.sort_by(f64::total_cmp);
    (data[(data.len() - 1) / 2] + data[data.len() / 2]) / 2.
}

impl Run {
    pub fn new() -> Self {
        let keys = Mapping::Virtual.record_keys();
        let mut groups = Vec::with_capacity(COUNT);
        let mut time = 900.;
        let mut add = |time, rate, positions: &[i32], shift, window| {
            let notes = positions
                .iter()
                .map(|&pos| {
                    let (pitch, key) = keys
                        .iter()
                        .enumerate()
                        .find_map(|(pitch, entry)| {
                            let (key, modifier, index) = (*entry)?;
                            (pos == index && (modifier == 1) == shift)
                                .then_some((pitch as u8, key as u8))
                        })
                        .expect("fixed Virtual Piano exercise");
                    Target {
                        key,
                        pitch,
                        shift,
                        pos,
                        attack: None,
                    }
                })
                .collect();
            groups.push(Group {
                time,
                window,
                rate,
                notes,
                error: None,
            });
        };
        for rate in RATES {
            let interval = 1000. / f64::from(rate);
            for (i, pos) in [
                12, 13, 13, 15, 12, 17, 17, 14, 16, 19, 12, 12, 18, 14, 20, 13,
            ]
            .into_iter()
            .enumerate()
            {
                let shift = matches!(i, 6 | 11);
                add(
                    time,
                    rate,
                    &[if shift { 10 } else { pos }],
                    shift,
                    (interval * 0.46).min(180.),
                );
                time += interval;
            }
            time += 1100.;
        }
        for chord in CHORDS {
            for _ in 0..2 {
                add(time, 0, chord, false, 150.);
                time += 800.;
            }
        }
        let end = groups[COUNT - 1].time + 400.;
        Self {
            groups,
            held: [None; 128],
            last: f64::MIN,
            wrong: 0,
            end,
        }
    }

    pub fn correct(&self) -> usize {
        self.groups.iter().filter(|g| g.error.is_some()).count()
    }

    pub fn upcoming(&self, time: f64) -> impl Iterator<Item = &Group> {
        self.groups
            .iter()
            .filter(move |g| g.error.is_none() && g.time + g.window >= time)
            .take(5)
    }

    pub fn observe(&mut self, key: u8, pitch: u8, down: bool, time: f64) {
        if !time.is_finite() || time < self.last || key == 0 || key >= 128 {
            return;
        }
        self.last = time;
        let slot = &mut self.held[usize::from(key)];
        if !down {
            *slot = None;
            return;
        }
        if slot.is_some() {
            return;
        }
        *slot = Some(pitch);
        if !(0.0..=self.end).contains(&time) {
            return;
        }
        let candidate = self
            .groups
            .iter_mut()
            .filter(|g| {
                g.error.is_none()
                    && (time - g.time).abs() <= g.window
                    && g.notes.iter().any(|n| n.key == key && n.pitch == pitch)
            })
            .min_by(|a, b| (time - a.time).abs().total_cmp(&(time - b.time).abs()));
        let Some(group) = candidate else {
            self.wrong = (self.wrong + 1).min(10000);
            return;
        };
        for note in &mut group.notes {
            if note.key == key {
                note.attack = Some(time);
            }
        }
        let mut first = time;
        let mut sum = 0.;
        for note in &group.notes {
            let Some(attack) = note.attack else { return };
            if self.held[usize::from(note.key)] != Some(note.pitch) {
                return;
            }
            first = first.min(attack);
            sum += attack;
        }
        let count = group.notes.len();
        if count > 1 && (self.held.iter().flatten().count() != count || time - first > 90.) {
            return;
        }
        group.error = Some(sum / count as f64 - group.time);
    }

    // Consumes the run. Discarding it abandons all pending notes and held keys.
    pub fn finish(self) -> Result<ResultCard, &'static str> {
        let mut warm: Vec<_> = self.groups[..16].iter().filter_map(|g| g.error).collect();
        if warm.len() < 12 {
            return Err("В первой серии нужно попасть хотя бы в 12 из 16 нот.");
        }
        let offset = median(&mut warm);
        for value in &mut warm {
            *value = (*value - offset).abs();
        }
        let spread = median(&mut warm);
        if spread > 100. {
            return Err("Слишком большой разброс времени. Попробуйте ещё раз.");
        }
        let mut rate = 1;
        let mut gap = 350.0_f64;
        let mut travel = 1;
        for stage in self.groups[..64].chunks_exact(16) {
            if stage
                .iter()
                .filter(|g| {
                    g.error
                        .is_some_and(|e| (e - offset).abs() <= g.window.min(85.))
                })
                .count()
                < 13
            {
                break;
            }
            rate = stage[0].rate;
            for pair in stage.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let (Some(ea), Some(eb)) = (a.error, b.error) else {
                    continue;
                };
                let (x, y) = (&a.notes[0], &b.notes[0]);
                travel = travel.max((x.pos - y.pos).abs());
                if x.key == y.key {
                    gap = gap.min((b.time + eb - a.time - ea).max(70.));
                }
            }
        }
        if self.wrong > 24 {
            rate = rate.min(2);
        }
        let mut width = 1;
        let mut chords = Vec::new();
        for pair in self.groups[64..].chunks_exact(2) {
            if pair.iter().all(|g| g.error.is_some()) {
                let mut keys: Vec<_> = pair[0].notes.iter().map(|n| n.key).collect();
                keys.sort_unstable();
                width = width.max(keys.len());
                let values = keys.iter().map(u8::to_string).collect::<Vec<_>>().join(",");
                chords.push(format!("0:{values}"));
            }
        }
        chords.sort();
        Ok(ResultCard {
            rate,
            gap,
            travel,
            width,
            offset,
            spread,
            correct: self.correct(),
            wrong: self.wrong,
            chords,
        })
    }
}

impl ResultCard {
    pub(crate) fn encode(&self, utc: &str) -> String {
        // Chords contain only decimal keys and the two ASCII separators.
        let chords = self
            .chords
            .iter()
            .map(|s| format!("\"{s}\""))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{\"Schema\":1,\"Layout\":\"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm\",",
                "\"TestedUtc\":\"{}\",\"NotesPerSecond\":{},\"RepeatGapMs\":{},",
                "\"MaxTravel\":{},\"ChordKeys\":{},\"TimingOffsetMs\":{},\"TimingSpreadMs\":{},",
                "\"Correct\":{},\"Total\":72,\"Wrong\":{},\"VerifiedChords\":[{}]}}"
            ),
            utc,
            self.rate,
            self.gap,
            self.travel,
            self.width,
            self.offset,
            self.spread,
            self.correct,
            self.wrong,
            chords
        )
    }

    pub fn save(&self, root: &Path, stamp: u128, utc: &str) -> Result<Skill, &'static str> {
        let raw = self.encode(utc);
        let checked = Skill::decode(raw.as_bytes())?;
        let parent = root.join("Skills");
        let dir = parent.join(stamp.to_string());
        let io = "Не удалось сохранить профиль. Проверьте доступ к папке Practice.";
        fs::create_dir_all(&parent).map_err(|_| io)?;
        fs::create_dir(&dir).map_err(|_| io)?;
        let file = dir.join("neon-performance3187.json");
        let mut output = fs::File::create_new(&file).map_err(|_| io)?;
        if output
            .write_all(raw.as_bytes())
            .and_then(|()| output.sync_all())
            .is_err()
        {
            drop(output);
            let _ = fs::remove_file(file);
            let _ = fs::remove_dir(dir);
            return Err(io);
        }
        Ok(checked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const DATE: &str = "2026-12-16T01:02:03.0000000Z";
    // Exact schema-1 JSON emitted by the restored .NET exercise, run 49699191896.
    fn replay(name: &str, lag: f64) -> ResultCard {
        let mut run = Run::new();
        assert_eq!(run.groups.len(), COUNT);
        assert!((run.end - 27966.6667).abs() < 0.001);
        assert_eq!(run.upcoming(0.).count(), 5);
        for i in 0..COUNT {
            let group = &run.groups[i];
            if name == "rolled" && group.rate == 8 {
                continue;
            }
            let mut t = group.time + lag;
            let notes: Vec<_> = group.notes.iter().map(|n| (n.key, n.pitch)).collect();
            if name == "noisy" && group.rate > 0 {
                run.observe(49, 36, true, t - 8.);
                run.observe(49, 36, false, t - 7.);
            }
            for &(key, pitch) in &notes {
                run.observe(key, pitch, true, t);
                if name == "rolled" {
                    run.observe(key, pitch, false, t);
                }
                t += 3.;
            }
            for (key, pitch) in notes {
                run.observe(key, pitch, false, t);
            }
        }
        assert_eq!(run.correct(), if name == "rolled" { 48 } else { 72 });
        run.finish().unwrap()
    }

    #[test]
    fn exact_original_skill_results() {
        for (name, delay, expected) in [
            (
                "stable",
                20.125,
                r#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-16T01:02:03.0000000Z","NotesPerSecond":8,"RepeatGapMs":125,"MaxTravel":8,"ChordKeys":3,"TimingOffsetMs":20.125,"TimingSpreadMs":0,"Correct":72,"Total":72,"Wrong":0,"VerifiedChords":["0:69,84","0:69,84,85","0:73,80,89","0:82,85"]}"#,
            ),
            (
                "rolled",
                15.25,
                r#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-16T01:02:03.0000000Z","NotesPerSecond":6,"RepeatGapMs":166.66666666666606,"MaxTravel":8,"ChordKeys":1,"TimingOffsetMs":15.25,"TimingSpreadMs":0,"Correct":48,"Total":72,"Wrong":0,"VerifiedChords":[]}"#,
            ),
            (
                "noisy",
                -16.75,
                r#"{"Schema":1,"Layout":"piano61-v1:1234567890qwertyuiopasdfghjklzxcvbnm","TestedUtc":"2026-12-16T01:02:03.0000000Z","NotesPerSecond":2,"RepeatGapMs":125,"MaxTravel":8,"ChordKeys":3,"TimingOffsetMs":-16.75,"TimingSpreadMs":0,"Correct":72,"Total":72,"Wrong":64,"VerifiedChords":["0:69,84","0:69,84,85","0:73,80,89","0:82,85"]}"#,
            ),
        ] {
            let card = replay(name, delay);
            assert_eq!(card.encode(DATE), expected);
            assert_eq!(
                Skill::decode(card.encode(DATE).as_bytes())
                    .unwrap()
                    .offset_ms(),
                delay
            );
        }
    }

    #[test]
    fn release_shift_repeated_edges_and_chord_boundaries() {
        let mut r = Run::new();
        assert_eq!(
            (r.groups[6].notes[0].key, r.groups[6].notes[0].shift),
            (81, true)
        );
        r.observe(69, 57, true, 900.);
        r.observe(69, 57, true, 901.);
        r.observe(69, 57, false, 899.);
        r.observe(69, 57, true, 902.);
        assert_eq!((r.correct(), r.wrong), (1, 0));
        r.observe(69, 57, false, 903.);
        for (i, delay) in [(64, 90.), (65, 90.01)] {
            let t = r.groups[i].time;
            r.observe(69, 57, true, t);
            r.observe(84, 60, true, t + delay);
            r.observe(69, 57, false, t + 100.);
            r.observe(84, 60, false, t + 101.);
        }
        assert_eq!(r.correct(), 2);
        assert!(r.finish().is_err());
    }

    #[test]
    fn existing_skill_is_never_replaced() {
        let root = std::env::temp_dir().join(format!(
            "pianino-skill-{}",
            crate::session::attempts::clock()
        ));
        let saved = replay("stable", 20.125);
        assert_eq!(saved.save(&root, 1, DATE).unwrap().offset_ms(), 20.125);
        assert!(replay("rolled", 15.25).save(&root, 1, DATE).is_err());
        assert_eq!(
            fs::read_to_string(root.join("Skills/1/neon-performance3187.json")).unwrap(),
            saved.encode(DATE)
        );
        fs::remove_dir_all(root).unwrap();
    }
}
