use pianino_assist::majestic::{self, Key, Layout, Profile, Tempo};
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

fn project(count: usize, end: bool) -> Project {
    let gap = if std::env::args().nth(2).as_deref() == Some("wide") {
        187
    } else {
        39
    };
    let mut notation = String::new();
    let mut notes = String::new();
    let mut push = |t: usize, pitch: u8, c: char, ms: usize| {
        if !notes.is_empty() {
            notes.push(',');
        }
        notes.push_str(&format!(r#"{{"StartMs":{t},"DurationMs":{ms},"MidiNoteNumber":{pitch},"Velocity":80,"Character":"{c}"}}"#));
    };
    let offset = (count - 4) * 25 + 500;
    let mut pair = |start: usize| {
        push(start + 81, 36, '1', 3);
        push(start + 81, 37, '!', 9);
        push(start + 81 + gap, 36, '1', 4);
        push(start + 81 + gap, 37, '!', 6);
    };
    if !end {
        pair(0);
        notation.push_str("[1!][1!]");
    }
    for i in 0..count - 4 {
        let (pitch, c) = [(40, '3'), (41, '4'), (43, '5'), (45, '6')][i % 4];
        let t = if end { 0 } else { 500 } + i * 25;
        notation.push(c);
        push(t, pitch, c, 6);
    }
    if end {
        notation.push_str("[1!][1!]");
        push(offset + 81, 36, '1', 3);
        push(offset + 81, 37, '!', 9);
        push(offset + 81 + gap, 36, '1', 4);
        push(offset + 81 + gap, 37, '!', 6);
    }
    let at = offset + if gap == 39 { 200 } else { 400 };
    let hold = 51;
    let jitter = 7;
    let text = format!(
        r#"Version: 3.2
{{"Format":"3.2","Notes":"{notation}","NormalDelayMs":200,"FastDelayMs":100,"SingleKeyHoldMs":25,
"ChordInternalDelayMs":8,"MaxNotesPerBurst":5,"BurstGapMs":15,"Delays":[],"Mappings":[],
"TimedNotes":[{notes}],
"MidiEvents":[],"DurationMs":{at},"TimingReferenceNormalMs":200,
"ExecutionProfile":{{"Id":"reference","Name":"Test","MinimumHoldMs":{hold},"MinimumKeyGapMs":20,"MinimumModifierLeadMs":10,"MaximumChordKeys":1,"MinimumBurstGapMs":15,"MeasuredTimerP99Ms":{jitter},"MeasuredTimerMaxMs":42}}}}"#
    );

    let p = Project::open(text.as_bytes()).unwrap();
    assert_eq!(p.song().notes.len(), count);
    p
}

fn main() {
    let repeats = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "3".into())
        .parse::<u32>()
        .unwrap();
    println!("count,peak,mode,run,speed,playable,prepare_ms,heartbeat_count,max_heartbeat_gap_ms");
    for count in [50000, 100000] {
        if count == 50000 && std::env::args().nth(2).as_deref() == Some("wide") {
            continue;
        }
        for end in [false, true] {
            let p = std::sync::Arc::new(project(count, end));
            for mode in [Profile::Preparation, Profile::Reliable] {
                for run in 1..=repeats {
                    let project = p.clone();
                    let worker = std::thread::Builder::new()
                        .name("Majestic".into())
                        .spawn(move || {
                            let t = std::time::Instant::now();
                            let r = majestic::prepare_with_profile(
                                &project,
                                &layout(),
                                Tempo::AllowSlower,
                                mode,
                            );
                            let dt = t.elapsed().as_secs_f64() * 1000.;
                            (r, dt)
                        })
                        .unwrap();
                    let mut last = std::time::Instant::now();
                    let mut gap = std::time::Duration::ZERO;
                    let mut heartbeats = 0;
                    while !worker.is_finished() {
                        std::thread::sleep(std::time::Duration::from_millis(35));
                        gap = gap.max(last.elapsed());
                        last = std::time::Instant::now();
                        heartbeats += 1;
                    }
                    let (r, ms) = worker.join().unwrap();
                    let (speed, playable) = match r {
                        Ok(r) => (r.report.speed, r.report.playable()),
                        Err(e) => {
                            eprintln!("{e}");
                            (0, false)
                        }
                    };
                    let side = if end { "end" } else { "start" };
                    println!(
                        "{count},{side},{mode:?},{run},{speed},{playable},{ms:.2},{heartbeats},{:.2}",
                        gap.as_secs_f64() * 1000.
                    );
                }
            }
        }
    }
}
