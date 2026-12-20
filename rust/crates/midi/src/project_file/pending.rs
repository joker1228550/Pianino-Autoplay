//! PNPROJ09 keeps an applied project and one unapplied, typed operation.
//! Loading checks identity and bounds, but never applies the operation: an
//! intermediate edit may still need correction before the ordinary Apply.
use super::{HEADER, INVALID, decode_layers, mixer, publish, sha256, take, verify, writing};
use crate::{Edit, MAX_NOTES, NoteId, Project, legacy_stream, mix::Mixer};
use std::{collections::BTreeSet, path::Path};

pub(super) const MAGIC: &[u8; 8] = b"PNPROJ09";
const PREFIX: usize = HEADER + 32;
pub const MAX_STATE_BYTES: usize = 43 + 6 * MAX_NOTES;
pub const MAX_BYTES: usize = PREFIX + writing::MAX_TEXT_BYTES + MAX_STATE_BYTES + 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Note,
    Batch,
    Tracks,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchEdit {
    pub strength: u8,
    pub grid: Option<u32>,
    pub velocity: i16,
    pub length: i32,
    pub offset: i32,
    pub transpose: i16,
    pub included: Option<bool>,
    pub free: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    Note {
        edit: Edit,
        field: u8,
        linked: bool,
    },
    Batch {
        edit: BatchEdit,
        field: u8,
        selected: Vec<NoteId>,
        anchor: NoteId,
        marks: bool,
        slot: u8,
    },
    Tracks {
        layer: u8,
        plan: Box<Mixer>,
        voice: Option<u16>,
        slot: u8,
    },
}

impl Operation {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Note { .. } => Kind::Note,
            Self::Batch { .. } => Kind::Batch,
            Self::Tracks { .. } => Kind::Tracks,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub active_layer: u8,
    pub cursor: NoteId,
    pub operation: Operation,
}

#[derive(Debug)]
pub struct Envelope<'a> {
    pub base: &'a [u8],
    pub state: State,
    pub revision: [u8; 32],
}

pub fn is_pending(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn note_id(data: &mut Vec<u8>, id: NoteId) {
    data.extend(id.track.to_le_bytes());
    data.extend(id.ordinal.to_le_bytes());
}

fn read_id(data: &mut &[u8]) -> Result<NoteId, &'static str> {
    Ok(NoteId {
        track: u16::from_le_bytes(take(data)?),
        ordinal: u32::from_le_bytes(take(data)?),
    })
}

fn flag(data: &mut &[u8]) -> Result<bool, &'static str> {
    match take::<1>(data)?[0] {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(INVALID),
    }
}

fn choice(value: Option<bool>) -> u8 {
    value.map_or(0, |b| if b { 2 } else { 1 })
}

fn read_choice(data: &mut &[u8]) -> Result<Option<bool>, &'static str> {
    match take::<1>(data)?[0] {
        0 => Ok(None),
        1 => Ok(Some(false)),
        2 => Ok(Some(true)),
        _ => Err(INVALID),
    }
}

fn write_edit(data: &mut Vec<u8>, edit: Edit) {
    data.extend(edit.grid.to_le_bytes());
    data.extend([edit.strength, edit.velocity.unwrap_or(0)]);
    data.extend(edit.length.unwrap_or(0).to_le_bytes());
    data.extend(edit.offset.to_le_bytes());
    data.push(edit.transpose as u8);
    data.push(u8::from(edit.excluded) | (u8::from(edit.free) << 1));
}

fn read_edit(data: &mut &[u8]) -> Result<Edit, &'static str> {
    let grid = u32::from_le_bytes(take(data)?);
    let [strength, velocity] = take(data)?;
    let length = u64::from_le_bytes(take(data)?);
    let offset = i64::from_le_bytes(take(data)?);
    let [transpose, flags] = take(data)?;
    if flags & !3 != 0 {
        return Err(INVALID);
    }
    Ok(Edit {
        grid,
        strength,
        velocity: (velocity != 0).then_some(velocity),
        length: (length != 0).then_some(length),
        offset,
        transpose: transpose as i8,
        excluded: flags & 1 != 0,
        free: flags & 2 != 0,
    })
}

fn write_state(state: &State) -> Result<Vec<u8>, &'static str> {
    let mut data = vec![
        match state.operation.kind() {
            Kind::Note => 1,
            Kind::Batch => 2,
            Kind::Tracks => 3,
        },
        state.active_layer,
        0,
        0,
    ];
    note_id(&mut data, state.cursor);
    match &state.operation {
        Operation::Note {
            edit,
            field,
            linked,
        } => {
            data.extend([*field, u8::from(*linked)]);
            write_edit(&mut data, *edit);
        }
        Operation::Batch {
            edit,
            field,
            selected,
            anchor,
            marks,
            slot,
        } => {
            data.extend([*field, u8::from(*marks), *slot, 0]);
            note_id(&mut data, *anchor);
            data.extend((selected.len() as u32).to_le_bytes());
            data.push(edit.strength);
            data.extend(edit.grid.unwrap_or(0).to_le_bytes());
            data.extend(edit.velocity.to_le_bytes());
            data.extend(edit.length.to_le_bytes());
            data.extend(edit.offset.to_le_bytes());
            data.extend(edit.transpose.to_le_bytes());
            data.extend([choice(edit.included), choice(edit.free)]);
            for &id in selected {
                note_id(&mut data, id);
            }
        }
        Operation::Tracks {
            layer,
            plan,
            voice,
            slot,
        } => {
            let settings = mixer::encode(plan)?;
            data.extend([*layer, *slot]);
            data.extend(voice.unwrap_or(u16::MAX).to_le_bytes());
            data.extend((settings.len() as u32).to_le_bytes());
            data.extend(settings);
        }
    }
    Ok(data)
}

fn read_state(mut data: &[u8]) -> Result<State, &'static str> {
    let [tag, active_layer, a, b] = take(&mut data)?;
    if a != 0 || b != 0 {
        return Err(INVALID);
    }
    let cursor = read_id(&mut data)?;
    let operation = match tag {
        1 => {
            let field = take::<1>(&mut data)?[0];
            let linked = flag(&mut data)?;
            Operation::Note {
                edit: read_edit(&mut data)?,
                field,
                linked,
            }
        }
        2 => {
            let field = take::<1>(&mut data)?[0];
            let marks = flag(&mut data)?;
            let [slot, reserved] = take(&mut data)?;
            let anchor = read_id(&mut data)?;
            let count = u32::from_le_bytes(take(&mut data)?) as usize;
            if reserved != 0 || !(1..=MAX_NOTES).contains(&count) {
                return Err(INVALID);
            }
            let strength = take::<1>(&mut data)?[0];
            let grid = u32::from_le_bytes(take(&mut data)?);
            let edit = BatchEdit {
                strength,
                grid: (grid != 0).then_some(grid),
                velocity: i16::from_le_bytes(take(&mut data)?),
                length: i32::from_le_bytes(take(&mut data)?),
                offset: i32::from_le_bytes(take(&mut data)?),
                transpose: i16::from_le_bytes(take(&mut data)?),
                included: read_choice(&mut data)?,
                free: read_choice(&mut data)?,
            };
            if data.len() != count * 6 {
                return Err(INVALID);
            }
            let mut selected = Vec::with_capacity(count);
            for _ in 0..count {
                selected.push(read_id(&mut data)?);
            }
            Operation::Batch {
                edit,
                field,
                selected,
                anchor,
                marks,
                slot,
            }
        }
        3 => {
            let [layer, slot] = take(&mut data)?;
            let voice = u16::from_le_bytes(take(&mut data)?);
            let size = u32::from_le_bytes(take(&mut data)?) as usize;
            if size != data.len() || size > mixer::MAX_BYTES {
                return Err(INVALID);
            }
            let plan = if data.is_empty() {
                Mixer::default()
            } else {
                mixer::decode(data)?
            };
            data = &[];
            Operation::Tracks {
                layer,
                plan: Box::new(plan),
                voice: (voice != u16::MAX).then_some(voice),
                slot,
            }
        }
        _ => return Err(INVALID),
    };
    if !data.is_empty() {
        return Err(INVALID);
    }
    Ok(State {
        active_layer,
        cursor,
        operation,
    })
}

fn validate(base: &[u8], state: &State) -> Result<(), &'static str> {
    if base.len() > writing::MAX_TEXT_BYTES || is_pending(base) || writing::is_loose(base) {
        return Err(INVALID);
    }
    let doc = writing::open(base)?;
    let applied = if let Some(doc) = &doc {
        if doc.draft.resume {
            return Err("Текстовый и нотный черновики не могут быть открыты одновременно");
        }
        doc.active.unwrap_or(doc.source)
    } else {
        base
    };
    let (root, extra, active) = decode_layers(applied)?;
    if usize::from(state.active_layer) != active {
        return Err("Слой ожидающей правки не совпадает с основой");
    }
    let current = if active == 0 {
        &root.project
    } else {
        extra[active - 1].as_ref().ok_or(INVALID)?
    };
    if current.song().notes.is_empty() {
        return Err("В основе ожидающей правки нет звучащих нот");
    }
    let info = current
        .info(state.cursor)
        .ok_or("Нота ожидающей правки отсутствует в основе")?;
    match &state.operation {
        Operation::Note {
            edit,
            field,
            linked,
        } => {
            if *field >= 8
                || edit.strength > 100
                || edit.strength != 0 && edit.grid == 0
                || edit.velocity.is_some_and(|v| !(1..=127).contains(&v))
                || edit.length == Some(0)
                || !(-36..=36).contains(&edit.transpose)
                || *linked && current.sources(info.index.ok_or(INVALID)?).len() < 2
            {
                return Err("Проверьте параметры ожидающей правки ноты");
            }
        }
        Operation::Batch {
            edit,
            field,
            selected,
            anchor,
            slot,
            ..
        } => {
            if *field >= 8
                || *slot >= 16
                || selected.is_empty()
                || selected.len() > current.ids().len()
                || selected.len() > MAX_NOTES
                || selected.windows(2).any(|v| v[0] >= v[1])
                || selected.iter().any(|id| current.info(*id).is_none())
                || current.info(*anchor).is_none()
                || edit.strength > 100
                || edit
                    .grid
                    .is_some_and(|g| g == 0 || g > u32::from(current.original().ppq) * 4)
                || !(-127..=127).contains(&edit.velocity)
                || !(-73..=73).contains(&edit.transpose)
            {
                return Err("Проверьте выбор и параметры групповой правки");
            }
        }
        Operation::Tracks {
            layer,
            plan,
            voice,
            slot,
        } => {
            if *layer > 2 || *slot >= 16 {
                return Err(INVALID);
            }
            let generated;
            let target = if *layer == 0 {
                &root.project
            } else if let Some(p) = &extra[usize::from(*layer) - 1] {
                p
            } else {
                let stream = if *layer == 1 {
                    legacy_stream::Stream::MidiEvents
                } else {
                    legacy_stream::Stream::SourceData
                };
                generated = Project::new(
                    &legacy_stream::encode_tracks(&root.project, stream).map_err(|_| INVALID)?,
                )?;
                &generated
            };
            if target.sheet().is_some() {
                if !plan.is_empty() || voice.is_some() {
                    return Err(INVALID);
                }
            } else {
                let allowed: BTreeSet<_> = target
                    .catalog()?
                    .voices
                    .iter()
                    .filter(|v| !v.drums)
                    .map(|v| v.id)
                    .collect();
                if allowed.is_empty() || !voice.is_some_and(|v| allowed.contains(&v)) {
                    return Err("Дорожка ожидающего микса отсутствует в основе");
                }
                for mix in std::iter::once(&plan.current).chain(plan.slots.iter().flatten()) {
                    if !mix.muted.is_subset(&allowed)
                        || mix
                            .octaves
                            .iter()
                            .any(|(id, n)| !allowed.contains(id) || !matches!(*n, -3..=-1 | 1..=3))
                    {
                        return Err("Проверьте номера дорожек и диапазон октав");
                    }
                }
            }
        }
    }
    Ok(())
}

pub fn encode(base: &[u8], state: &State) -> Result<Vec<u8>, &'static str> {
    validate(base, state)?;
    let pending = write_state(state)?;
    if pending.len() > MAX_STATE_BYTES {
        return Err(INVALID);
    }
    let mut data = Vec::with_capacity(PREFIX + base.len() + pending.len() + 32);
    data.extend(MAGIC);
    data.extend(b"EDIT");
    data.extend(1u32.to_le_bytes());
    for size in [base.len(), pending.len(), 0] {
        data.extend((size as u32).to_le_bytes());
    }
    data.extend_from_slice(&base[HEADER - 32..HEADER]);
    data.extend(sha256(base));
    data.extend_from_slice(base);
    data.extend(pending);
    data.extend(sha256(&data));
    Ok(data)
}

pub fn open(bytes: &[u8]) -> Result<Option<Envelope<'_>>, &'static str> {
    if !is_pending(bytes) {
        return Ok(None);
    }
    let (payload, revision) = verify(bytes)?;
    let mut data = &payload[8..];
    if &take::<4>(&mut data)? != b"EDIT" || u32::from_le_bytes(take(&mut data)?) != 1 {
        return Err(INVALID);
    }
    let base_len = u32::from_le_bytes(take(&mut data)?) as usize;
    let pending_len = u32::from_le_bytes(take(&mut data)?) as usize;
    if u32::from_le_bytes(take(&mut data)?) != 0
        || !(HEADER + 32..=writing::MAX_TEXT_BYTES).contains(&base_len)
        || pending_len > MAX_STATE_BYTES
    {
        return Err(INVALID);
    }
    let origin = take::<32>(&mut data)?;
    let digest = take::<32>(&mut data)?;
    if data.len() != base_len + pending_len {
        return Err(INVALID);
    }
    let (base, pending) = data.split_at(base_len);
    if sha256(base) != digest || base[HEADER - 32..HEADER] != origin {
        return Err("Основа ожидающей правки не совпадает со снимком");
    }
    let state = read_state(pending)?;
    validate(base, &state)?;
    Ok(Some(Envelope {
        base,
        state,
        revision,
    }))
}

pub fn save(
    path: &Path,
    base: &[u8],
    state: &State,
    expected: Option<[u8; 32]>,
) -> Result<[u8; 32], &'static str> {
    let data = encode(base, state)?;
    publish(path, &data, expected)?;
    Ok(*data.last_chunk().ok_or(INVALID)?)
}

#[cfg(test)]
mod tests;
