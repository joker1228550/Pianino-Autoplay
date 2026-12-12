//! Offline pulse scheduler. One global Shift state, independent key releases.
//! This models the plan, not the OS, receiver latency or accepted game input.
use super::Layout;
use pianino_midi::Note;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Profile {
    /// Minimum hold/gap/lead 20/8/2 ms, with a 2 ms timer margin.
    #[default]
    Preparation,
    /// Fixed reliable input additionally reserves a gap between bursts.
    Reliable,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Timing {
    pub late_us: u64,
    pub peak_index: usize,
    pub conflicts: usize,
    pub shifts: usize,
    pub collisions: usize,
    pub hold_ms: u16,
}
impl Timing {
    pub fn fits(self) -> bool {
        self.late_us <= 90_000 && self.collisions == 0
    }
}
pub fn analyze(
    notes: &[Note],
    layout: &Layout,
    speed: u16,
    profile: Profile,
) -> Result<Timing, &'static str> {
    if !(2..=400).contains(&speed) || notes.len() > pianino_midi::MAX_NOTES {
        return Err("Проверьте темп и число нот");
    }
    let reliable = profile == Profile::Reliable;
    let mut result = Timing {
        hold_ms: 20,
        ..Timing::default()
    };
    let mut free = [0_u64; 256];
    let mut previous = [None; 256];
    let mut seen = [0_usize; 512];
    let (mut cursor, mut released, mut modifier) = (0, 0, 0);
    let mut last = None;
    let mut shifted = false;
    let mut i = 0;
    let mut group = Vec::with_capacity(128);
    while i < notes.len() {
        let start = i;
        let at = notes[i].start_us;
        if at > 86_400_000_000 || (i > 0 && at < notes[i - 1].start_us) {
            return Err("Проверьте порядок и время нот");
        }
        group.clear();
        while i < notes.len() && notes[i].start_us == at {
            let n = &notes[i];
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
                result.conflicts += 1
            }
            previous[k] = Some((n.pitch, n.end_us));
            let slot = k * 2 + key.shift as usize;
            if seen[slot] == start + 1 {
                result.collisions += 1
            } else {
                seen[slot] = start + 1;
                group.push((k, key.shift, i))
            }
            i += 1;
        }
        let intended = at * 100 / u64::from(speed);
        for high in [shifted, !shifted] {
            if !group.iter().any(|p| p.1 == high) {
                continue;
            }
            if shifted != high {
                modifier = cursor.max(released).max(intended.saturating_sub(4_000)) + 4_000;
                shifted = high;
                result.shifts += 1;
            }
            let mut down = intended.max(cursor).max(modifier);
            if reliable && let Some(t) = last {
                down = down.max(t + 6_000)
            }
            let mut peak = start;
            for &(k, mode, j) in &group {
                if mode == high && free[k] > down {
                    down = free[k];
                    peak = j;
                }
            }
            let up = down + 22_000;
            for &(k, mode, _) in &group {
                if mode == high {
                    free[k] = up + if reliable { 22_000 } else { 10_000 }
                }
            }
            if down - intended > result.late_us {
                result.late_us = down - intended;
                result.peak_index = peak
            }
            released = released.max(up);
            cursor = down;
            last = Some(down);
        }
    }
    Ok(result)
}
