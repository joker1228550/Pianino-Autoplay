use super::{INVALID, check};
use pianino_midi::legacy::Attack;
use pianino_neon::catalog_sequence::{self, Event, Sequence};
use std::{collections::HashMap, collections::VecDeque, sync::atomic::AtomicBool};

const SYMBOLS: &str = "1!2\"34¤5%6&78(9)0qQwWeErtTyYuiIoOpPasSdDfgGhHjJklLzZxcCvVbBnm";

pub(super) struct Projection {
    pub notes: Vec<Attack>,
    pub notation: String,
    pub octave: i8,
    pub duration_ms: f64,
    pub folded: usize,
    pub changed_register: usize,
    pub merged_unisons: usize,
    pub zero_length: usize,
}

impl Projection {
    pub fn warning(&self, native_notes: usize) -> Option<String> {
        if self.changed_register == 0 && self.merged_unisons == 0 && self.zero_length == 0 {
            return None;
        }
        let mut summary = format!(
            "Клавиатурная адаптация: {native_notes} исходных нот → {} нажатий; перенос за пределами диапазона по октавам — {}; всего нот с изменённым регистром — {}; объединено одновременных унисонов — {}.",
            self.notes.len(),
            self.folded,
            self.changed_register,
            self.merged_unisons
        );
        if self.zero_length != 0 {
            summary.push_str(&format!(
                " Ноты нулевой длительности воспроизводятся короткими импульсами: {}.",
                self.zero_length
            ));
        }
        Some(summary)
    }
}

// MidiImporter.ComputeAutoOctaveOffset: minimize boundary clipping, then the
// absolute movement. Iterating -3..3 retains the reference's negative tie.
fn auto_octave(minimum: i32, maximum: i32) -> i8 {
    let (mut best, mut clipping) = (0i32, i32::MAX);
    for shift in -3i32..=3 {
        let loss = (36 - (minimum + shift * 12)).max(0) + ((maximum + shift * 12) - 96).max(0);
        if loss < clipping || (loss == clipping && shift.abs() < best.abs()) {
            best = shift;
            clipping = loss;
        }
    }
    best as i8
}

pub(super) fn build(sequence: &Sequence, cancel: &AtomicBool) -> Result<Projection, String> {
    check(cancel)?;
    if sequence.original.is_empty()
        || sequence.original.len() > catalog_sequence::MAX_BYTES
        || sequence.notes.is_empty()
        || sequence.notes.len() > catalog_sequence::MAX_NOTES
        || sequence.events.len() != sequence.notes.len() * 2
        || sequence.events.len() > pianino_midi::MAX_EVENTS
        || !sequence.duration_ms.is_finite()
        || !(0. ..=catalog_sequence::MAX_DURATION_MS).contains(&sequence.duration_ms)
    {
        return Err(INVALID.into());
    }
    let low = sequence
        .notes
        .iter()
        .map(|n| i32::from(n.pitch))
        .min()
        .ok_or(INVALID)?;
    let high = sequence
        .notes
        .iter()
        .map(|n| i32::from(n.pitch))
        .max()
        .ok_or(INVALID)?;
    let octave = auto_octave(low, high);
    let keys: Vec<char> = SYMBOLS.chars().collect();
    let mut out = Projection {
        notes: Vec::with_capacity(sequence.notes.len()),
        notation: String::new(),
        octave,
        duration_ms: sequence.duration_ms,
        folded: 0,
        changed_register: 0,
        merged_unisons: 0,
        zero_length: 0,
    };
    let mut pending: HashMap<(u8, u8), VecDeque<&Event>> = HashMap::new();
    let mut attacks = 0;
    let mut previous = 0.;
    for message in &sequence.events {
        check(cancel)?;
        if !message.time_ms.is_finite()
            || message.time_ms < previous
            || message.time_ms > sequence.duration_ms
            || message.data1 > 127
            || message.data2 > 127
            || !matches!(message.status >> 4, 8 | 9)
        {
            return Err(INVALID.into());
        }
        previous = message.time_ms;
        let key = (message.status & 15, message.data1);
        if message.status >> 4 == 9 && message.data2 > 0 {
            pending.entry(key).or_default().push_back(message);
            attacks += 1;
            continue;
        }
        let onset = pending
            .get_mut(&key)
            .and_then(VecDeque::pop_front)
            .ok_or(INVALID)?;
        let shifted = i32::from(onset.data1) + i32::from(octave) * 12;
        let mut pitch = shifted;
        while pitch < 36 {
            pitch += 12;
        }
        while pitch > 96 {
            pitch -= 12;
        }
        if pitch != shifted {
            out.folded += 1;
        }
        if pitch != i32::from(onset.data1) {
            out.changed_register += 1;
        }
        // Pair the actual event times, not SourceNote.Duration: subtraction
        // itself is part of the legacy double-precision keyboard clock.
        let duration = message.time_ms - onset.time_ms;
        if duration < 0. {
            return Err(INVALID.into());
        }
        if duration == 0. {
            out.zero_length += 1;
        }
        out.notes.push(Attack {
            start_ms: onset.time_ms,
            duration_ms: duration.max(1.),
            pitch: pitch as u8,
            velocity: onset.data2,
            character: keys[pitch as usize - 36],
        });
    }
    if attacks != sequence.notes.len()
        || attacks != out.notes.len()
        || pending.values().any(|q| !q.is_empty())
    {
        return Err(INVALID.into());
    }
    out.notes.sort_by(|a, b| {
        a.start_ms
            .partial_cmp(&b.start_ms)
            .unwrap()
            .then(a.pitch.cmp(&b.pitch))
    });
    check(cancel)?;
    let mut unique: Vec<Attack> = Vec::with_capacity(out.notes.len().min(pianino_midi::MAX_NOTES));
    for group in out
        .notes
        .chunk_by(|a, b| a.start_ms == b.start_ms && a.pitch == b.pitch)
    {
        check(cancel)?;
        if unique.len() == pianino_midi::MAX_NOTES {
            return Err("Клавиатурная партия содержит больше 250 000 нажатий после адаптации. Исходный .sequence остаётся доступен; партия не усечена.".into());
        }
        let mut note = group[0].clone();
        for other in &group[1..] {
            note.duration_ms = note.duration_ms.max(other.duration_ms);
            note.velocity = note.velocity.max(other.velocity);
        }
        out.duration_ms = out.duration_ms.max(note.start_ms + note.duration_ms);
        unique.push(note);
    }
    if out.duration_ms > catalog_sequence::MAX_DURATION_MS {
        return Err("Клавиатурная адаптация превышает 24 часа.".into());
    }
    out.merged_unisons = out.notes.len() - unique.len();
    out.notes = unique;
    for group in out.notes.chunk_by(|a, b| a.start_ms == b.start_ms) {
        check(cancel)?;
        if group.len() > 1 {
            out.notation.push('[');
        }
        // This canonical 61-key map has one unique character per pitch.
        for note in group {
            out.notation.push(note.character);
        }
        if group.len() > 1 {
            out.notation.push(']');
        }
    }
    Ok(out)
}
