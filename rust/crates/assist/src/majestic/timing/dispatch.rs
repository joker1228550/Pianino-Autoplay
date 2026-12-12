//! Offline cost model from 3.18.7 KeyboardDispatchFeasibility. No input
//! devices or OS calls. The unit of the simulated clock is milliseconds.
use super::{Profile, Timing};
use pianino_midi::Note;

const COST: f64 = 0.05;

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
pub(super) enum Edge {
    Release(u8),
    Modifier,
    // The analyzer bounds indices to MAX_NOTES (250,000). Keep a compact
    // deadline even for a long alternation of notes and Shift changes.
    Press { key: u8, index: u32 },
}

pub(super) struct Deadline {
    pub at: u64,
    pub intended: u64,
    pub edge: Edge,
}

pub(super) struct Observer {
    time: f64,
    calls: usize,
}

/// One visual marker per attack time. An overlapping re-strike stops the
/// older pitch. Its obsolete release still wakes the timer, at zero cost.
pub(super) fn observers(notes: &[Note], speed: u16) -> Vec<Observer> {
    let mut events = Vec::with_capacity(2 * notes.len());
    for (i, note) in notes.iter().enumerate() {
        events.push((note.start_us, true, i));
        events.push((note.end_us, false, i));
    }
    events.sort_unstable();
    let mut result = Vec::new();
    let mut active = [None; 128];
    let mut last_on = None;
    let mut last = None;
    for (at, down, index) in events {
        let slot = &mut active[notes[index].pitch as usize];
        let calls = if down {
            let marker = last_on.replace(at) != Some(at);
            1 + usize::from(marker) + usize::from(slot.replace(index).is_some())
        } else if *slot == Some(index) {
            *slot = None;
            1
        } else {
            0
        };
        if last.replace(at) != Some(at) {
            result.push(Observer {
                time: ms(at * 100 / u64::from(speed)),
                calls: 0,
            });
        }
        result.last_mut().unwrap().calls += calls;
    }
    result
}

fn ms(us: u64) -> f64 {
    us as f64 / 1000.
}

// Skip fixed 20 ms waits arithmetically for long rests. Keep the final
// partial wait: rounding it to an integer can reverse two candidate scores.
fn wait(now: &mut f64, target: f64, jitter: f64) {
    if target > *now {
        let period = 20. + jitter;
        *now += ((target - *now) / period).floor() * period;
        if target > *now {
            *now += (target - *now).ceil().min(20.) + jitter;
        }
    }
}

pub(super) fn verify(plan: &mut [Deadline], visual: &[Observer], t: &mut Timing, probe: bool) {
    // Stable by input order within each kind, releases before Shift before
    // attacks. A batch and its fallback must see the same order.
    plan.sort_by_key(|d| {
        (
            d.at,
            match d.edge {
                Edge::Release(_) => 0,
                Edge::Modifier => 1,
                Edge::Press { .. } => 2,
            },
        )
    });
    t.dispatch_checked = true;
    t.dispatch_us = t.late_us;
    // Probe the highest jitter with individual dispatch first while
    // searching. Passing still requires every original scenario.
    let mut jitters = [0, 1, 2, t.jitter_ms];
    let jitters = &mut jitters[..if t.jitter_ms == 2 { 3 } else { 4 }];
    if probe {
        jitters.reverse();
    }
    for &jitter in jitters.iter() {
        for fallback in [probe, !probe] {
            let (value, index) = run(plan, visual, *t, f64::from(jitter), fallback);
            let us = (value * 1000.).round() as u64;
            // A fraction above the limit must never round back into a pass.
            if value > 90. {
                t.dispatch_us = us.max(90_001);
                t.peak_index = index;
                return;
            }
            if us > t.dispatch_us {
                t.dispatch_us = us;
                t.peak_index = index;
            }
        }
    }
}

fn run(
    mut plan: &[Deadline],
    mut visual: &[Observer],
    t: Timing,
    jitter: f64,
    fallback: bool,
) -> (f64, usize) {
    let mut now = 0.;
    let mut worst = 0_f64;
    let mut peak = 0;
    let mut down = [f64::NEG_INFINITY; 256];
    let mut up = down;
    let mut modifier = f64::NEG_INFINITY;
    let mut last = f64::NEG_INFINITY;
    while let Some(first) = plan.first() {
        let mut due = ms(first.at);
        while let Some((observer, rest)) = visual.split_first() {
            if observer.time >= due {
                break;
            }
            wait(&mut now, observer.time, jitter);
            for _ in 0..observer.calls {
                now += COST;
            }
            visual = rest;
        }
        let count = plan.iter().take_while(|d| d.at == first.at).count();
        let batch = &plan[..count];
        let mut attack = false;
        for d in batch {
            match d.edge {
                Edge::Press { key: k, .. } => {
                    attack = true;
                    due = due
                        .max(up[k as usize] + f64::from(t.key_gap_ms))
                        .max(modifier + f64::from(t.modifier_lead_ms));
                }
                Edge::Release(k) => due = due.max(down[k as usize] + f64::from(t.hold_ms)),
                Edge::Modifier => {}
            }
        }
        // Confirmed in 3.18.7 IL, Run 01e7..0206. A reliable batch
        // waits for the previous completion even if the timer ran late.
        if attack && t.mode == Profile::Reliable {
            due = due.max(last + f64::from(t.burst_gap_ms));
        }
        wait(&mut now, due, jitter);
        for d in batch {
            if let Edge::Press { index, .. } = d.edge {
                let delay = now - ms(d.intended);
                if delay > worst {
                    worst = delay;
                    peak = index as usize;
                }
                if worst > 90. {
                    return (worst, peak);
                }
            }
            if fallback {
                now += COST;
            }
        }
        if !fallback {
            now += COST;
        }
        if attack {
            last = now;
        }
        for d in batch {
            match d.edge {
                Edge::Modifier => modifier = now,
                Edge::Press { key: k, .. } => down[k as usize] = now,
                Edge::Release(k) => {
                    up[k as usize] = now;
                    down[k as usize] = f64::NEG_INFINITY;
                }
            }
        }
        plan = &plan[count..];
    }
    (worst, peak)
}
