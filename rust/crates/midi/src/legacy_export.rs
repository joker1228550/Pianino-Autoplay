//! Write a keyboard score back into its own 3.1/3.2 SongDocument.
//! Preserve the original speed, mappings, independent MIDI timeline and
//! extension values. Editor history and grid settings live in .pianino.
//! No edits means a byte-for-byte copy, even for earlier text formats.
use crate::{
    MAX_FILE_BYTES, Project,
    legacy::{
        self, Attack,
        json::{self, reader::Reader},
        text::{normalize, pitch},
    },
    project_file,
};
use std::{collections::BTreeMap, ops::Range, path::Path};

mod sustain;

const NO_TIMING: &str = "У текстовой партии нет TimedNotes для правок. Сохраните проект .pianino";
const ORDER: &str =
    "При повторном чтении меняется порядок, время или состав нот. Сохраните проект .pianino";
const TOO_LARGE: &str = "Файл с правками превышает 32 МБ. Сохраните проект .pianino";

struct Source<'a> {
    // The reader has validated all these spans before Project::open succeeds.
    notes: Vec<(&'a str, Attack)>,
    marker: Option<&'a str>,
    null_marker: Option<Range<usize>>,
    replacements: Vec<(&'static str, Range<usize>)>,
    normal: f64,
    reference: f64,
    duration: f64,
    mappings: BTreeMap<char, char>,
}

impl<'a> Source<'a> {
    fn read(input: &'a str) -> Result<Self, &'static str> {
        let (_, body) = input.split_once(['\n', '\r']).ok_or(NO_TIMING)?;
        let mut r = Reader::new(body);
        let mut src = Self {
            notes: Vec::new(),
            replacements: Vec::new(),
            marker: None,
            null_marker: None,
            normal: 0.,
            reference: 0.,
            duration: 0.,
            mappings: BTreeMap::new(),
        };
        let fields = ["Notes", "TimedNotes", "DurationMs"];
        r.object(&fields, |r, key| {
            let start = input.len() - r.remaining();
            match key {
                "NormalDelayMs" => src.normal = r.real()?,
                "TimingReferenceNormalMs" => src.reference = r.real()?,
                "DurationMs" => src.duration = r.real()?,
                "Mappings" => r.array(|r| {
                    let (mut from, mut to) = ('\0', '\0');
                    r.object(&["From", "To"], |r, key| {
                        match key {
                            "From" => from = normalize(json::character(r)?),
                            "To" => to = normalize(json::character(r)?),
                            _ => r.skip(3)?,
                        }
                        Ok(())
                    })?;
                    src.mappings.insert(from, to);
                    Ok(())
                })?,
                "TimedNotes" => r.array(|r| {
                    let i = input.len() - r.remaining();
                    let old = json::attack(r)?;
                    src.notes
                        .push((&input[i..input.len() - r.remaining()], old));
                    Ok(())
                })?,
                "MajesticSustain" => {
                    if r.null() {
                        let end = input.len() - r.remaining();
                        src.null_marker = Some(end - 4..end);
                    } else {
                        r.skip(1)?;
                        let span = start..input.len() - r.remaining();
                        src.marker = Some(&input[span.clone()]);
                        src.replacements.push(("MajesticSustain", span));
                    }
                }
                _ => r.skip(1)?,
            }
            if let Some(&name) = fields.iter().find(|&&name| name == key) {
                src.replacements
                    .push((name, start..input.len() - r.remaining()));
            }
            Ok(())
        })?;
        r.finish()?;
        // Source ordinals are assigned in the codec's stable order, not
        // necessarily the order of the serialized array.
        src.notes.sort_by(|a, b| {
            a.1.start_ms
                .partial_cmp(&b.1.start_ms)
                .unwrap()
                .then(a.1.pitch.cmp(&b.1.pitch))
        });
        Ok(src)
    }

    fn resolve(&self, c: char) -> char {
        self.mappings.get(&c).copied().unwrap_or(c)
    }

    // Prefer an ordinary white key over a shifted equivalent. Resolve just
    // once, so even a user mapping chain has the same meaning on re-import.
    fn inverse(&self) -> [Option<(char, u8)>; 128] {
        let mut result = [None; 128];
        for mapped in [false, true] {
            for c in
                "1234567890qwertyuiopasdfghjklzxcvbnm!\"#¤%&/()=QWERTYUIOPASDFGHJKLZXCVBNMſ".chars()
            {
                let out = self.resolve(c);
                if (out != c) == mapped {
                    if let (Some(target), Some(source)) = (pitch(out), pitch(c)) {
                        result[usize::from(target)].get_or_insert((c, source));
                    }
                }
            }
        }
        result
    }
}

// Only characters from the validated piano alphabet and chord delimiters
// can occur here. Double quote is a genuine shifted key.
fn quoted(keys: &str) -> String {
    format!("\"{}\"", keys.replace('"', "\\\""))
}

// Copy unknown values and unedited fields (including fractional numeric
// spellings) directly from this particular voice, even after reordering.
fn emit(
    raw: &str,
    old: &Attack,
    next: Option<&Attack>,
    out: &mut String,
) -> Result<(), &'static str> {
    if next == Some(old) {
        out.push_str(raw);
        return Ok(());
    }
    let mut cursor = 0;
    let mut r = Reader::new(raw);
    r.object(&[], |r, key| {
        let start = raw.len() - r.remaining();
        r.skip(3)?;
        let Some(n) = next else {
            if !matches!(
                key,
                "StartMs" | "DurationMs" | "MidiNoteNumber" | "Character" | "Velocity"
            ) {
                return Err(
                    "Исключённая нота содержит дополнительные поля. Сохраните проект .pianino",
                );
            }
            return Ok(());
        };
        let value = match key {
            "StartMs" if old.start_ms != n.start_ms => n.start_ms.to_string(),
            "DurationMs" if old.duration_ms != n.duration_ms => n.duration_ms.to_string(),
            "Velocity" if old.velocity != n.velocity => n.velocity.to_string(),
            "MidiNoteNumber" if old.pitch != n.pitch => n.pitch.to_string(),
            "Character" if old.character != n.character => quoted(&n.character.to_string()),
            _ => return Ok(()),
        };
        out.push_str(&raw[cursor..start]);
        out.push_str(&value);
        cursor = raw.len() - r.remaining();
        Ok(())
    })?;
    if next.is_some() {
        out.push_str(&raw[cursor..]);
    }
    Ok(())
}

struct Rendered {
    text: String,
    keys: Vec<char>,
    expected: Option<legacy::Sustain>,
}

fn render(project: &Project, input: &str) -> Result<Rendered, String> {
    let src = Source::read(input)?;
    if src.marker.is_some()
        && project
            .sheet()
            .is_none_or(|s| s.version != "3.2" || s.sustain_invalid || s.sustain_removed != 0)
    {
        return Err(sustain::UNSAFE.into());
    }
    if src.notes.len() != project.ids().len() {
        return Err(NO_TIMING.into());
    }
    if project.song().notes.is_empty() {
        return Err("Пустая партия не поддерживается в .autoplay".into());
    }
    let scale = src.normal / src.reference;
    let inverse = src.inverse();
    let count = project.song().notes.len();
    let half_tick_ms = project.song().tempo_map.tick_to_us(1).ok_or(ORDER)? as f64 / 2000.;
    let mut keys = vec!['\0'; count];
    let mut rows = Vec::with_capacity(count);
    let mut array = String::from("[");
    let mut duration = src.duration;
    for (i, (raw, old)) in src.notes.iter().enumerate() {
        let id = project.ids()[i];
        let info = project.info(id).ok_or(ORDER)?;
        let Some(index) = info.index else {
            emit(raw, old, None, &mut array)?;
            continue;
        };
        let original = &project.original().notes[i];
        let edited = &info.edited;
        let mut n = old.clone();
        n.velocity = edited.velocity;
        if edited.pitch != original.pitch {
            (n.character, n.pitch) = inverse[usize::from(edited.pitch)].ok_or_else(|| {
                format!(
                    "Для MIDI {} нет клавиши с текущими заменами. Сохраните проект .pianino",
                    edited.pitch
                )
            })?;
        }
        if edited.start_us != original.start_us {
            // An edited position is exact on the project clock. Unedited
            // positions and durations retain the original sub-tick precision.
            n.start_ms = edited.start_us as f64 / 1000. / scale;
        }
        // Rounding endpoints independently can change the tick length of a
        // moved sub-tick note. Anchor its release to the requested end then.
        let end_ms = edited.end_us as f64 / 1000.;
        if edited.end_us - edited.start_us != original.end_us - original.start_us
            || (edited.start_us != original.start_us
                && (n.start_ms * scale + n.duration_ms * scale - end_ms).abs() >= half_tick_ms)
        {
            n.duration_ms = end_ms / scale - n.start_ms;
        }
        if n.duration_ms <= 0. || n.start_ms + n.duration_ms > 86_400_000. {
            return Err("Время ноты выходит за пределы суток в .autoplay".into());
        }
        duration = duration.max(n.start_ms + n.duration_ms);
        keys[index] = src.resolve(n.character);
        rows.push((i, n));
    }
    // The old loader stably sorts before rebuilding the canonical notation.
    // Move the entire source object, including per-voice extensions.
    rows.sort_by(|a, b| {
        a.1.start_ms
            .partial_cmp(&b.1.start_ms)
            .unwrap()
            .then(a.1.pitch.cmp(&b.1.pitch))
    });
    let mut notes = Vec::with_capacity(count);
    let mut positions = src.marker.map(|_| vec![None; src.notes.len()]);
    for (i, n) in rows {
        if let Some(index) = &mut positions {
            index[i] = Some(notes.len());
        }
        if !notes.is_empty() {
            array.push(',');
        }
        let (raw, old) = &src.notes[i];
        emit(raw, old, Some(&n), &mut array)?;
        notes.push(n);
    }
    array.push(']');
    let notation = quoted(&json::notation(&notes));
    let (marker, expected) = match (src.marker, positions) {
        (Some(raw), Some(index)) => {
            let (value, plan) = sustain::rewrite(raw, project, &src, &notes, &index)?;
            (value, Some(plan))
        }
        _ => (String::new(), None),
    };
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    for (name, span) in &src.replacements {
        output.push_str(&input[cursor..span.start]);
        match *name {
            "MajesticSustain" => output.push_str(&marker),
            "Notes" => output.push_str(&notation),
            "TimedNotes" => output.push_str(&array),
            _ if duration > src.duration => output.push_str(&duration.to_string()),
            _ => output.push_str(&input[span.clone()]),
        }
        cursor = span.end;
    }
    output.push_str(&input[cursor..]);
    Ok(Rendered {
        text: output,
        keys,
        expected,
    })
}

fn same_encoding(source: &[u8], output: &str) -> Result<Vec<u8>, &'static str> {
    let prefix: &[u8] = [
        &[255, 254, 0, 0][..],
        &[0, 0, 254, 255],
        &[255, 254],
        &[254, 255],
        &[239, 187, 191],
    ]
    .into_iter()
    .find(|p| source.starts_with(p))
    .unwrap_or_default();
    let mut bytes = prefix.to_vec();
    let size = match prefix.len() {
        4 => output.chars().count() * 4,
        2 => output.encode_utf16().count() * 2,
        _ => output.len(),
    };
    if bytes.len() + size > MAX_FILE_BYTES {
        return Err(TOO_LARGE);
    }
    bytes.reserve(size);
    match prefix.len() {
        4 => {
            for c in output.chars() {
                bytes.extend(if prefix[0] == 255 {
                    (c as u32).to_le_bytes()
                } else {
                    (c as u32).to_be_bytes()
                });
            }
        }
        2 => {
            for c in output.encode_utf16() {
                bytes.extend(if prefix[0] == 255 {
                    c.to_le_bytes()
                } else {
                    c.to_be_bytes()
                });
            }
        }
        _ => bytes.extend_from_slice(output.as_bytes()),
    }
    Ok(bytes)
}

/// Bake supported edits into a copy of the keyboard timeline and verify the
/// playable result before publication. Never synthesize a replacement MIDI.
pub fn encode(project: &Project) -> Result<Vec<u8>, String> {
    let source = project
        .sheet()
        .ok_or("Нужен проект из документа .autoplay")?;
    if project.edits().is_empty() {
        return Ok(project.bytes().to_vec());
    }
    if !matches!(source.version, "3.1" | "3.2") {
        return Err(NO_TIMING.into());
    }
    let input = legacy::unicode(project.bytes())?;
    let Rendered {
        text: mut output,
        keys,
        mut expected,
    } = render(project, &input)?;
    let mut bytes = same_encoding(project.bytes(), &output)?;
    let mut decoded = legacy::parse(&bytes)?;
    // The finished copy may match the historical 3.17.8 algorithm for the
    // first time. Similarity after a manual edit cannot establish ownership.
    if expected.is_none()
        && let Some(plan) = &decoded.sustain
        && plan.unmarked
    {
        if sustain::untouched(project, plan) {
            expected = Some(plan.clone());
        } else {
            if source.version != "3.2" {
                return Err(sustain::UNSAFE.into());
            }
            drop(decoded);
            drop(bytes);
            expected = Some(sustain::protect(&mut output)?);
            bytes = same_encoding(project.bytes(), &output)?;
            decoded = legacy::parse(&bytes)?;
        }
    }
    if decoded.sustain_invalid || decoded.sustain_removed != 0 || decoded.sustain != expected {
        return Err(sustain::UNSAFE.into());
    }
    let score = decoded.score()?;
    let target = project.song();
    if decoded.version != source.version
        || decoded.events != source.events
        || decoded.profile != source.profile
        || decoded.workspace != source.workspace
        || decoded.notes.iter().map(|n| n.character).ne(keys)
        || score.duration_us != target.duration_us
        || score.notes.len() != target.notes.len()
        || score.notes.iter().zip(&target.notes).any(|(a, b)| {
            (a.start_us, a.end_us, a.pitch, a.velocity)
                != (b.start_us, b.end_us, b.pitch, b.velocity)
        })
    {
        return Err(ORDER.into());
    }
    Ok(bytes)
}

/// Publish only a new path. Failure to encode never creates a staging file.
pub fn save(path: &Path, project: &Project) -> Result<(), String> {
    let bytes = encode(project)?;
    project_file::publish(path, &bytes, None).map_err(Into::into)
}
