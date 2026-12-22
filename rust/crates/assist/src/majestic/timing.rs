//! Offline timing of the projected piano part. No key events leave the
//! calculator. OS latency and the receiver's response remain unmeasured.
use super::Layout;
use pianino_midi::{Note, legacy::ExecutionProfile};

mod dispatch;
use dispatch::{Deadline, Edge};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Profile {
    /// PreserveTempo. Profile minima after preparation are at least 20/8/2 ms.
    #[default]
    Preparation,
    /// ReliableInput. Also reserve time between separately started bursts.
    Reliable,
}

/// The four literal manual intervals from the 3.18.7 keyboard settings.
/// An execution profile is a separate set of minima, never this choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManualTiming {
    pub hold_ms: u16,
    pub modifier_lead_ms: u16,
    pub max_notes_per_burst: u16,
    pub burst_gap_ms: u16,
}
impl Default for ManualTiming {
    fn default() -> Self {
        Self {
            hold_ms: 25,
            modifier_lead_ms: 8,
            max_notes_per_burst: 5,
            burst_gap_ms: 15,
        }
    }
}
impl ManualTiming {
    pub fn validate(self) -> Result<(), &'static str> {
        if !(1..=10_000).contains(&self.hold_ms)
            || self.modifier_lead_ms > 10_000
            || !(1..=128).contains(&self.max_notes_per_burst)
            || self.burst_gap_ms > 10_000
        {
            return Err(
                "Нажатие: 1–10000 мс; переход Shift и пауза: 0–10000 мс; клавиш в группе: 1–128.",
            );
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimingChoice {
    /// Preserve the existing Rust automatic calculation without an override.
    #[default]
    Automatic,
    Manual(ManualTiming),
}
impl TimingChoice {
    pub fn automatic(self) -> bool {
        matches!(self, Self::Automatic)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Timing {
    pub mode: Profile,
    pub choice: TimingChoice,
    /// Lateness with ideal waits, including the reserved timer headroom.
    pub late_us: u64,
    /// Worst delay through the first failed dispatch, if dispatch_checked.
    pub dispatch_us: u64,
    pub dispatch_checked: bool,
    /// Attack in the analyzed notes that produced worst_us(). On a
    /// dispatch failure this locates the first breach of the 90 ms limit.
    pub peak_index: usize,
    pub conflicts: usize,
    pub shifts: usize,
    pub collisions: usize,
    pub hold_ms: u16,
    pub key_gap_ms: u16,
    pub modifier_lead_ms: u16,
    pub max_notes_per_burst: u16,
    pub burst_gap_ms: u16,
    pub jitter_ms: u16,
}
impl Timing {
    pub fn worst_us(self) -> u64 {
        self.late_us.max(self.dispatch_us)
    }
    pub fn fits(self) -> bool {
        self.worst_us() <= 90_000
            && self.collisions == 0
            && (self.choice.automatic() || self.dispatch_checked)
    }
    fn baseline(mode: Profile, saved: Option<&ExecutionProfile>) -> Result<Self, &'static str> {
        let stable = mode == Profile::Reliable;
        let mut t = Self {
            mode,
            hold_ms: 20,
            key_gap_ms: if stable { 20 } else { 8 },
            modifier_lead_ms: 2,
            max_notes_per_burst: 128,
            burst_gap_ms: if stable { 4 } else { 2 },
            jitter_ms: 2,
            ..Self::default()
        };
        if let Some(p) = saved {
            if !(1..=200).contains(&p.minimum_hold_ms)
                || !(1..=100).contains(&p.minimum_key_gap_ms)
                || p.minimum_modifier_lead_ms > 100
                || !(1..=128).contains(&p.maximum_chord_keys)
                || p.minimum_burst_gap_ms > 100
                || !(0.0..=60_000.).contains(&p.measured_timer_p99_ms)
                || !(p.measured_timer_p99_ms..=60_000.).contains(&p.measured_timer_max_ms)
            {
                return Err("Проверьте интервалы профиля исполнения");
            }
            t.hold_ms = t.hold_ms.max(p.minimum_hold_ms);
            t.key_gap_ms = t.key_gap_ms.max(p.minimum_key_gap_ms);
            t.modifier_lead_ms = t.modifier_lead_ms.max(p.minimum_modifier_lead_ms);
            t.max_notes_per_burst = p.maximum_chord_keys;
            t.burst_gap_ms = t.burst_gap_ms.max(p.minimum_burst_gap_ms);
            t.jitter_ms = t.jitter_ms.max(p.measured_timer_p99_ms.ceil() as u16);
        }
        Ok(t)
    }
    fn configured(
        mode: Profile,
        saved: Option<&ExecutionProfile>,
        choice: TimingChoice,
    ) -> Result<Self, &'static str> {
        let mut t = Self::baseline(mode, saved)?;
        let TimingChoice::Manual(manual) = choice else {
            return Ok(t);
        };
        manual.validate()?;
        let stable = mode == Profile::Reliable;
        t.choice = choice;
        t.hold_ms = manual.hold_ms.max(if stable { 20 } else { 1 });
        t.modifier_lead_ms = manual.modifier_lead_ms.max(if stable { 2 } else { 0 });
        t.max_notes_per_burst = manual.max_notes_per_burst;
        t.burst_gap_ms = manual.burst_gap_ms.max(if stable { 4 } else { 0 });
        if let Some(p) = saved {
            t.hold_ms = t.hold_ms.max(p.minimum_hold_ms);
            t.modifier_lead_ms = t.modifier_lead_ms.max(p.minimum_modifier_lead_ms);
            t.max_notes_per_burst = t.max_notes_per_burst.min(p.maximum_chord_keys);
            t.burst_gap_ms = t.burst_gap_ms.max(p.minimum_burst_gap_ms);
        }
        t.key_gap_ms = t
            .modifier_lead_ms
            .clamp(2, 10)
            .max(if stable { 20 } else { 0 })
            .max(saved.map_or(0, |p| p.minimum_key_gap_ms));
        Ok(t)
    }
    pub fn headroom_ms(self) -> u16 {
        if self.choice.automatic() {
            self.jitter_ms
        } else {
            0
        }
    }
}

pub fn analyze(
    notes: &[Note],
    layout: &Layout,
    speed: u16,
    profile: Profile,
) -> Result<Timing, &'static str> {
    analyze_with_profile(notes, layout, speed, profile, None)
}

/// The unprofiled path retains the existing fixed 20 ms estimate. A saved
/// profile enables the automatic hold search and dispatch cost simulation.
pub fn analyze_with_profile(
    notes: &[Note],
    layout: &Layout,
    speed: u16,
    mode: Profile,
    saved: Option<&ExecutionProfile>,
) -> Result<Timing, &'static str> {
    analyze_with_timing(notes, layout, speed, mode, saved, TimingChoice::Automatic)
}

/// Review literal manual intervals through the same planner and dispatch
/// simulator. This does not enable a tempo change or rewrite source notes.
pub fn analyze_with_timing(
    notes: &[Note],
    layout: &Layout,
    speed: u16,
    mode: Profile,
    saved: Option<&ExecutionProfile>,
    choice: TimingChoice,
) -> Result<Timing, &'static str> {
    evaluate(notes, layout, speed, mode, saved, choice, Check::Report)
}

#[derive(PartialEq, Eq)]
enum Check {
    Report,
    Bound,
    Probe,
}

/// A temporary timing for the speed search. Only fits() and mode are
/// relevant here. The encoded copy gets a full analysis in reference order.
pub(super) fn probe(
    notes: &[Note],
    layout: &Layout,
    speed: u16,
    mode: Profile,
    saved: Option<&ExecutionProfile>,
) -> Result<Timing, &'static str> {
    evaluate(
        notes,
        layout,
        speed,
        mode,
        saved,
        TimingChoice::Automatic,
        Check::Probe,
    )
}

/// At the minimum hold, build() computes each ideal press as the maximum
/// of earlier attack times plus fixed costs. Before integer rounding its
/// delay cannot improve at a higher speed. Truncating the two timestamps
/// can change the difference by less than 1 µs, so leave 90_001 undecided.
/// Only prune provable failures here. Timer simulation is NOT monotone.
pub(super) fn upper_bound(
    notes: &[Note],
    layout: &Layout,
    mode: Profile,
    saved: Option<&ExecutionProfile>,
) -> Result<u16, &'static str> {
    let (mut low, mut high) = (1, 100);
    while high - low > 1 {
        let mid = (low + high) / 2;
        let ideal = evaluate(
            notes,
            layout,
            mid,
            mode,
            saved,
            TimingChoice::Automatic,
            Check::Bound,
        )?;
        if ideal.late_us > 90_001 {
            high = mid;
        } else {
            low = mid;
        }
    }
    Ok(low)
}

fn evaluate(
    notes: &[Note],
    layout: &Layout,
    speed: u16,
    mode: Profile,
    saved: Option<&ExecutionProfile>,
    choice: TimingChoice,
    check: Check,
) -> Result<Timing, &'static str> {
    if !(2..=400).contains(&speed) || notes.len() > pianino_midi::MAX_NOTES {
        return Err("Проверьте темп и число нот");
    }
    let simulate = (saved.is_some() || !choice.automatic()) && check != Check::Bound;
    let mut baseline = Timing::configured(mode, saved, choice)?;
    let mut previous = [None; 256];
    let mut seen = [0_usize; 512];
    let mut keys = Vec::with_capacity(notes.len());
    let mut gaps = Vec::new();
    let mut start = 0;
    for (i, n) in notes.iter().enumerate() {
        let at = n.start_us;
        if at > 86_400_000_000 || (i > 0 && at < notes[i - 1].start_us) || n.end_us > 86_400_000_000
        {
            return Err("Проверьте порядок и время нот");
        }
        if i > 0 && at != notes[start].start_us {
            if simulate {
                gaps.push(at - notes[start].start_us);
            }
            start = i;
        }
        let key = layout
            .get(n.pitch as usize)
            .copied()
            .flatten()
            .ok_or("Нет назначения клавиши")?;
        let k = key.code as usize;
        if let Some((pitch, end)) = previous[k]
            && pitch != n.pitch
            && end > at
        {
            baseline.conflicts += 1;
        }
        previous[k] = Some((n.pitch, n.end_us));
        let slot = k * 2 + key.shift as usize;
        if seen[slot] == start + 1 {
            baseline.collisions += 1;
        } else {
            seen[slot] = start + 1;
            keys.push((start, key, i));
        }
    }
    let mut initial = baseline.hold_ms;
    if simulate && choice.automatic() && mode == Profile::Preparation {
        let tenth = gaps.len() / 10;
        let interval = if gaps.is_empty() {
            100.
        } else {
            *gaps.select_nth_unstable(tenth).1 as f64 / (10. * f64::from(speed))
        };
        initial = initial.max((interval / 4.).round_ties_even().clamp(12., 30.) as u16);
    }
    let mut best: Option<Timing> = None;
    let mut observers = None;
    let mut plan = Vec::new();
    for hold in (baseline.hold_ms..=initial).rev() {
        let mut trial = baseline;
        trial.hold_ms = hold;
        build(notes, &keys, speed, &mut trial, None);
        if simulate && trial.late_us <= 90_000 {
            let visual = observers.get_or_insert_with(|| dispatch::observers(notes, speed));
            plan.clear();
            let mut detailed = baseline;
            detailed.hold_ms = hold;
            build(notes, &keys, speed, &mut detailed, Some(&mut plan));
            dispatch::verify(&mut plan, visual, &mut trial, check == Check::Probe);
        }
        if trial.worst_us() <= 25_000 || (check == Check::Probe && trial.fits()) {
            return Ok(trial);
        }
        if best.is_none_or(|old| trial.worst_us() < old.worst_us()) {
            best = Some(trial);
        }
    }
    Ok(best.unwrap_or(baseline))
}

fn build(
    notes: &[Note],
    keys: &[(usize, super::Key, usize)],
    speed: u16,
    result: &mut Timing,
    mut plan: Option<&mut Vec<Deadline>>,
) {
    let us = |ms: u16| u64::from(ms) * 1000;
    let headroom = us(result.headroom_ms());
    let lead = us(result.modifier_lead_ms) + headroom;
    let burst = us(result.burst_gap_ms);
    let mut free = [0_u64; 256];
    let (mut cursor, mut released, mut modifier) = (0, 0, 0);
    let mut last = None;
    let mut shifted = false;
    let mut group = Vec::with_capacity(128);
    for chord in keys.chunk_by(|a, b| a.0 == b.0) {
        let start = chord[0].0;
        let intended = notes[start].start_us * 100 / u64::from(speed);
        for high in [shifted, !shifted] {
            group.clear();
            group.extend(
                chord
                    .iter()
                    .filter(|(_, k, _)| k.shift == high)
                    .map(|&(_, k, i)| (k.code, i)),
            );
            if group.is_empty() {
                continue;
            }
            if shifted != high {
                let at = cursor.max(released).max(intended.saturating_sub(lead));
                if let Some(p) = &mut plan {
                    p.push(Deadline {
                        at,
                        intended,
                        edge: Edge::Modifier,
                    });
                }
                modifier = at + lead;
                shifted = high;
                result.shifts += 1;
            }
            let mut batches = group
                .chunks(usize::from(result.max_notes_per_burst))
                .peekable();
            while let Some(batch) = batches.next() {
                let mut down = intended.max(cursor).max(modifier);
                if result.mode == Profile::Reliable
                    && let Some(t) = last
                {
                    down = down.max(t + burst + headroom);
                }
                // Shift and the burst cap may put the late attack well
                // beyond the first note of this chord.
                let mut peak = batch[0].1;
                for &(k, j) in batch {
                    if free[k as usize] > down {
                        down = free[k as usize];
                        peak = j;
                    }
                }
                let up = down + us(result.hold_ms) + headroom;
                for &(k, index) in batch {
                    free[k as usize] = up + us(result.key_gap_ms) + headroom;
                    if let Some(p) = &mut plan {
                        p.push(Deadline {
                            at: down,
                            intended,
                            edge: Edge::Press {
                                key: k,
                                index: index as u32,
                            },
                        });
                        p.push(Deadline {
                            at: up,
                            intended,
                            edge: Edge::Release(k),
                        });
                    }
                }
                if down - intended > result.late_us {
                    result.late_us = down - intended;
                    result.peak_index = peak;
                }
                released = released.max(up);
                cursor = down + if batches.peek().is_some() { burst } else { 0 };
                last = Some(down);
            }
        }
    }
    // A final Shift release follows every attack and cannot affect lateness.
}

/// Physical edge from the very same ideal plan used by the timing analyzer.
/// Times are absolute microseconds of the already prepared, encoded song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyDeadline {
    pub at_us: u64,
    pub code: u8,
    pub down: bool,
}

/// Export the existing timing calculation rather than create a second
/// note-to-key algorithm. The final Shift release is explicit. The input
/// must be the immutable prepared song and its accepted timing profile.
pub(super) fn key_deadlines(
    notes: &[Note],
    layout: &Layout,
    timing: Timing,
) -> Result<Vec<KeyDeadline>, &'static str> {
    let intervals_valid = match timing.choice {
        TimingChoice::Automatic => {
            (20..=200).contains(&timing.hold_ms)
                && (8..=100).contains(&timing.key_gap_ms)
                && timing.modifier_lead_ms <= 100
                && timing.burst_gap_ms <= 100
        }
        TimingChoice::Manual(manual) => {
            manual.validate().is_ok()
                && (1..=10_000).contains(&timing.hold_ms)
                && (2..=100).contains(&timing.key_gap_ms)
                && timing.modifier_lead_ms <= 10_000
                && timing.burst_gap_ms <= 10_000
                && timing.dispatch_checked
        }
    };
    if notes.is_empty()
        || notes.len() > pianino_midi::MAX_NOTES
        || !timing.fits()
        || !intervals_valid
        || !(1..=128).contains(&timing.max_notes_per_burst)
        || timing.jitter_ms > 60_000
    {
        return Err("Игровая партия или профиль не прошли проверку.");
    }
    let mut keys = Vec::with_capacity(notes.len());
    // Only validated scan codes below 64 are possible. Two masks
    // retain distinct shifted and unshifted identities exactly.
    let mut seen = [0u64; 2];
    let mut start = 0;
    for (i, note) in notes.iter().enumerate() {
        if note.start_us > 86_400_000_000
            || note.end_us > 86_400_000_000
            || note.end_us < note.start_us
            || (i > 0 && note.start_us < notes[i - 1].start_us)
        {
            return Err("Некорректное время музыкального события.");
        }
        if note.start_us != notes[start].start_us {
            start = i;
            seen = [0; 2];
        }
        let key = layout
            .get(note.pitch as usize)
            .copied()
            .flatten()
            .ok_or("Нет назначения клавиши.")?;
        if !matches!(key.code, 2..=13 | 16..=27 | 30..=41 | 43..=53) {
            return Err("Недопустимая музыкальная клавиша.");
        }
        let mask = &mut seen[usize::from(key.shift)];
        let bit = 1u64 << key.code;
        if *mask & bit != 0 {
            return Err("Повтор физической клавиши в одном аккорде.");
        }
        *mask |= bit;
        keys.push((start, key, i));
    }
    let mut calculated = timing;
    calculated.late_us = 0;
    calculated.shifts = 0;
    calculated.peak_index = 0;
    let mut plan = Vec::new();
    build(notes, &keys, 100, &mut calculated, Some(&mut plan));
    if calculated.late_us > 90_000 {
        return Err("Текущая раскладка не выдерживает исходный темп.");
    }
    // Match the existing dispatch simulator: release, modifier, attack.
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
    let mut shifted = false;
    let mut result = Vec::with_capacity(plan.len() + 1);
    for d in plan {
        let (code, down) = match d.edge {
            Edge::Release(key) => (key, false),
            Edge::Press { key, .. } => (key, true),
            Edge::Modifier => {
                shifted = !shifted;
                (0x2a, shifted)
            }
        };
        result.push(KeyDeadline {
            at_us: d.at,
            code,
            down,
        });
    }
    if shifted {
        let last = result.last().ok_or("Пустой план.")?.at_us;
        result.push(KeyDeadline {
            at_us: last,
            code: 0x2a,
            down: false,
        });
    }
    Ok(result)
}
