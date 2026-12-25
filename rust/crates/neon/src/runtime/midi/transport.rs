use super::*;

pub(super) trait Clock {
    fn now(&self) -> u64;
    fn wait(&mut self, micros: u64, paused: bool);
}
pub(super) enum Outcome {
    Finished,
    Cancelled,
}

struct Volume {
    raw: [u8; 16],
    percent: u8,
}
impl Volume {
    fn new(percent: u8) -> Result<Self, String> {
        if percent > 100 {
            return Err("Громкость MIDI-выхода вне 0–100%".into());
        }
        Ok(Self {
            raw: [100; 16],
            percent,
        })
    }
    fn value(&self, channel: usize) -> u8 {
        ((u16::from(self.raw[channel]) * u16::from(self.percent) + 50) / 100) as u8
    }
    fn map(&mut self, message: Message) -> Result<Message, String> {
        let [status, first, value] = message.bytes();
        if status & 0xf0 == 0xb0 && first == 7 {
            let channel = usize::from(message.channel());
            self.raw[channel] = value;
            return Ok(Message::new([status, first, self.value(channel)])?);
        }
        Ok(message)
    }
}

fn allowed(run: &Run, gate: &StartGate, token: u64) -> bool {
    gate.is_current(run.id) && run.toggles.load(Acquire) == token && token & 1 == 0
}

fn sent<S: Sink>(
    session: &mut Session<S>,
    message: Message,
    trace: Option<&Trace>,
) -> Result<(), String> {
    session.send(message)?;
    if let Some(trace) = trace {
        trace.owned(session.owned_notes());
    }
    Ok(())
}

fn pause<S: Sink>(session: &mut Session<S>, trace: Option<&Trace>) -> Result<(), String> {
    let report = session.pause()?;
    if let Some(trace) = trace {
        trace.owned(report.remaining_notes);
    }
    if report.failed != 0 || report.remaining_notes != 0 {
        return Err(format!(
            "Не удалось освободить ноты MIDI при паузе: ошибок {}, нот {}",
            report.failed, report.remaining_notes
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn initialize<S: Sink>(
    session: &mut Session<S>,
    used: u16,
    volume: &mut Volume,
    seed: &[Message],
    run: &Run,
    gate: &StartGate,
    token: u64,
    trace: Option<&Trace>,
) -> Result<bool, String> {
    // Legacy defaults, restricted to channels used by the selected source.
    // An explicit RPN bend range prevents a preceding session's sensitivity
    // leaking in. Source parameter writes then replay in their exact order.
    for channel in 0..16u8 {
        if used & (1 << channel) == 0 {
            continue;
        }
        for bytes in [
            [0xb0 | channel, 121, 0],
            [0xb0 | channel, 0, 0],
            [0xb0 | channel, 32, 0],
            [0xc0 | channel, 0, 0],
            [0xe0 | channel, 0, 64],
            [0xb0 | channel, 7, 100],
            [0xb0 | channel, 10, 64],
            [0xb0 | channel, 11, 127],
            [0xb0 | channel, 1, 0],
            [0xb0 | channel, 64, 0],
            [0xb0 | channel, 66, 0],
            [0xb0 | channel, 67, 0],
            [0xd0 | channel, 0, 0],
            [0xb0 | channel, 101, 0],
            [0xb0 | channel, 100, 0],
            [0xb0 | channel, 6, 2],
            [0xb0 | channel, 38, 0],
            [0xb0 | channel, 101, 127],
            [0xb0 | channel, 100, 127],
        ] {
            if !allowed(run, gate, token) {
                return Ok(false);
            }
            sent(session, volume.map(Message::new(bytes)?)?, trace)?;
        }
    }
    for &message in seed {
        if !allowed(run, gate, token) {
            return Ok(false);
        }
        sent(session, volume.map(message)?, trace)?;
    }
    Ok(allowed(run, gate, token))
}

fn position(now: u64, origin_clock: u64, origin_source: u64, end: u64) -> Result<u64, String> {
    let elapsed = now
        .checked_sub(origin_clock)
        .ok_or("Нарушен монотонный отсчёт MIDI-выхода")?;
    Ok(origin_source.saturating_add(elapsed).min(end))
}
fn relative(us: u64, anchor: u64) -> u64 {
    ((u128::from(us) * u128::from(pianino_preview::RATE) / 1_000_000) as u64).saturating_sub(anchor)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run<S: Sink, C: Clock>(
    session: &mut Session<S>,
    plan: &Plan,
    anchor_frames: u64,
    anchor_us: u64,
    first: usize,
    initial_seed: &[Message],
    run: &Run,
    gate: &StartGate,
    control: &AtomicU8,
    clock: &mut C,
    trace: Option<&Trace>,
) -> Result<Outcome, String> {
    let used = plan
        .events()
        .iter()
        .fold(0u16, |mask, event| mask | (1 << event.message.channel()));
    let mut cursor = anchor_us;
    let mut next = first;
    let mut running = false;
    let mut paused = false;
    let mut origin_clock = clock.now();
    let mut origin_source = cursor;
    let mut volume = Volume::new(control.load(Acquire))?;
    let mut volume_pending = false;
    let mut seed = initial_seed.to_vec();
    while gate.is_current(run.id) {
        if !session.connected() {
            return Err("Соединение с выбранным MIDI-выходом потеряно".into());
        }
        let token = run.toggles.load(Acquire);
        if token & 1 != 0 {
            if running {
                cursor = position(clock.now(), origin_clock, origin_source, plan.duration_us())?;
            }
            if !paused {
                pause(session, trace)?;
                // The pause can arrive after the previous wait's last atomic
                // read. Always derive the reconstruction from the delivered
                // event cursor at this transition, including same-tick groups.
                let Some(prepared) = plan.seed_before_if(next, || gate.is_current(run.id))? else {
                    return Ok(Outcome::Cancelled);
                };
                seed = prepared;
                paused = true;
            }
            running = false;
            run.publish(Phase::Paused, relative(cursor, anchor_frames));
            run.applied.store(token, Release);
            clock.wait(20_000, true);
            continue;
        }
        if !running {
            if paused {
                session.resume()?;
                paused = false;
            }
            volume = Volume::new(control.load(Acquire))?;
            if !initialize(session, used, &mut volume, &seed, run, gate, token, trace)? {
                if !gate.is_current(run.id) {
                    return Ok(Outcome::Cancelled);
                }
                pause(session, trace)?;
                paused = true;
                continue;
            }
            origin_clock = clock.now();
            origin_source = cursor;
            running = true;
            volume_pending = false;
        }
        cursor = position(clock.now(), origin_clock, origin_source, plan.duration_us())?;
        let percent = control.load(Acquire);
        if percent > 100 {
            return Err("Громкость MIDI-выхода вне 0–100%".into());
        }
        if percent != volume.percent || volume_pending {
            volume.percent = percent;
            volume_pending = false;
            for channel in 0..16u8 {
                if used & (1 << channel) == 0 {
                    continue;
                }
                if !allowed(run, gate, token) {
                    volume_pending = true;
                    break;
                }
                sent(
                    session,
                    Message::new([0xb0 | channel, 7, volume.value(usize::from(channel))])?,
                    trace,
                )?;
            }
        }
        while let Some(event) = plan
            .events()
            .get(next)
            .filter(|event| event.at_us <= cursor)
        {
            if !allowed(run, gate, token) {
                break;
            }
            sent(session, volume.map(event.message)?, trace)?;
            next += 1;
        }
        if !gate.is_current(run.id) {
            return Ok(Outcome::Cancelled);
        }
        if run.toggles.load(Acquire) != token {
            // Process the new command at the top of the loop. A pause
            // must silence the endpoint before reconstructing its prefix.
            // Coalesced pause/resume commands need no reconstruction.
            continue;
        }
        if cursor == plan.duration_us() && next == plan.events().len() {
            if !run.repeat {
                return Ok(Outcome::Finished);
            }
            pause(session, trace)?;
            paused = true;
            running = false;
            if !gate.is_current(run.id) || !run.complete_pass() {
                return Ok(Outcome::Cancelled);
            }
            cursor = anchor_us;
            next = first;
            seed = initial_seed.to_vec();
            continue;
        }
        // A later pause must reconstruct exactly the messages already sent,
        // not all messages sharing the wall-clock timestamp. Preparation is
        // deferred until a pause request rather than copied every timer poll.
        run.publish(Phase::Playing, relative(cursor, anchor_frames));
        run.applied.store(token, Release);
        let due = plan
            .events()
            .get(next)
            .map_or(plan.duration_us(), |event| event.at_us);
        clock.wait(due.saturating_sub(cursor).min(3_000), false);
    }
    Ok(Outcome::Cancelled)
}
