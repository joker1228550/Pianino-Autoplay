use pianino_assist::majestic::{self, Key, Layout, Profile, Tempo, analyze_with_profile};
use pianino_midi::Project;
fn layout() -> Layout {
    std::array::from_fn(|pitch| {
        if !(36..=96).contains(&pitch) {
            return None;
        }
        let shift = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
        Some(Key {
            code: pitch as u8 - u8::from(shift),
            shift,
        })
    })
}
fn case(seed: u32) -> String {
    let mut state = seed as u64;
    let mut rand = |m: u32| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((state >> 32) as u32) % m
    };
    let hold = 18 + rand(43);
    let gap = 7 + rand(25);
    let lead = rand(17);
    let burst = 1 + rand(5);
    let rest = 2 + rand(14);
    let jitter = (rand(1300) as f64) / 100.;
    let mut at = rand(350);
    let mut notation = String::new();
    let mut notes = vec![];
    for i in 0..2 + rand(7) {
        let mut pitches = match seed % 4 {
            0 => vec![36 + i % 2],
            1 => {
                let key = 36 + 2 * rand(2);
                vec![key, key + 1]
            }
            2 => vec![36, 37, 38, 39],
            _ => (0..1 + rand(5))
                .map(|_| 36 + rand(11))
                .collect::<Vec<u32>>(),
        };
        pitches.sort_unstable();
        pitches.dedup();
        if pitches.len() > 1 {
            notation.push('[');
        }
        for &pitch in &pitches {
            let c = b"1!2@34$5%6^"[pitch as usize - 36] as char;
            let character = c.to_string();
            notation.push_str(match c {
                '@' => r#"\""#,
                '$' => "¤",
                '^' => "&",
                _ => &character,
            });
            let length = 2 + rand(8);
            notes.push(format!(r#"{{"StartMs":{at},"DurationMs":{length},"MidiNoteNumber":{pitch},"Velocity":80,"Character":"{c}"}}"#));
        }
        if pitches.len() > 1 {
            notation.push(']');
        }
        at += 11 + rand(251);
    }
    let notes = notes.join(",");
    format!(
        r#"Version: 3.2
{{"Format":"3.2","Notes":"{notation}","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,
"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],
"TimedNotes":[{notes}],
"MidiEvents":[],"DurationMs":{at},"TimingReferenceNormalMs":200,
"ExecutionProfile":{{"Id":"reference","Name":"Test","MinimumHoldMs":{hold},"MinimumKeyGapMs":{gap},"MinimumModifierLeadMs":{lead},"MaximumChordKeys":{burst},"MinimumBurstGapMs":{rest},"MeasuredTimerP99Ms":{jitter},"MeasuredTimerMaxMs":42}}}}"#
    )
}
fn stress(seed: u32) -> String {
    let a = if seed % 2 == 0 {
        seed % 307
    } else {
        seed * 4319 % 1550000
    };
    let b = a + 11 + (seed.wrapping_mul(345331) % 180);
    let p99 = 6 + seed / 5 % 2;
    let d = b + 50;
    format!(
        r#"Version: 3.2
{{"Format":"3.2","Notes":"[1!][1!]","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,
"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],
"TimedNotes":[{{"StartMs":{a},"DurationMs":3,"MidiNoteNumber":36,"Velocity":80,"Character":"1"}},
{{"StartMs":{a},"DurationMs":9,"MidiNoteNumber":37,"Velocity":80,"Character":"!"}},
{{"StartMs":{b},"DurationMs":4,"MidiNoteNumber":36,"Velocity":80,"Character":"1"}},
{{"StartMs":{b},"DurationMs":6,"MidiNoteNumber":37,"Velocity":80,"Character":"!"}}],
"MidiEvents":[],"DurationMs":{d},"TimingReferenceNormalMs":200,
"ExecutionProfile":{{"Id":"reference","Name":"Test","MinimumHoldMs":51,"MinimumKeyGapMs":20,"MinimumModifierLeadMs":10,"MaximumChordKeys":1,"MinimumBurstGapMs":15,"MeasuredTimerP99Ms":{p99},"MeasuredTimerMaxMs":42}}}}"#
    )
}
fn main() {
    let layout = layout();
    let count = std::env::args().nth(1).unwrap().parse::<u32>().unwrap();
    let mut nonmonotone = [0; 2];
    let mut prior = [0; 2];
    let mut different = [0; 2];
    let mut failed = [0; 2];
    let mut no_plays = [0; 2];
    let mut altered = [0; 2];
    let mut recovered = [0; 2];
    let mut errors = [0; 2];
    let mut rounding = [0; 2];
    println!("seed,mode,chosen,final_speed,ideal_playable,encoded_playable,both_playable");
    for seed in 0..count {
        let text = if std::env::args().nth(2).as_deref() == Some("stress") {
            stress(seed)
        } else {
            case(seed)
        };
        if std::env::args().nth(3).as_deref() == Some(&seed.to_string()) {
            eprintln!("{text}");
        }
        let project =
            Project::open(text.as_bytes()).unwrap_or_else(|e| panic!("{seed} {e}: {text}"));
        let saved = project.sheet().unwrap().profile.as_ref();
        let ns = &project.song().notes;
        for (m, mode) in [Profile::Preparation, Profile::Reliable]
            .into_iter()
            .enumerate()
        {
            let mut ideal = vec![];
            let mut actual = vec![];
            let mut both = vec![];
            let mut n = ns.clone();
            for speed in 2..=100 {
                let fits = analyze_with_profile(ns, &layout, speed, mode, saved)
                    .unwrap()
                    .fits();
                if fits {
                    ideal.push(speed);
                }
                let sp = u64::from(speed);
                let micros = (50000000 + sp / 2) / sp;
                if micros > 0xffffff {
                    continue;
                }
                for nn in &mut n {
                    nn.start_us = nn.start_tick * micros / 25000;
                    nn.end_us = nn.end_tick * micros / 25000;
                }
                if analyze_with_profile(&n, &layout, 100, mode, saved)
                    .unwrap()
                    .fits()
                {
                    actual.push(speed);
                    if fits {
                        both.push(speed);
                    }
                }
            }
            if ideal.windows(2).any(|p| p[1] != p[0] + 1) || ideal.first().is_some_and(|x| *x > 2) {
                nonmonotone[m] += 1;
            }
            let (chosen, final_speed) =
                match majestic::prepare_with_profile(&project, &layout, Tempo::AllowSlower, mode) {
                    Ok(r) => {
                        assert_eq!(r.song.notes.len(), ns.len());
                        assert_eq!(r.report.added, 0);
                        assert_eq!(r.report.clipped, 0);
                        if r.report.playable() {
                            let reopened = Project::new(r.midi().unwrap()).unwrap();
                            let metrics = analyze_with_profile(
                                &reopened.song().notes,
                                &layout,
                                100,
                                mode,
                                saved,
                            )
                            .unwrap();
                            assert_eq!(metrics, r.report.after);
                        } else {
                            assert!(r.midi().is_err());
                        }
                        assert_eq!(project.bytes(), text.as_bytes());
                        assert_eq!(actual.contains(&r.report.speed), r.report.playable());
                        (
                            r.report.speed,
                            if r.report.playable() {
                                r.report.speed
                            } else {
                                0
                            },
                        )
                    }
                    Err(e) => {
                        if e != "Предложенный темп вне диапазона MIDI" {
                            panic!("{e}")
                        };
                        errors[m] += 1;
                        (0, 0)
                    }
                };
            if ideal.last().is_some_and(|&s| s > 2) && ideal.last() != both.last() {
                rounding[m] += 1;
            }
            if actual.last() != both.last() {
                altered[m] += 1;
            }
            if ideal.last().is_some_and(|x| chosen != *x) {
                prior[m] += 1;
            }
            if final_speed != both.last().copied().unwrap_or_default() {
                different[m] += 1;
            }
            if chosen != 100 && final_speed == 0 {
                failed[m] += 1;
            }
            if final_speed == 0 && !both.is_empty() {
                recovered[m] += 1;
            }
            if actual.is_empty() {
                no_plays[m] += 1;
            }
            if final_speed != both.last().copied().unwrap_or_default() || chosen == 0 {
                let series = |v: &Vec<u16>| {
                    v.iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                println!(
                    "{seed},{m},{chosen},{final_speed},{},{},{}",
                    series(&ideal),
                    series(&actual),
                    series(&both)
                );
            }
        }
    }
    eprintln!(
        "per policy {count}, nonmonotone {nonmonotone:?}, vs ideal {prior:?}, vs both {different:?}, selected but invalid {failed:?}, no usable candidate {no_plays:?}, rounded clock invalidated fastest nominal choice {rounding:?}, fastest encoded candidate fails nominal check {altered:?}, missed tempo {recovered:?}, incompatible MIDI {errors:?}"
    );
}
