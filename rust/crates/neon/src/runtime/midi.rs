//! Explicit external MIDI playback. The worker owns its one Session; the
//! window only sends generation/pause/volume commands. It never opens a port.
//! MIDI 1.0 resume restarts held envelopes; it cannot restore oscillator phase.
use super::{Phase, Run};
use pianino_output::{
    StartGate,
    midi_output::{Channels, Message, Session, Sink, plan::Plan},
};
use std::sync::{
    Arc,
    atomic::{
        AtomicU8,
        Ordering::{Acquire, Release},
    },
};
#[cfg(windows)]
use std::time::{Duration, Instant};

mod trace;
mod transport;
pub(super) use trace::Trace;
use transport::{Clock, Outcome};

#[cfg(windows)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MidiTarget {
    pub port: pianino_output::midi_output::winmm::Port,
    pub channels: Channels,
    pub source_port: u8,
}

fn frames(us: u64) -> Result<u64, String> {
    u64::try_from((u128::from(us) * u128::from(pianino_preview::RATE)).div_ceil(1_000_000))
        .ok()
        .filter(|&frames| frames <= u64::MAX >> 8)
        .ok_or_else(|| "Слишком длинная шкала MIDI-выхода".into())
}

#[cfg(windows)]
struct WallClock(Instant);
#[cfg(windows)]
impl Clock for WallClock {
    fn now(&self) -> u64 {
        self.0.elapsed().as_micros().min(u128::from(u64::MAX)) as u64
    }
    fn wait(&mut self, micros: u64, paused: bool) {
        // A paused endpoint is still checked for loss. Stop unparks this
        // worker; no indefinite wait hides an unplugged reserved device.
        std::thread::park_timeout(if paused {
            Duration::from_millis(20)
        } else {
            Duration::from_micros(micros.clamp(100, 3_000))
        });
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
pub(super) fn play(
    song: &pianino_midi::Song,
    target: &MidiTarget,
    speed: u8,
    anchor_frames: u64,
    run: &Run,
    gate: &StartGate,
    volume: &AtomicU8,
    simulation: bool,
) -> Result<(), String> {
    let Some(plan) = Plan::prepare_if(song, target.source_port, target.channels, speed, || {
        gate.is_current(run.id)
    })?
    else {
        run.publish(Phase::Stopped, 0);
        return Ok(());
    };
    if simulation {
        let trace = Arc::new(Trace::new(
            target.port.id,
            target.source_port,
            target.channels,
        ));
        let _ = run.trace.set(trace.clone());
        let recorded = trace.clone();
        drive(
            &plan,
            anchor_frames,
            run,
            gate,
            volume,
            move || {
                Ok(Session::new(
                    trace::TraceSink(recorded.clone()),
                    target.channels,
                ))
            },
            WallClock(Instant::now()),
            Some(&trace),
        )
    } else {
        drive(
            &plan,
            anchor_frames,
            run,
            gate,
            volume,
            || pianino_output::midi_output::winmm::open(&target.port, target.channels, false),
            WallClock(Instant::now()),
            None,
        )
    }
}

// The same owner loop is exercised on Linux with a controlled clock and a
// deterministic endpoint. Preflight/late-open gates precede every seed and
// scheduled message. Terminal state follows cleanup AND endpoint close.
#[allow(clippy::too_many_arguments)]
fn drive<S: Sink, C: Clock>(
    plan: &Plan,
    anchor_frames: u64,
    run: &Run,
    gate: &StartGate,
    volume: &AtomicU8,
    open: impl FnOnce() -> Result<Session<S>, String>,
    mut clock: C,
    trace: Option<&Trace>,
) -> Result<(), String> {
    let prepared = (|| {
        let end_frame = frames(plan.duration_us())?.max(1);
        let anchor_us = u64::try_from(
            u128::from(anchor_frames) * 1_000_000 / u128::from(pianino_preview::RATE),
        )
        .map_err(|_| "Недопустимая позиция MIDI-выхода")?;
        if anchor_frames >= end_frame
            || anchor_us > plan.duration_us()
            || run.repeat && anchor_us == plan.duration_us()
        {
            return Err(
                "Позиция или повтор MIDI-выхода находятся за пределами композиции".to_string(),
            );
        }
        // Build the initial controller/voice reconstruction before opening.
        let next = plan.next_at(anchor_us);
        let seed = plan.seed_before_if(next, || gate.is_current(run.id))?;
        Ok(seed.map(|seed| (end_frame, anchor_us, next, seed)))
    })();
    let (end_frame, anchor_us, next, seed) = match prepared {
        Ok(Some(prepared)) => prepared,
        Ok(None) => {
            if let Some(trace) = trace {
                trace.finish(0);
            }
            run.publish(Phase::Stopped, 0);
            return Ok(());
        }
        Err(error) => {
            if let Some(trace) = trace {
                trace.finish(0);
            }
            return Err(error);
        }
    };
    let mut token = run.toggles.load(Acquire);
    while gate.is_current(run.id) && token & 1 != 0 {
        run.publish(Phase::Paused, 0);
        run.applied.store(token, Release);
        clock.wait(20_000, true);
        token = run.toggles.load(Acquire);
    }
    if !gate.is_current(run.id) {
        if let Some(trace) = trace {
            trace.finish(0);
        }
        run.publish(Phase::Stopped, 0);
        return Ok(());
    }
    let mut session = match open() {
        Ok(session) => session,
        Err(error) => {
            if let Some(trace) = trace {
                trace.finish(0);
            }
            return Err(error);
        }
    };
    let result = if session.channels() != plan.channels() {
        Err("Открыт другой набор каналов MIDI-выхода".into())
    } else if !gate.is_current(run.id) {
        Ok(Outcome::Cancelled)
    } else {
        transport::run(
            &mut session,
            plan,
            anchor_frames,
            anchor_us,
            next,
            &seed,
            run,
            gate,
            volume,
            &mut clock,
            trace,
        )
    };
    let stopped = session.stop();
    let remaining = stopped.remaining_notes;
    // Drop performs its bounded retry and closes the exact opened endpoint.
    // Input must not be re-enabled based on a terminal phase before this line.
    drop(session);
    if let Some(trace) = trace {
        trace.finish(remaining);
    }
    if stopped.failed != 0 {
        return Err(format!(
            "Не удалось полностью остановить MIDI-выход: ошибок {}, незавершённых нот {}",
            stopped.failed, remaining
        ));
    }
    match result? {
        Outcome::Finished if gate.is_current(run.id) && run.complete_pass() => {
            run.publish(Phase::Finished, end_frame.saturating_sub(anchor_frames));
        }
        _ => run.publish(Phase::Stopped, 0),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
