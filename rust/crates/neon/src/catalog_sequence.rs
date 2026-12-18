//! Pure Online Sequencer `.sequence` decoding. Preserve the source bytes and
//! the exact double-precision clock independently of any playable projection.
//!
//! Reference: final 3.18.7 `OnlineSequencerImporter.cs`, SHA-256
//! 4903b658b548b7de1f1aa01605b189580686e7bf0cbda7ffddcb95d31618aa80.
//! Its regression source is 66ae8e323413f1c45d735bbe96308db86615e7ee8a5899361ac02495aa2b9378.
//! Both files in the verified base archive already match the final overlay
//! manifest. No HTML, network, document publication or audio happens here.

use std::fmt;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[path = "catalog_sequence/proto.rs"]
mod proto;
#[path = "catalog_sequence/timeline.rs"]
mod timeline;

#[cfg(test)]
#[path = "catalog_sequence/tests.rs"]
mod tests;

pub const MAX_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_NOTES: usize = 500_000;
pub const MAX_MARKERS: usize = 100_000;
pub const MAX_DURATION_MS: f64 = 86_400_000.;

/// A provider result, not an editable or playable `Project`. Downstream limits
/// must be checked separately; exceeding one never truncates these notes.
#[derive(Debug, Clone, PartialEq)]
pub struct Sequence {
    pub original: Arc<[u8]>,
    pub base_bpm: u16,
    /// Every sounding melodic source attack, before keyboard octave folding
    /// and simultaneous-unison merging. Stable source order breaks onset ties.
    pub notes: Vec<Note>,
    /// The legacy synthetic stream, including channel 9. These are musical
    /// voices, not General MIDI percussion; do not rewrite the archived stream
    /// to satisfy a piano renderer. Releases precede attacks at equal times.
    pub events: Vec<Event>,
    pub duration_ms: f64,
    pub stats: Stats,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Note {
    pub start_ms: f64,
    pub duration_ms: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub source_index: u32,
    pub instrument: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Event {
    pub time_ms: f64,
    pub status: u8,
    pub data1: u8,
    pub data2: u8,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub source_notes: u32,
    pub markers: u32,
    pub melodic_notes: u32,
    pub drums: u32,
    pub annotations: u32,
    pub muted: u32,
    pub zero_length: u32,
    pub microtones: u32,
    pub has_stack: bool,
    pub unsupported_markers: bool,
}

/// The same ordered disclosures as the reference importer. Counts remain
/// available even when a caller renders its own localized wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    Filtered {
        drums: u32,
        annotations: u32,
        muted: u32,
        zero_length: u32,
    },
    Microtones(u32),
    Stack,
    UnsupportedMarkers,
    TempoMap {
        melodic_notes: u32,
    },
}

impl Stats {
    pub fn warnings(self) -> Vec<Warning> {
        let mut out = Vec::with_capacity(5);
        if self.drums != 0 || self.annotations != 0 || self.muted != 0 || self.zero_length != 0 {
            out.push(Warning::Filtered {
                drums: self.drums,
                annotations: self.annotations,
                muted: self.muted,
                zero_length: self.zero_length,
            });
        }
        if self.microtones != 0 {
            out.push(Warning::Microtones(self.microtones));
        }
        if self.has_stack {
            out.push(Warning::Stack);
        }
        if self.unsupported_markers {
            out.push(Warning::UnsupportedMarkers);
        }
        out.push(Warning::TempoMap {
            melodic_notes: self.melodic_notes,
        });
        out
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Filtered { drums, annotations, muted, zero_length } => write!(f,
                "Источник: ударные — {drums}, аннотации — {annotations}, беззвучные — {muted}, нулевой длины — {zero_length}. В клавиатурную партию включены звучащие мелодические ноты."),
            Self::Microtones(n) => write!(f, "Микротональная настройка округлена до ближайшего полутона: {n} нот."),
            Self::Stack => f.write_str("Слои эффектов Stack не создают дополнительные клавиши; импортированы ноты самой партитуры."),
            Self::UnsupportedMarkers => f.write_str("Звуковые эффекты и прочие маркеры сайта не воспроизводятся клавиатурой."),
            Self::TempoMap { melodic_notes } => write!(f, "Online Sequencer: {melodic_notes} мелодических нот; карта темпа сохранена."),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoFailure {
    FieldCount,
    Tag,
    UnsupportedWire,
    WrongWire,
    Length,
    Truncated,
    VarintOverflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    Empty,
    TooLarge,
    Protobuf { offset: usize, kind: ProtoFailure },
    TooManyNotes,
    TooManyMarkers,
    InvalidNote,
    InvalidMarker,
    InvalidSettings,
    InvalidTempoMarker,
    TooLong,
    PitchRange,
    NoMelody,
    TooManyOverlaps,
}

impl Error {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cancelled => "Подготовка композиции отменена.",
            Self::Empty => "Файл .sequence пуст.",
            Self::TooLarge => "Файл .sequence превышает 32 МБ.",
            Self::Protobuf { kind, .. } => match kind {
                ProtoFailure::FieldCount => "Слишком много полей .sequence.",
                ProtoFailure::Tag => "Некорректное поле protobuf.",
                ProtoFailure::UnsupportedWire => "Неподдерживаемое поле protobuf.",
                ProtoFailure::WrongWire => "Неверный тип поля .sequence.",
                ProtoFailure::Length => "Недопустимая длина поля .sequence.",
                ProtoFailure::Truncated => "Оборванный файл .sequence.",
                ProtoFailure::VarintOverflow => "Переполнение protobuf.",
            },
            Self::TooManyNotes => "В композиции больше 500 000 нот.",
            Self::TooManyMarkers => "Слишком много маркеров композиции.",
            Self::InvalidNote => "В .sequence обнаружена некорректная нота.",
            Self::InvalidMarker => "В .sequence обнаружен некорректный маркер.",
            Self::InvalidSettings => {
                "Некорректный темп, громкость или настройки инструмента .sequence."
            }
            Self::InvalidTempoMarker => "Темп маркера находится вне диапазона 10–999 BPM.",
            Self::TooLong => "Композиция длиннее 24 часов.",
            Self::PitchRange => {
                "Высота ноты с учётом настройки инструмента выходит за диапазон MIDI."
            }
            Self::NoMelody => "В композиции нет звучащих мелодических нот для клавиатуры.",
            Self::TooManyOverlaps => {
                "Более 16 перекрывающихся нот одной высоты: необходима отдельная адаптация этой композиции."
            }
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())?;
        if let Self::Protobuf { offset, .. } = self {
            write!(f, " Байт {offset}.")?;
        }
        Ok(())
    }
}
impl std::error::Error for Error {}

fn check(cancel: &AtomicBool) -> Result<(), Error> {
    if cancel.load(Ordering::Relaxed) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}

/// Decode without network access or side effects. Cancellation is checked
/// during protobuf scanning, the column clock and note/event construction.
pub fn decode(original: Arc<[u8]>, cancel: &AtomicBool) -> Result<Sequence, Error> {
    check(cancel)?;
    if original.is_empty() {
        return Err(Error::Empty);
    }
    if original.len() > MAX_BYTES {
        return Err(Error::TooLarge);
    }
    let parsed = proto::parse(&original, cancel)?;
    let (base_bpm, notes, events, duration_ms, stats) = timeline::build(parsed, cancel)?;
    check(cancel)?;
    Ok(Sequence {
        original,
        base_bpm,
        notes,
        events,
        duration_ms,
        stats,
    })
}
