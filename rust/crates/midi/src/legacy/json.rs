//! SongDocumentCodec.Load/Prepare and the keyboard branch of PlaybackTimeline.
//! The keyboard projection is separate from the archived channel messages.
//! Unknown JSON is validated here and retained in the project's source bytes.
use super::{Attack, Event, ExecutionProfile, MusicWorkspace, Parsed, text};
use crate::{MAX_EVENTS, MAX_NOTES};
use reader::{Read, Reader};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

pub(crate) mod reader;
mod settings;
mod source;
pub(crate) mod sustain;
#[cfg(test)]
mod tests;

const DAY_MS: f64 = 86_400_000.0;
const REQUIRED: &[&str] = &[
    "Format",
    "Notes",
    "NormalDelayMs",
    "FastDelayMs",
    "SingleKeyHoldMs",
    "ChordInternalDelayMs",
    "MaxNotesPerBurst",
    "BurstGapMs",
    "Delays",
    "Mappings",
    "TimedNotes",
    "DurationMs",
    "TimingReferenceNormalMs",
];

#[cfg(test)]
fn parse(input: &str, version: &'static str) -> Result<Parsed, String> {
    load(input, version, None)
}

pub(super) fn load(
    input: &str,
    version: &'static str,
    fingerprint: Option<&mut [u8; 32]>,
) -> Result<Parsed, String> {
    read(input, version)?.prepare(version, fingerprint)
}

pub(super) fn editable(
    input: &str,
    version: &'static str,
) -> Result<Option<super::timing::EditableText>, String> {
    let doc = read(input, version)?;
    let draft = if doc.notes.is_empty() && doc.events.is_empty() && doc.plan.is_none() {
        Some(super::timing::EditableText {
            text: doc.notation.to_string(),
            rules: super::timing::Rules::from_legacy(
                doc.normal,
                doc.fast,
                doc.hold,
                &doc.delays,
                &doc.mappings,
            )?,
        })
    } else {
        None
    };
    let parsed = doc.prepare(version, None)?;
    if parsed.notes.is_empty() {
        return Err("Партия должна содержать от 1 до 250 000 нот".into());
    }
    super::tick(parsed.duration_ms)?;
    Ok(draft)
}

fn read<'a>(input: &'a str, version: &'static str) -> Result<Document<'a>, String> {
    if !matches!(version, "3.1" | "3.2") {
        return Err("Неизвестная версия JSON".into());
    }
    let mut reader = Reader::new(input);
    let doc = Document::read(&mut reader, version).map_err(|reason| {
        format!(
            "JSON{} (байт {}) — {reason}",
            reader.path,
            input.len() - reader.remaining()
        )
    })?;
    Ok(doc)
}

#[derive(Default)]
struct Document<'a> {
    notation: Cow<'a, str>,
    normal: u32,
    fast: u32,
    hold: u32,
    chord_delay: u32,
    burst_notes: u32,
    burst_gap: u32,
    reference: u32,
    duration: f64,
    delays: Vec<(char, u32)>,
    mappings: Vec<(char, char)>,
    notes: Vec<Attack>,
    events: Vec<Event>,
    profile: Option<ExecutionProfile>,
    workspace: Option<MusicWorkspace>,
    plan: Option<sustain::Plan>,
    adapted: bool,
    octave: i8,
}

impl<'a> Document<'a> {
    fn read(r: &mut Reader<'a>, version: &str) -> Read<Self> {
        let mut doc = Self::default();
        let mut has_events = false;
        r.object(REQUIRED, |r, key| {
            match key {
                "Format" => {
                    if r.string()? != version {
                        return Err("Версия в заголовке и в документе не совпадает");
                    }
                }
                "Notes" => doc.notation = r.string()?,
                "NormalDelayMs" => doc.normal = r.int(1, 3_600_000)? as u32,
                "FastDelayMs" => doc.fast = r.int(1, 3_600_000)? as u32,
                "SingleKeyHoldMs" => doc.hold = r.int(1, 10_000)? as u32,
                "TimingReferenceNormalMs" => doc.reference = r.int(1, 3_600_000)? as u32,
                "ChordInternalDelayMs" => doc.chord_delay = r.int(0, 10_000)? as u32,
                "MaxNotesPerBurst" => doc.burst_notes = r.int(1, 128)? as u32,
                "BurstGapMs" => doc.burst_gap = r.int(0, 10_000)? as u32,
                "DurationMs" => doc.duration = time(r)?,
                "Delays" => r.array(|r| {
                    if doc.delays.len() >= 65_536 {
                        return Err("Слишком много задержек");
                    }
                    let mut delay = ('\0', 0);
                    r.object(&["Character", "Milliseconds"], |r, name| {
                        match name {
                            "Character" => delay.0 = character(r)?,
                            "Milliseconds" => delay.1 = r.int(0, 3_600_000)? as u32,
                            _ => r.skip(3)?,
                        }
                        Ok(())
                    })?;
                    doc.delays.push(delay);
                    Ok(())
                })?,
                "Mappings" => r.array(|r| {
                    if doc.mappings.len() >= 512 {
                        return Err("Слишком много замен");
                    }
                    let mut mapping = ('\0', '\0');
                    r.object(&["From", "To"], |r, name| {
                        match name {
                            "From" => mapping.0 = text::normalize(character(r)?),
                            "To" => mapping.1 = text::normalize(character(r)?),
                            _ => r.skip(3)?,
                        }
                        Ok(())
                    })?;
                    doc.mappings.push(mapping);
                    Ok(())
                })?,
                "TimedNotes" => r.array(|r| {
                    if doc.notes.len() >= MAX_NOTES {
                        return Err("Слишком много нот");
                    }
                    doc.notes.push(attack(r)?);
                    Ok(())
                })?,
                "MidiEvents" => {
                    has_events = true;
                    r.array(|r| {
                        if doc.events.len() >= MAX_EVENTS {
                            return Err("Слишком много MIDI-сообщений");
                        }
                        doc.events.push(event(r)?);
                        Ok(())
                    })?;
                }
                "MidiSourceName" => {
                    if r.string()?.encode_utf16().count() > 2048 {
                        return Err("Слишком длинное имя исходного MIDI");
                    }
                }
                "MidiImportWarnings" => {
                    let mut count = 0;
                    r.array(|r| {
                        count += 1;
                        if count > 256 || r.string()?.encode_utf16().count() > 8192 {
                            return Err("Превышен лимит предупреждений MIDI");
                        }
                        Ok(())
                    })?;
                }
                "KeyboardSkippedNoteCount"
                | "KeyboardOctaveFoldedNoteCount"
                | "KeyboardRegisterChangedNoteCount"
                | "KeyboardMergedUnisonCount"
                | "KeyboardZeroLengthNoteCount" => {
                    r.int(0, 1_000_000)?;
                }
                "KeyboardOctaveOffset" => {
                    doc.octave = r.int(-3, 3)? as i8;
                }
                "KeyboardAdaptationVersion" => {
                    doc.adapted = r.int(0, 1)? == 1;
                }
                "ExecutionProfile" => {
                    if !r.null() {
                        doc.profile = Some(settings::profile(r)?);
                    }
                }
                "MusicWorkspace" => {
                    if !r.null() {
                        doc.workspace = Some(settings::workspace(r)?);
                    }
                }
                "MajesticSustain" => {
                    if !r.null() {
                        doc.plan = Some(sustain::read(r)?);
                    }
                }
                _ => r.skip(1)?,
            }
            Ok(())
        })?;
        r.finish()?;
        if version == "3.2" && !has_events {
            return Err("В документе 3.2 отсутствует поле MidiEvents");
        }
        Ok(doc)
    }

    fn prepare(
        mut self,
        version: &'static str,
        fingerprint: Option<&mut [u8; 32]>,
    ) -> Result<Parsed, String> {
        let settings = [
            self.hold,
            self.chord_delay,
            self.burst_notes,
            self.burst_gap,
        ];
        if self.notes.is_empty() {
            if self.plan.is_some() {
                return Err("Для MajesticSustain нет партии TimedNotes".into());
            }
            if !self.events.is_empty() {
                return Err(
                    "В документе есть MidiEvents, но нет клавишной партии TimedNotes".into(),
                );
            }
            let mut parsed = text::compile(
                version,
                &self.notation,
                self.normal,
                self.fast,
                self.hold,
                &self.delays,
                &self.mappings,
            )?;
            parsed.profile = self.profile;
            parsed.workspace = self.workspace;
            if let Some(out) = fingerprint {
                *out = super::fingerprint::notation(&parsed, settings);
            }
            return Ok(parsed);
        }
        text::validate(&self.delays, &self.mappings)?;
        // Match the codec's 1 µs tolerance for decimal serialization. Inputs
        // are finite. A stable sort preserves message order at the same time.
        if self
            .notes
            .iter()
            .any(|n| n.start_ms + n.duration_ms > self.duration + 0.001)
        {
            return Err("Нота TimedNotes выходит за границы DurationMs".into());
        }
        if self
            .events
            .iter()
            .any(|e| e.time_ms > self.duration + 0.001)
        {
            return Err("Сообщение MidiEvents выходит за границы DurationMs".into());
        }
        self.notes.sort_by(|a, b| {
            a.start_ms
                .partial_cmp(&b.start_ms)
                .unwrap()
                .then(a.pitch.cmp(&b.pitch))
        });
        self.events
            .sort_by(|a, b| a.time_ms.partial_cmp(&b.time_ms).unwrap());
        if notation(&self.notes) != self.notation {
            return Err("Текст Notes не соответствует точной партии TimedNotes".into());
        }
        let scale = f64::from(self.normal) / f64::from(self.reference);
        // The old duplicate check scales the sorted source notes, before
        // playback mappings or sustain revalidation can change them.
        if let Some(out) = fingerprint {
            *out = super::fingerprint::digest(
                &self.notes,
                self.duration,
                scale,
                settings,
                self.profile.as_ref(),
            );
        }
        let provenance = sustain::check(&mut self)?;
        // Resolve each original once. A->B and B->C is not A->C. The
        // original MidiEvents remain on the source clock, without remapping.
        let mappings: HashMap<_, _> = self.mappings.into_iter().collect();
        let mut duration_ms = self.duration * scale;
        for note in &mut self.notes {
            if let Some(&target) = mappings.get(&note.character) {
                note.character = target;
                note.pitch = text::pitch(target).ok_or("Неизвестная клавиша замены")?;
            }
            note.start_ms *= scale;
            note.duration_ms *= scale;
            duration_ms = duration_ms.max(note.start_ms + note.duration_ms);
        }
        if duration_ms > DAY_MS {
            return Err("Партия при выбранной скорости дольше суток".into());
        }
        Ok(Parsed {
            version,
            notation_only: false,
            notes: self.notes,
            events: self.events,
            profile: self.profile,
            workspace: self.workspace,
            sustain: provenance.verified,
            sustain_invalid: provenance.invalid,
            sustain_removed: provenance.removed,
            duration_ms,
        })
    }
}

fn time(r: &mut Reader<'_>) -> Read<f64> {
    let value = r.real()?;
    if !(0.0..=DAY_MS).contains(&value) {
        return Err("Время за пределами 24 часов");
    }
    Ok(value)
}

pub(crate) fn character(r: &mut Reader<'_>) -> Read<char> {
    let s = r.string()?;
    let mut chars = s.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.len_utf16() == 1 => Ok(c),
        _ => Err("Ожидается один символ UTF-16"),
    }
}

pub(crate) fn attack(r: &mut Reader<'_>) -> Read<Attack> {
    let mut note = Attack {
        start_ms: 0.,
        duration_ms: 0.,
        pitch: 0,
        velocity: 0,
        character: '\0',
    };
    r.object(
        &[
            "StartMs",
            "DurationMs",
            "MidiNoteNumber",
            "Velocity",
            "Character",
        ],
        |r, key| {
            match key {
                "StartMs" => note.start_ms = time(r)?,
                "DurationMs" => note.duration_ms = time(r)?,
                "MidiNoteNumber" => note.pitch = r.int(36, 96)? as u8,
                "Velocity" => note.velocity = r.int(1, 127)? as u8,
                "Character" => note.character = text::normalize(character(r)?),
                _ => r.skip(3)?,
            }
            Ok(())
        },
    )?;
    if note.duration_ms <= 0. || note.start_ms + note.duration_ms > DAY_MS {
        return Err("Недопустимая длительность ноты");
    }
    if text::pitch(note.character) != Some(note.pitch) {
        return Err("Клавиша Character не соответствует высоте MidiNoteNumber");
    }
    Ok(note)
}

fn event(r: &mut Reader<'_>) -> Read<Event> {
    let mut e = Event {
        time_ms: 0.,
        status: 0,
        data1: 0,
        data2: 0,
        track_index: -1,
    };
    r.object(&["TimeMs", "Status", "Data1", "Data2"], |r, key| {
        match key {
            "TimeMs" => e.time_ms = time(r)?,
            "Status" => e.status = r.int(0x80, 0xef)? as u8,
            "Data1" => e.data1 = r.int(0, 127)? as u8,
            "Data2" => e.data2 = r.int(0, 127)? as u8,
            "TrackIndex" => e.track_index = r.int(-1, 9999)?,
            _ => r.skip(3)?,
        }
        Ok(())
    })?;
    if matches!(e.status >> 4, 12 | 13) && e.data2 != 0 {
        return Err("У однобайтового MIDI-сообщения Data2 должен быть равен нулю");
    }
    Ok(e)
}

// BuildTimedNotation, after the codec's ordering by onset and pitch.
// Deduplicate characters, *not* pitches. Different physical keys may
// represent the same pitch at natural semitones and the top of the range.
pub(crate) fn notation(notes: &[Attack]) -> String {
    let mut result = String::with_capacity(notes.len());
    let mut seen = HashSet::new();
    let mut keys = String::new();
    for group in notes.chunk_by(|a, b| a.start_ms == b.start_ms) {
        if let [single] = group {
            result.push(single.character);
            continue;
        }
        seen.clear();
        keys.clear();
        for n in group {
            if seen.insert(n.character) {
                keys.push(n.character);
            }
        }
        if seen.len() > 1 {
            result.push('[');
        }
        result.push_str(&keys);
        if seen.len() > 1 {
            result.push(']');
        }
    }
    result
}
