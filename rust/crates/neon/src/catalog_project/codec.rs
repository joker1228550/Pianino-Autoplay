use super::{TOO_LARGE, check, projection::Projection};
use pianino_midi::project_file::sha256;
use pianino_neon::{catalog::SourceId, catalog_sequence::Sequence};
use std::{
    fmt::{self, Write},
    sync::atomic::AtomicBool,
};

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

// Enforce the existing source-file cap while building, before a huge decimal
// MIDI array or base64 string could allocate an unbounded temporary buffer.
pub(super) struct Json {
    pub(super) text: String,
}
impl Write for Json {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        if value.len() > pianino_midi::MAX_FILE_BYTES - self.text.len() {
            return Err(fmt::Error);
        }
        self.text.push_str(value);
        Ok(())
    }
}
impl Json {
    pub(super) fn raw(&mut self, value: &str) -> Result<(), String> {
        self.write_str(value).map_err(|_| TOO_LARGE.into())
    }
    pub(super) fn quoted(&mut self, value: &str) -> Result<(), String> {
        self.raw("\"")?;
        for c in value.chars() {
            match c {
                '"' => self.raw("\\\"")?,
                '\\' => self.raw("\\\\")?,
                '\n' => self.raw("\\n")?,
                '\r' => self.raw("\\r")?,
                '\t' => self.raw("\\t")?,
                c if c <= '\u{1f}' => write!(self, "\\u{:04x}", c as u32).map_err(|_| TOO_LARGE)?,
                c => self.write_char(c).map_err(|_| TOO_LARGE)?,
            }
        }
        self.raw("\"")
    }
    pub(super) fn base64(&mut self, bytes: &[u8], cancel: &AtomicBool) -> Result<(), String> {
        let encoded_len = bytes.len().div_ceil(3) * 4;
        if encoded_len + 2 > pianino_midi::MAX_FILE_BYTES - self.text.len() {
            return Err(TOO_LARGE.into());
        }
        self.raw("\"")?;
        for (i, chunk) in bytes.chunks(3).enumerate() {
            if i & 4095 == 0 {
                check(cancel)?;
            }
            let a = chunk[0];
            let b = chunk.get(1).copied().unwrap_or(0);
            let c = chunk.get(2).copied().unwrap_or(0);
            let block = [
                ALPHABET[usize::from(a >> 2)],
                ALPHABET[usize::from((a & 3) << 4 | b >> 4)],
                if chunk.len() > 1 {
                    ALPHABET[usize::from((b & 15) << 2 | c >> 6)]
                } else {
                    b'='
                },
                if chunk.len() > 2 {
                    ALPHABET[usize::from(c & 63)]
                } else {
                    b'='
                },
            ];
            self.raw(std::str::from_utf8(&block).unwrap())?;
        }
        self.raw("\"")
    }
}

pub(super) fn document(
    source: &Sequence,
    projection: &Projection,
    url: &str,
    id: &str,
    warnings: &[String],
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let mut out = Json {
        text: String::new(),
    };
    out.raw("Version: 3.2\n{\"Format\":\"3.2\",\"Notes\":")?;
    out.quoted(&projection.notation)?;
    out.raw(",\"NormalDelayMs\":200,\"FastDelayMs\":100,\"SingleKeyHoldMs\":25,\"ChordInternalDelayMs\":8,\"MaxNotesPerBurst\":5,\"BurstGapMs\":15,\"Delays\":[],\"Mappings\":[],\"TimingReferenceNormalMs\":200,\"TimedNotes\":[")?;
    for (i, note) in projection.notes.iter().enumerate() {
        if i & 1023 == 0 {
            check(cancel)?;
        }
        if i != 0 {
            out.raw(",")?;
        }
        // Stable ordinal DTO order, matching the final 3.18.7 writer. Rust's
        // shortest f64 formatting round-trips every stored binary timestamp.
        out.raw("{\"Character\":")?;
        out.quoted(&note.character.to_string())?;
        write!(
            out,
            ",\"DurationMs\":{},\"MidiNoteNumber\":{},\"StartMs\":{},\"Velocity\":{}}}",
            note.duration_ms, note.pitch, note.start_ms, note.velocity
        )
        .map_err(|_| TOO_LARGE)?;
    }
    out.raw("],\"MidiEvents\":[")?;
    for (i, event) in source.events.iter().enumerate() {
        if i & 1023 == 0 {
            check(cancel)?;
        }
        if i != 0 {
            out.raw(",")?;
        }
        write!(
            out,
            "{{\"Data1\":{},\"Data2\":{},\"Status\":{},\"TimeMs\":{},\"TrackIndex\":-1}}",
            event.data1, event.data2, event.status, event.time_ms
        )
        .map_err(|_| TOO_LARGE)?;
    }
    write!(out, "],\"DurationMs\":{},\"KeyboardSkippedNoteCount\":0,\"KeyboardOctaveOffset\":{},\"KeyboardAdaptationVersion\":1,\"KeyboardOctaveFoldedNoteCount\":{},\"KeyboardRegisterChangedNoteCount\":{},\"KeyboardMergedUnisonCount\":{},\"KeyboardZeroLengthNoteCount\":{},\"MidiSourceName\":",
        projection.duration_ms, projection.octave, projection.folded, projection.changed_register,
        projection.merged_unisons, projection.zero_length).map_err(|_| TOO_LARGE)?;
    out.quoted(&format!("online-sequencer-{id}.sequence"))?;
    out.raw(",\"MidiImportWarnings\":[")?;
    for (i, warning) in warnings.iter().enumerate() {
        if i != 0 {
            out.raw(",")?;
        }
        out.quoted(warning)?;
    }
    out.raw("],\"MusicWorkspace\":null,\"ExecutionProfile\":null,\"MajesticSustain\":null,\"PianinoCatalogSource\":{\"Version\":1,\"Provider\":")?;
    out.quoted(SourceId::OnlineSequencer.as_str())?;
    out.raw(",\"Url\":")?;
    out.quoted(url)?;
    out.raw(",\"Sha256\":\"")?;
    check(cancel)?;
    for byte in sha256(&source.original) {
        write!(out, "{byte:02x}").map_err(|_| TOO_LARGE)?;
    }
    out.raw("\",\"Data\":")?;
    out.base64(&source.original, cancel)?;
    out.raw("}}\n")?;
    Ok(out.text.into_bytes())
}

pub(super) fn unbase64(text: &str) -> Result<ArcBytes, &'static str> {
    const BAD: &str = "Повреждён base64 исходного .sequence.";
    if text.is_empty()
        || !text.len().is_multiple_of(4)
        || text.len() > pianino_neon::catalog_sequence::MAX_BYTES.div_ceil(3) * 4
    {
        return Err(BAD);
    }
    let value = |b| match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(BAD),
    };
    let mut out =
        Vec::with_capacity((text.len() / 4 * 3).min(pianino_neon::catalog_sequence::MAX_BYTES));
    for (i, block) in text.as_bytes().chunks_exact(4).enumerate() {
        let last = (i + 1) * 4 == text.len();
        let a = value(block[0])?;
        let b = value(block[1])?;
        out.push(a << 2 | b >> 4);
        match (block[2], block[3]) {
            (b'=', b'=') if last && b & 15 == 0 => (),
            (c, b'=') if last => {
                let c = value(c)?;
                if c & 3 != 0 {
                    return Err(BAD);
                }
                out.push(b << 4 | c >> 2);
            }
            (c, d) => {
                let c = value(c)?;
                let d = value(d)?;
                out.extend([b << 4 | c >> 2, c << 6 | d]);
            }
        }
        if out.len() > pianino_neon::catalog_sequence::MAX_BYTES {
            return Err(BAD);
        }
    }
    Ok(out.into())
}

type ArcBytes = std::sync::Arc<[u8]>;
