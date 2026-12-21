//! P01/P08 prototype. Deterministic little-endian envelope: schema, source
//! kind, mapping version, three lengths, original digest, UTF-8 basename,
//! exact SMF or original sheet, sorted edits, then the revision digest of all preceding bytes.
//! Schema 02 appends track settings before that digest. Schema 03 binds
//! independent stream projects to the same archived keyboard document.
//! Schema 04 adds original-row bookmarks to a single project or to a child
//! of schema 03. Without bookmarks we continue emitting 01 or 02 unchanged.
//! Schema 05 stores a raw notation draft alongside the source project and
//! an optional, independently validated last playable text performance.
//! Schema 06 holds just the draft, before a new composition has a source.
//! Schema 09 preserves an applied project and a typed, unapplied operation.
//! No external paths are consulted. Transient undo and playback are excluded.
use crate::{Bookmarks, Edit, MAX_FILE_BYTES, MAX_NOTES, NoteId, Project};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

mod layers;
mod mixer;
pub mod pending;
pub mod writing;
pub use layers::{MAX_LAYER_BYTES, decode_layers, encode_layers, save_layers};

const MAGIC: &[u8; 8] = b"PNPROJ01";
const MIXED: &[u8; 8] = b"PNPROJ02";
const MARKED: &[u8; 8] = b"PNPROJ04";
const PLAN: u32 = 1;
const HEADER: usize = 8 + 4 + 4 + 3 * 4 + 32;
const RECORD: usize = 30;
const MAX_NAME: usize = 1024;
// Size of the optional mixer payload, source row count, occupied slot mask.
const MARK_HEADER: usize = 4 + 4 + 2;
const MAX_MARK_BYTES: usize = MARK_HEADER + Bookmarks::SLOTS * MAX_NOTES.div_ceil(8);
pub const MAX_PROJECT_BYTES: usize = HEADER
    + MAX_NAME
    + MAX_FILE_BYTES
    + RECORD * MAX_NOTES
    + mixer::MAX_BYTES
    + MAX_MARK_BYTES
    + 32;
const INVALID: &str = "Повреждён проект Pianino";
const CONFLICT: &str = "Файл изменён или уже существует. Сохраните копию под другим именем";
const IO: &str = "Ошибка доступа к файлу. Проверьте папку и свободное место";

pub struct Loaded {
    pub project: Project,
    pub name: String,
    pub revision: [u8; 32],
}

pub fn is_project(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PNPROJ")
}

fn check_name(name: &str) -> Result<(), &'static str> {
    if name.len() > MAX_NAME
        || matches!(name, "" | "." | "..")
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
    {
        Err("Недопустимое имя исходного файла")
    } else {
        Ok(())
    }
}

fn encode(project: &Project, name: &str) -> Result<(Vec<u8>, [u8; 32]), &'static str> {
    check_name(name)?;
    let source = project.bytes();
    let edits = project.edits();
    if source.len() > MAX_FILE_BYTES || edits.len() > MAX_NOTES {
        return Err(INVALID);
    }
    let settings = mixer::encode(project.mix())?;
    if !settings.is_empty() && project.sheet().is_some() {
        return Err(INVALID);
    }
    let marks = project.bookmarks();
    let (schema, extra) = if marks.is_empty() {
        (if settings.is_empty() { MAGIC } else { MIXED }, 0)
    } else {
        (
            MARKED,
            MARK_HEADER + marks.len() * project.ids().len().div_ceil(8),
        )
    };
    let size =
        HEADER + name.len() + source.len() + RECORD * edits.len() + settings.len() + extra + 32;
    if size > MAX_PROJECT_BYTES {
        return Err(INVALID);
    }
    let mut data = Vec::with_capacity(size);
    data.extend(schema);
    data.extend(if project.sheet().is_some() {
        b"NOTE"
    } else {
        b"MIDI"
    });
    data.extend(PLAN.to_le_bytes());
    for length in [name.len(), source.len(), edits.len()] {
        data.extend((length as u32).to_le_bytes());
    }
    data.extend(sha256(source));
    data.extend(name.as_bytes());
    data.extend(source);
    for (id, e) in edits {
        data.extend(id.track.to_le_bytes());
        data.extend(id.ordinal.to_le_bytes());
        data.extend(e.grid.to_le_bytes());
        data.push(e.strength);
        data.push(e.velocity.unwrap_or(0));
        data.extend(e.length.unwrap_or(0).to_le_bytes());
        data.extend(e.offset.to_le_bytes());
        data.push(e.transpose as u8);
        data.push(u8::from(e.excluded) | (u8::from(e.free) << 1));
    }
    if !marks.is_empty() {
        data.extend((settings.len() as u32).to_le_bytes());
    }
    data.extend(settings);
    if !marks.is_empty() {
        data.extend((project.ids().len() as u32).to_le_bytes());
        let occupied = (0..Bookmarks::SLOTS).fold(0u16, |mask, slot| {
            mask | (u16::from(marks.count(slot) != 0) << slot)
        });
        data.extend(occupied.to_le_bytes());
        for slot in 0..Bookmarks::SLOTS {
            if let Some(bits) = marks.mask(slot) {
                data.extend_from_slice(bits);
            }
        }
    }
    let revision = sha256(&data);
    data.extend(revision);
    Ok((data, revision))
}

fn verify(bytes: &[u8]) -> Result<(&[u8], [u8; 32]), &'static str> {
    let limit = if bytes.starts_with(pending::MAGIC) {
        pending::MAX_BYTES
    } else if bytes.starts_with(writing::MAGIC) {
        writing::MAX_STUDIO_BYTES
    } else if bytes.starts_with(writing::LOOSE) {
        writing::MAX_STUDIO_LOOSE_BYTES
    } else if bytes.starts_with(writing::LEGACY_MAGIC) {
        writing::MAX_TEXT_BYTES
    } else if bytes.starts_with(writing::LEGACY_LOOSE) {
        writing::MAX_LOOSE_BYTES
    } else if bytes.starts_with(layers::MAGIC) {
        MAX_LAYER_BYTES
    } else if bytes.starts_with(MAGIC) || bytes.starts_with(MIXED) || bytes.starts_with(MARKED) {
        MAX_PROJECT_BYTES
    } else {
        return Err("Неизвестная версия проекта Pianino");
    };
    if !(HEADER + 32..=limit).contains(&bytes.len()) {
        return Err(INVALID);
    }
    let (payload, digest) = bytes.split_last_chunk::<32>().ok_or(INVALID)?;
    if &sha256(payload) != digest {
        return Err("Контрольная сумма проекта не совпадает");
    }
    Ok((payload, *digest))
}

fn take<const N: usize>(data: &mut &[u8]) -> Result<[u8; N], &'static str> {
    let (field, rest) = data.split_first_chunk::<N>().ok_or(INVALID)?;
    *data = rest;
    Ok(*field)
}

pub fn decode(bytes: &[u8]) -> Result<Loaded, &'static str> {
    if pending::is_pending(bytes) {
        return Err("Этот проект нужно открыть вместе с его неприменённой правкой");
    }
    if writing::is_draft(bytes) {
        return Err("Этот проект нужно открыть вместе с его текстовым черновиком");
    }
    if bytes.starts_with(layers::MAGIC) {
        return Err("Этот проект нужно открыть вместе с его MIDI-слоями");
    }
    let (payload, revision) = verify(bytes)?;
    let mut r = &payload[MAGIC.len()..];
    let kind = take::<4>(&mut r)?;
    if !matches!(&kind, b"MIDI" | b"NOTE") || u32::from_le_bytes(take(&mut r)?) != PLAN {
        return Err("Неизвестная версия карты нот");
    }
    let mut length = || take(&mut r).map(|b| u32::from_le_bytes(b) as usize);
    let (name_len, source_len, count) = (length()?, length()?, length()?);
    let original = take::<32>(&mut r)?;
    if name_len > MAX_NAME || source_len > MAX_FILE_BYTES || count > MAX_NOTES {
        return Err(INVALID);
    }
    let (r, mut settings) = r
        .split_at_checked(name_len + source_len + count * RECORD)
        .ok_or(INVALID)?;
    let (settings, marks) = if payload.starts_with(MARKED) {
        let size = u32::from_le_bytes(take(&mut settings)?) as usize;
        let (mix, bits) = settings.split_at_checked(size).ok_or(INVALID)?;
        (mix, Some(bits))
    } else {
        (settings, None)
    };
    let mix = match (settings.is_empty(), &kind) {
        (false, b"MIDI") if !payload.starts_with(MAGIC) => Some(mixer::decode(settings)?),
        (true, _) if !payload.starts_with(MIXED) => None,
        _ => return Err(INVALID),
    };
    let (label, rest) = r.split_at(name_len);
    let name = std::str::from_utf8(label).map_err(|_| INVALID)?;
    check_name(name)?;
    let (source, mut r) = rest.split_at(source_len);
    if sha256(source) != original {
        return Err("Контрольная сумма исходного файла не совпадает");
    }
    let mut edits = BTreeMap::new();
    for _ in 0..count {
        let id = NoteId {
            track: u16::from_le_bytes(take(&mut r)?),
            ordinal: u32::from_le_bytes(take(&mut r)?),
        };
        let grid = u32::from_le_bytes(take(&mut r)?);
        let [strength, velocity] = take(&mut r)?;
        let length = u64::from_le_bytes(take(&mut r)?);
        let offset = i64::from_le_bytes(take(&mut r)?);
        let [transpose, flags] = take(&mut r)?;
        if flags & !3 != 0 || edits.last_key_value().is_some_and(|(&last, _)| last >= id) {
            return Err(INVALID);
        }
        edits.insert(
            id,
            Edit {
                grid,
                strength,
                velocity: (velocity != 0).then_some(velocity),
                length: (length != 0).then_some(length),
                offset,
                transpose: transpose as i8,
                excluded: flags & 1 != 0,
                free: flags & 2 != 0,
            },
        );
    }
    let mut project = if &kind == b"NOTE" {
        Project::restore_sheet(source, edits)
            .map_err(|_| "Не удалось восстановить файл нот из проекта")?
    } else {
        Project::restore(source, edits)?
    };
    if let Some(mix) = mix {
        project.restore_mix(mix)?;
    }
    if let Some(mut data) = marks {
        let total = u32::from_le_bytes(take(&mut data)?) as usize;
        let occupied = u16::from_le_bytes(take(&mut data)?);
        if total != project.ids().len() {
            return Err(INVALID);
        }
        project.restore_bookmarks(Bookmarks::from_masks(total, occupied, data)?);
    }
    Ok(Loaded {
        project,
        name: name.to_owned(),
        revision,
    })
}

fn read(path: &Path, limit: usize) -> Result<Vec<u8>, &'static str> {
    let meta = fs::symlink_metadata(path).map_err(|_| IO)?;
    if !meta.is_file() || meta.len() > limit as u64 {
        return Err(INVALID);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)
        .map_err(|_| IO)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| IO)?;
    if bytes.len() as u64 != meta.len() {
        return Err(CONFLICT);
    }
    Ok(bytes)
}

pub fn load(path: &Path) -> Result<Loaded, &'static str> {
    decode(&read(path, MAX_PROJECT_BYTES)?)
}

/// The same-directory staging file also serializes cooperating writers.
/// Never delete a pre-existing stage, which may contain a recoverable edit.
/// No unlink-before-rename gap. A new path is published without replacement.
pub(super) fn publish(
    path: &Path,
    bytes: &[u8],
    expected: Option<[u8; 32]>,
) -> Result<(), &'static str> {
    let mut basename = path.file_name().ok_or(IO)?.to_os_string();
    basename.push(".writing");
    let stage = path.with_file_name(basename);
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&stage).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => {
            "В папке уже есть незавершённая запись. Сохраните копию"
        }
        _ => IO,
    })?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let commit = || {
        written.map_err(|_| IO)?;
        if let Some(token) = expected {
            let old = read(path, writing::MAX_BYTES)?;
            // A file loaded successfully earlier no longer matches the revision.
            // An unreadable replacement is a conflict just like a valid newer file.
            let (payload, revision) = verify(&old).map_err(|_| CONFLICT)?;
            if revision != token
                || !writing::same_origin(payload, bytes)
                || fs::metadata(path).map_err(|_| IO)?.permissions().readonly()
            {
                return Err(CONFLICT);
            }
            fs::rename(&stage, path).map_err(|_| IO)
        } else {
            fs::hard_link(&stage, path).map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => CONFLICT,
                _ => IO,
            })
        }
    };
    let result = commit();
    if result.is_err() || expected.is_none() {
        let _ = fs::remove_file(stage);
    }
    result
}

/// None creates a new project. An update must name the last loaded or saved
/// revision of this file, with the same original SMF.
pub fn save(
    path: &Path,
    project: &Project,
    name: &str,
    expected: Option<[u8; 32]>,
) -> Result<[u8; 32], &'static str> {
    let (bytes, revision) = encode(project, name)?;
    publish(path, &bytes, expected)?;
    Ok(revision)
}

/// Write a pristine, byte-identical source copy. Never replace an existing file.
pub fn export_original(path: &Path, project: &Project) -> Result<(), &'static str> {
    publish(path, project.bytes(), None)
}

/// Save an opaque provider source at a new path using the same atomic
/// publication as ordinary original export. Never replace an existing file.
pub fn export_source_bytes(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_FILE_BYTES {
        return Err("Исходный файл пуст или превышает 32 МБ");
    }
    publish(path, bytes, None)
}

/// SHA-256 for file identity and corruption checks. No authentication implied.
const SHA256_INITIAL: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut state = SHA256_INITIAL;
    let mut blocks = bytes.chunks_exact(64);
    for block in &mut blocks {
        compress(&mut state, block);
    }
    finish_sha256(state, blocks.remainder(), bytes.len() as u64)
}

/// Incremental SHA-256 reusing the project's original compression and padding.
pub struct Sha256 {
    state: [u32; 8],
    pending: [u8; 64],
    used: usize,
    length: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: SHA256_INITIAL,
            pending: [0; 64],
            used: 0,
            length: 0,
        }
    }

    pub fn update(&mut self, mut bytes: &[u8]) -> std::io::Result<()> {
        self.length = self
            .length
            .checked_add(bytes.len() as u64)
            .filter(|&n| n <= u64::MAX / 8)
            .ok_or(std::io::ErrorKind::InvalidData)?;
        if self.used != 0 {
            let count = bytes.len().min(64 - self.used);
            self.pending[self.used..self.used + count].copy_from_slice(&bytes[..count]);
            self.used += count;
            bytes = &bytes[count..];
            if self.used < 64 {
                return Ok(());
            }
            compress(&mut self.state, &self.pending);
            self.used = 0;
        }
        let mut blocks = bytes.chunks_exact(64);
        for block in &mut blocks {
            compress(&mut self.state, block);
        }
        let tail = blocks.remainder();
        self.pending[..tail.len()].copy_from_slice(tail);
        self.used = tail.len();
        Ok(())
    }

    pub fn finish(self) -> [u8; 32] {
        finish_sha256(self.state, &self.pending[..self.used], self.length)
    }
}

/// Hash an arbitrary reader with bounded memory. Share the exact compression
/// and padding with the existing project digest. A cancelled or failed read
/// never returns a digest for a partial file.
pub fn sha256_reader(
    mut input: impl Read,
    cancel: &std::sync::atomic::AtomicBool,
) -> std::io::Result<[u8; 32]> {
    use std::{io::ErrorKind, sync::atomic::Ordering};
    let mut state = SHA256_INITIAL;
    let mut buffer = [0; 64 * 1024];
    let mut carry = 0;
    let mut total = 0u64;
    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(std::io::Error::new(
                ErrorKind::Interrupted,
                "SHA-256 cancelled",
            ));
        }
        let count = match input.read(&mut buffer[carry..]) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .filter(|&n| n <= u64::MAX / 8)
            .ok_or(ErrorKind::InvalidData)?;
        let filled = carry + count;
        let complete = filled / 64 * 64;
        for block in buffer[..complete].chunks_exact(64) {
            compress(&mut state, block);
        }
        buffer.copy_within(complete..filled, 0);
        carry = filled - complete;
    }
    if cancel.load(Ordering::Acquire) {
        return Err(std::io::Error::new(
            ErrorKind::Interrupted,
            "SHA-256 cancelled",
        ));
    }
    Ok(finish_sha256(state, &buffer[..carry], total))
}

fn finish_sha256(mut state: [u32; 8], remainder: &[u8], length: u64) -> [u8; 32] {
    let mut last = [0; 128];
    last[..remainder.len()].copy_from_slice(remainder);
    last[remainder.len()] = 0x80;
    let end = if remainder.len() < 56 { 64 } else { 128 };
    last[end - 8..end].copy_from_slice(&(length * 8).to_be_bytes());
    for block in last[..end].chunks_exact(64) {
        compress(&mut state, block);
    }
    let mut out = [0; 32];
    for (slot, value) in out.chunks_exact_mut(4).zip(state) {
        slot.copy_from_slice(&value.to_be_bytes());
    }
    out
}

fn compress(state: &mut [u32; 8], block: &[u8]) {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut w = [0u32; 64];
    for (slot, chunk) in w.iter_mut().zip(block.chunks_exact(4)) {
        *slot = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }
    for i in 16..64 {
        let x = w[i - 15];
        let y = w[i - 2];
        let p = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let q = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
        w[i] = w[i - 16]
            .wrapping_add(p)
            .wrapping_add(w[i - 7])
            .wrapping_add(q);
    }
    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for (round, word) in K.into_iter().zip(w) {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let t1 = h
            .wrapping_add(s1)
            .wrapping_add((e & f) ^ (!e & g))
            .wrapping_add(round)
            .wrapping_add(word);
        let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
        (a, b, c, d, e, f, g, h) = (t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g);
    }
    for (slot, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *slot = slot.wrapping_add(v);
    }
}

/// Publish a separate, parseable MIDI without overwriting a project or source.
pub fn export_midi_copy(path: &Path, bytes: &[u8]) -> Result<(), &'static str> {
    crate::parse(bytes).map_err(|_| "Не удалось проверить MIDI для игры")?;
    publish(path, bytes, None)
}

#[cfg(test)]
mod streaming_digest_tests {
    use super::*;
    use std::{
        io::{self, Cursor},
        sync::atomic::AtomicBool,
    };

    struct Short<R>(R);
    impl<R: Read> Read for Short<R> {
        fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
            let n = dst.len().min(17);
            self.0.read(&mut dst[..n])
        }
    }

    #[test]
    fn stream_digest_matches_original_at_padding_and_buffer_boundaries() {
        let cancel = AtomicBool::new(false);
        let data: Vec<u8> = (0..131_143).map(|i| (i % 251) as u8).collect();
        for n in [0, 1, 55, 56, 63, 64, 65, 65535, 65536, 65537, data.len()] {
            let bytes = &data[..n];
            assert_eq!(sha256_reader(bytes, &cancel).unwrap(), sha256(bytes));
            assert_eq!(
                sha256_reader(Short(Cursor::new(bytes)), &cancel).unwrap(),
                sha256(bytes)
            );
        }
        assert_eq!(
            sha256_reader(&b"abc"[..], &cancel).unwrap(),
            [
                0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
                0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
                0xf2, 0x00, 0x15, 0xad,
            ]
        );
    }

    #[test]
    fn archive_readback_incremental_digest_matches_original_at_every_boundary() {
        let data: Vec<u8> = (0..131_143).map(|i| (i % 251) as u8).collect();
        for n in [0, 1, 55, 56, 63, 64, 65, 65535, 65536, 65537, data.len()] {
            for size in [1, 7, 63, 64, 65, 4096, 65537] {
                let mut digest = Sha256::new();
                for bytes in data[..n].chunks(size) {
                    digest.update(bytes).unwrap();
                    digest.update(&[]).unwrap();
                }
                assert_eq!(digest.finish(), sha256(&data[..n]));
            }
        }
        let mut digest = Sha256::new();
        digest.update(b"a").unwrap();
        digest.update(b"bc").unwrap();
        assert_eq!(digest.finish(), sha256(b"abc"));
    }

    #[test]
    fn cancelled_or_failed_stream_is_not_a_partial_digest() {
        let cancel = AtomicBool::new(true);
        assert_eq!(
            sha256_reader(&b"abc"[..], &cancel).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::ErrorKind::InvalidData.into())
            }
        }
        assert!(sha256_reader(Broken, &AtomicBool::new(false)).is_err());
    }
}
