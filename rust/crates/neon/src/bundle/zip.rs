//! Classic, single-disk library bundles. No member name is used as a filesystem
//! path. Validate the entire directory and local record layout before inflating.
#[cfg(test)]
use pianino_midi::deflate::{crc32, raw};
use pianino_midi::deflate::{crc32_checked, raw_checked};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(test)]
#[path = "zip/tests.rs"]
mod tests;

#[path = "../music_transfer/paths.rs"]
pub(crate) mod music_paths;

const MIB: usize = 1024 * 1024;
const MAX_TOTAL: usize = 1024 * MIB;
const MAX_FILES: usize = 30_001;
/// Includes space for the headers, descriptors and DEFLATE overhead.
pub const MAX_ARCHIVE: usize = MAX_TOTAL + 16 * MIB;

const BAD: &str = "Повреждена структура ZIP-архива библиотеки.";
const FEATURE: &str = "Неподдерживаемые параметры ZIP. Используйте обычный ZIP без шифрования и дополнительных полей.";
const NAME: &str = "В ZIP найдено недопустимое имя, папка или ссылка.";
const DUPLICATE: &str = "В ZIP повторяется имя файла.";
const MANIFEST: &str = "В ZIP нет файла library.json.";
const LIMIT: &str = "Превышен предел размера ZIP, файла или числа записей библиотеки.";
const MEMORY: &str = "Недостаточно памяти для архива библиотеки.";
const DESCRIPTOR: u16 = 8;

// The PNUP4 transport has its own fixed inventory. This profile only reads
// ZIP structure; the caller must authenticate the original Portable and
// compare its exact PNFILES2/PNFILES3 inventory before installing or running it.
const SOFTWARE_LEGACY: [(&str, usize); 8] = [
    ("Pianino_Studio.exe", 64 * MIB),
    ("pianino-profile.exe", 64 * MIB),
    ("bank.bin", 128 * MIB),
    ("WebView2Loader.dll", 2 * MIB),
    ("README_RU.txt", 64 * 1024),
    ("build.json", 64 * 1024),
    ("THIRD_PARTY_NOTICES.txt", 256 * 1024),
    ("SHA256SUMS.txt", 4 * 1024),
];
const SOFTWARE: [(&str, usize); 15] = [
    SOFTWARE_LEGACY[0],
    SOFTWARE_LEGACY[1],
    SOFTWARE_LEGACY[2],
    SOFTWARE_LEGACY[3],
    SOFTWARE_LEGACY[4],
    SOFTWARE_LEGACY[5],
    SOFTWARE_LEGACY[6],
    ("fonts/Manrope-Bold.ttf", MIB),
    ("fonts/Manrope-OFL.txt", 16 * 1024),
    ("fonts/Manrope-Regular.ttf", MIB),
    ("fonts/Manrope-SemiBold.ttf", MIB),
    ("fonts/Unbounded-Medium.ttf", MIB),
    ("fonts/Unbounded-OFL.txt", 16 * 1024),
    ("fonts/font-provenance.json", 16 * 1024),
    SOFTWARE_LEGACY[7],
];
const SOFTWARE_HISTORICAL: [(&str, usize); 6] = [
    SOFTWARE_LEGACY[0],
    SOFTWARE_LEGACY[1],
    SOFTWARE_LEGACY[2],
    SOFTWARE_LEGACY[4],
    ("build.json", 8 * 1024),
    ("SHA256SUMS.txt", 2 * 1024),
];

fn member_limit(name: &str) -> Result<usize, &'static str> {
    if name == "library.json" {
        return Ok(16 * MIB);
    }
    let (folder, file) = name.split_once('/').ok_or(NAME)?;
    let (id, extension) = file.split_once('.').ok_or(NAME)?;
    if !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(NAME);
    }
    match (folder, id.len(), extension) {
        ("songs", 32, "autoplay" | "mid" | "midi" | "pianino" | "txt") => Ok(32 * MIB),
        ("covers", 32, "image") => Ok(2 * MIB),
        ("originals", 64, "mid") => Ok(128 * MIB),
        _ => Err(NAME),
    }
}

#[derive(Clone, Copy)]
enum Format {
    Library,
    Diagnostics,
    AudioEvidence,
    Preservation,
    MusicTransfer,
    Software,
    SoftwareHistorical,
    Models,
}

impl Format {
    fn member_limit(self, name: &str) -> Result<usize, &'static str> {
        match self {
            Self::Library => member_limit(name),
            Self::MusicTransfer => {
                if name == music_paths::MANIFEST {
                    Ok(music_paths::MAX_MANIFEST as usize)
                } else {
                    music_paths::limit(name)
                        .map(|limit| limit as usize)
                        .map_err(|_| NAME)
                }
            }
            Self::Models => match name {
                "models.manifest" => Ok(16 * 1024),
                "models.sig" | "publisher.rsa" => Ok(384),
                "LICENSE.txt" | "NOTICE.txt" | "Dettato-NOTICE.txt" => Ok(64 * 1024),
                "basic-pitch-icassp-2022.onnx" => Ok(128 * MIB),
                _ => {
                    let (folder, file) = name.split_once('/').ok_or(NAME)?;
                    if !matches!(
                        folder,
                        "dettato" | "dettato-evidence" | "dettato-grouper" | "dettato-drums"
                    ) {
                        return Err(NAME);
                    }
                    match file {
                        "config.json" => Ok(64 * 1024),
                        "model.safetensors" => Ok(128 * MIB),
                        _ => Err(NAME),
                    }
                }
            },
            Self::Software => SOFTWARE
                .iter()
                .find_map(|(allowed, limit)| (*allowed == name).then_some(*limit))
                .ok_or(NAME),
            Self::SoftwareHistorical => SOFTWARE_HISTORICAL
                .iter()
                .find_map(|(allowed, limit)| (*allowed == name).then_some(*limit))
                .ok_or(NAME),
            Self::Diagnostics => match name {
                "report.txt" | "system.txt" | "queue.txt" | "storage.txt" | "attempts.txt" => {
                    Ok(1024 * 1024)
                }
                "runtime.txt" => Ok(32 * MIB),
                "p09.txt" => Ok(8192),
                "recognition.txt" => Ok(8192),
                _ => Err(NAME),
            },
            Self::AudioEvidence => match name {
                "report.txt" | "capture.txt" | "recognition.txt" => Ok(MIB),
                "capture.wav" | "heard.mid" => Ok(32 * MIB),
                _ => Err(NAME),
            },
            Self::Preservation => match name {
                "library.json" => Ok(8 * MIB),
                "workspace.json" => Ok(4 * MIB),
                "report.txt" | "files.sha256" => Ok(3 * MIB),
                _ => {
                    let name = name.strip_prefix("trash/").ok_or(NAME)?;
                    let id = name.strip_suffix(".autoplay").ok_or(NAME)?;
                    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(NAME);
                    }
                    Ok(16 * MIB)
                }
            },
        }
    }

    fn total_limit(self) -> usize {
        match self {
            Self::Library => MAX_TOTAL,
            Self::MusicTransfer => music_paths::MAX_TOTAL as usize,
            Self::Diagnostics | Self::AudioEvidence => 32 * MIB,
            Self::Preservation => 96 * MIB,
            Self::Software | Self::SoftwareHistorical => 256 * MIB,
            Self::Models => 128 * MIB + 17 * 1024,
        }
    }

    fn archive_limit(self) -> usize {
        match self {
            Self::Library => MAX_ARCHIVE,
            Self::MusicTransfer => music_paths::MAX_TOTAL as usize,
            Self::Diagnostics | Self::AudioEvidence => 32 * MIB + 4096,
            Self::Preservation => 98 * MIB,
            Self::Software | Self::SoftwareHistorical => 512 * MIB,
            Self::Models => 130 * MIB,
        }
    }

    fn required(self) -> &'static str {
        match self {
            Self::Library => "library.json",
            Self::MusicTransfer => music_paths::MANIFEST,
            Self::Diagnostics | Self::AudioEvidence => "report.txt",
            Self::Preservation => "library.json",
            Self::Software | Self::SoftwareHistorical => "build.json",
            Self::Models => "models.manifest",
        }
    }

    fn file_limit(self) -> usize {
        match self {
            Self::Software => SOFTWARE.len(),
            Self::MusicTransfer => music_paths::MAX_FILES + 1,
            Self::SoftwareHistorical => SOFTWARE_HISTORICAL.len(),
            Self::Models => 14,
            _ => MAX_FILES,
        }
    }
}

#[derive(Default)]
struct Budget {
    names: BTreeSet<String>,
    total: usize,
}

impl Budget {
    #[cfg(test)]
    fn add(&mut self, name: &str, size: usize) -> Result<(), &'static str> {
        self.add_as(name, size, Format::Library)
    }

    #[cfg(test)]
    fn finish(self) -> Result<usize, &'static str> {
        self.finish_as(Format::Library)
    }

    fn add_as(&mut self, name: &str, size: usize, format: Format) -> Result<(), &'static str> {
        if size > format.member_limit(name)?
            || size > format.total_limit() - self.total
            || matches!(
                format,
                Format::Software
                    | Format::SoftwareHistorical
                    | Format::Models
                    | Format::MusicTransfer
            ) && size == 0
        {
            return Err(LIMIT);
        }
        if !self.names.insert(name.to_ascii_lowercase()) {
            return Err(DUPLICATE);
        }
        self.total += size;
        Ok(())
    }

    fn finish_as(self, format: Format) -> Result<usize, &'static str> {
        let matches = |payloads: &[(&str, usize)]| {
            self.names.len() == payloads.len()
                && payloads
                    .iter()
                    .all(|(name, _)| self.names.contains(&name.to_ascii_lowercase()))
        };
        if matches!(format, Format::Software) && !matches(&SOFTWARE) && !matches(&SOFTWARE_LEGACY)
            || matches!(format, Format::SoftwareHistorical) && !matches(&SOFTWARE_HISTORICAL)
        {
            return Err("В программном ZIP должен быть полный состав выбранной схемы.");
        }
        self.names
            .contains(format.required())
            .then_some(self.total)
            .ok_or(MANIFEST)
    }
}

// Offsets below are constants into already checked fixed-size headers.
fn word(header: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(header[at..at + 2].try_into().unwrap())
}

fn dword(header: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(header[at..at + 4].try_into().unwrap())
}

struct Member<'a> {
    name: &'a str,
    header: &'a [u8; 46],
    offset: usize,
    size: usize,
    body: &'a [u8],
}

impl<'a> Member<'a> {
    fn local(&mut self, record: &'a [u8]) -> Result<(), &'static str> {
        let (h, tail) = record.split_first_chunk::<30>().ok_or(BAD)?;
        let c = self.header;
        if &h[..4] != b"PK\x03\x04" || h[4..14] != c[6..16] || h[26..30] != c[28..32] {
            return Err(BAD);
        }
        let bytes = tail.strip_prefix(self.name.as_bytes()).ok_or(BAD)?;
        let (body, descriptor) = bytes.split_at_checked(dword(c, 20) as usize).ok_or(BAD)?;
        // A streaming writer may omit the three fields in the local header
        // only when the descriptor contains them. Use its exact span, since
        // the CRC itself can equal the optional descriptor signature.
        let fields = &c[16..28];
        if word(h, 6) & DESCRIPTOR == 0 {
            if !descriptor.is_empty() || &h[14..26] != fields {
                return Err(BAD);
            }
        } else if (h[14..26] != [0; 12] && &h[14..26] != fields)
            || !(descriptor == fields || descriptor.strip_prefix(b"PK\x07\x08") == Some(fields))
        {
            return Err(BAD);
        }
        self.body = body;
        Ok(())
    }
}

fn directory_as<'a>(
    data: &'a [u8],
    format: Format,
    checkpoint: &mut impl FnMut() -> Result<(), &'static str>,
) -> Result<Vec<Member<'a>>, &'static str> {
    checkpoint()?;
    if data.len() > format.archive_limit() {
        return Err(LIMIT);
    }
    // The bundle profile has no archive or member comments, ZIP64,
    // alternative Unicode paths, extra fields or self-extracting prefix.
    let (prefix, end) = data.split_last_chunk::<22>().ok_or(BAD)?;
    if &end[..4] != b"PK\x05\x06"
        || end[4..8] != [0; 4]
        || word(end, 8) != word(end, 10)
        || word(end, 20) != 0
    {
        return Err(BAD);
    }
    let count = word(end, 10) as usize;
    if count > format.file_limit() {
        return Err(LIMIT);
    }
    if matches!(format, Format::Software) && !matches!(count, 8 | 15)
        || matches!(format, Format::SoftwareHistorical) && count != 6
    {
        return Err(LIMIT);
    }
    let (records, mut central) = prefix
        .split_at_checked(dword(end, 16) as usize)
        .ok_or(BAD)?;
    if central.len() != dword(end, 12) as usize || central.len() < count * 46 {
        return Err(BAD);
    }
    let mut members = Vec::with_capacity(count);
    let mut budget = Budget::default();
    for _ in 0..count {
        checkpoint()?;
        let (h, rest) = central.split_first_chunk::<46>().ok_or(BAD)?;
        if &h[..4] != b"PK\x01\x02" {
            return Err(BAD);
        }
        let method = word(h, 10);
        let options = if method == 8 { 6 } else { 0 };
        if word(h, 6) > 20
            || !matches!(method, 0 | 8)
            || (!matches!(
                format,
                Format::Library
                    | Format::Software
                    | Format::SoftwareHistorical
                    | Format::Models
                    | Format::MusicTransfer
            ) && method != 0)
            || word(h, 8) & !(0x800 | DESCRIPTOR | options) != 0
            || h[30..36] != [0; 6]
        {
            return Err(FEATURE);
        }
        // Reject directories, volume labels, reparse points, symbolic links,
        // devices and other special Unix file types regardless of creator OS.
        let attrs = dword(h, 38);
        if attrs & 0x418 != 0 || !matches!(attrs >> 28, 0 | 8) {
            return Err(NAME);
        }
        let (name, next) = rest.split_at_checked(word(h, 28) as usize).ok_or(BAD)?;
        let name = std::str::from_utf8(name).map_err(|_| NAME)?;
        let size = dword(h, 24) as usize;
        budget.add_as(name, size, format)?;
        if method == 0 && size != dword(h, 20) as usize {
            return Err(BAD);
        }
        members.push(Member {
            name,
            header: h,
            offset: dword(h, 42) as usize,
            size,
            body: &[],
        });
        central = next;
    }
    budget.finish_as(format)?;
    if !central.is_empty() {
        return Err(BAD);
    }
    // A central directory need not list members in physical order.
    // Every byte before it must belong to exactly one local record.
    members.sort_unstable_by_key(|entry| entry.offset);
    let mut stop = records.len();
    for member in members.iter_mut().rev() {
        checkpoint()?;
        member.local(records.get(member.offset..stop).ok_or(BAD)?)?;
        stop = member.offset;
    }
    if stop != 0 {
        return Err(BAD);
    }
    Ok(members)
}

pub fn read(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::Library)
}

fn cancellation(stop: &AtomicBool) -> Result<(), &'static str> {
    if stop.load(Ordering::Acquire) {
        Err("Проверка отменена.")
    } else {
        Ok(())
    }
}

pub(crate) fn read_cancellable(
    data: &[u8],
    stop: &AtomicBool,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_selected_checked(data, Format::Library, |_| true, || cancellation(stop))
}

/// For a retry of an already fully validated library archive only. The
/// caller MUST first compare the SHA-256 of these exact bytes with the
/// retained review digest. Directory validation remains global and all
/// selected member CRCs are verified; no unselected payload is decoded.
pub(crate) fn read_reviewed_members(
    data: &[u8],
    names: &std::collections::HashSet<&str>,
    stop: &AtomicBool,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let files = read_selected_checked(
        data,
        Format::Library,
        |name| names.contains(name),
        || cancellation(stop),
    )?;
    if files.len() != names.len() {
        return Err("Не найдено проверенное вложение архива.".into());
    }
    Ok(files)
}

/// Read only an exact eight/fifteen-file software inventory. A successful ZIP parse
/// does not establish publisher trust, a signature, or permission to launch.
#[allow(dead_code)]
pub(crate) fn read_software(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::Software)
}

/// The historical six-file profile is never auto-detected by a current reader.
#[allow(dead_code)]
pub(crate) fn read_software_historical(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::SoftwareHistorical)
}

#[allow(dead_code)]
pub(crate) fn read_diagnostics(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::Diagnostics)
}

#[allow(dead_code)]
pub(crate) fn read_audio_evidence(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::AudioEvidence)
}

#[allow(dead_code)]
pub(crate) fn read_preservation(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::Preservation)
}

/// Full v2 transports the existing music-only package without adding paths.
#[allow(dead_code)]
pub(crate) fn read_music_transfer(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::MusicTransfer)
}

#[allow(dead_code)]
pub(crate) fn write_music_transfer(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    write_as(files, Format::MusicTransfer)
}

/// Parse every record, but inflate only the bounded authentication envelope.
/// The caller authenticates it before any model payload is decompressed.
#[allow(dead_code)]
pub(crate) fn read_model_envelope(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_selected(data, Format::Models, |name| {
        matches!(name, "models.manifest" | "models.sig" | "publisher.rsa")
    })
}

/// Model-specific ZIP transport bounds. Authentication and exact manifest
/// inventory remain the responsibility of model_package::Archive.
#[allow(dead_code)]
pub(crate) fn read_models(data: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_as(data, Format::Models)
}

#[cfg(test)]
#[allow(dead_code)]
pub(crate) fn write_models(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    write_as(files, Format::Models)
}

fn read_as(data: &[u8], format: Format) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_selected(data, format, |_| true)
}

fn read_selected(
    data: &[u8],
    format: Format,
    include: impl Fn(&str) -> bool,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    read_selected_checked(data, format, include, || Ok(()))
}

fn read_selected_checked(
    data: &[u8],
    format: Format,
    include: impl Fn(&str) -> bool,
    mut checkpoint: impl FnMut() -> Result<(), &'static str>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut files = BTreeMap::new();
    for member in directory_as(data, format, &mut checkpoint)? {
        checkpoint()?;
        if !include(member.name) {
            continue;
        }
        let bytes = if word(member.header, 10) == 8 {
            raw_checked(member.body, member.size, &mut checkpoint)?
        } else {
            let mut bytes = Vec::new();
            bytes.try_reserve_exact(member.size).map_err(|_| MEMORY)?;
            for chunk in member.body.chunks(64 * 1024) {
                checkpoint()?;
                bytes.extend_from_slice(chunk);
            }
            bytes
        };
        if crc32_checked(&bytes, &mut checkpoint)? != dword(member.header, 16) {
            return Err(format!("Не совпадает CRC-32 файла {}.", member.name));
        }
        files.insert(member.name.to_owned(), bytes);
    }
    checkpoint()?;
    Ok(files)
}

/// Deterministic STORE. All allowed names are ASCII, at most 78 bytes.
/// The file and size limits keep every offset well within a 32-bit ZIP.
#[allow(dead_code)] // Shared with the companion and exact wire-format regression tests.
pub fn write(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    write_as(files, Format::Library)
}

#[cfg(test)]
pub(crate) fn write_cancellable(
    files: &BTreeMap<String, Vec<u8>>,
    stop: &AtomicBool,
) -> Result<Vec<u8>, String> {
    write_as_checked(files, Format::Library, || cancellation(stop))
}

#[allow(dead_code)]
pub(crate) fn write_diagnostics(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    write_as(files, Format::Diagnostics)
}

#[allow(dead_code)]
pub(crate) fn write_audio_evidence(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    write_as(files, Format::AudioEvidence)
}

#[allow(dead_code)]
pub(crate) fn write_preservation(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    write_as(files, Format::Preservation)
}

fn write_as(files: &BTreeMap<String, Vec<u8>>, format: Format) -> Result<Vec<u8>, String> {
    write_as_checked(files, format, || Ok(()))
}

fn write_as_checked(
    files: &BTreeMap<String, Vec<u8>>,
    format: Format,
    mut checkpoint: impl FnMut() -> Result<(), &'static str>,
) -> Result<Vec<u8>, String> {
    let layout = StoreLayout::new(files, format, &mut checkpoint)?;
    let mut out = Vec::new();
    out.try_reserve_exact(layout.len).map_err(|_| MEMORY)?;
    layout.write_to(files, &mut out, &mut checkpoint)?;
    debug_assert_eq!(out.len(), layout.len);
    Ok(out)
}

const WRITE: &str = "Не удалось записать архив библиотеки.";

/// All offsets, sizes and CRCs are determined during the read-only review.
/// The payload map is immutable for the lifetime of its prepared plan.
struct StoreLayout {
    len: usize,
    headers: Vec<[u8; 30]>,
    central: Vec<u8>,
    end: [u8; 22],
}

impl StoreLayout {
    fn new(
        files: &BTreeMap<String, Vec<u8>>,
        format: Format,
        checkpoint: &mut impl FnMut() -> Result<(), &'static str>,
    ) -> Result<Self, String> {
        checkpoint()?;
        if files.len() > format.file_limit() {
            return Err(LIMIT.into());
        }
        let mut budget = Budget::default();
        let mut overhead = 22;
        for (name, bytes) in files {
            checkpoint()?;
            budget.add_as(name, bytes.len(), format)?;
            overhead += 30 + 46 + 2 * name.len();
        }
        let len = budget.finish_as(format)? + overhead;
        let mut headers = Vec::new();
        headers.try_reserve_exact(files.len()).map_err(|_| MEMORY)?;
        let mut central = Vec::new();
        let mut offset = 0u32;
        for (name, bytes) in files {
            checkpoint()?;
            let size = (bytes.len() as u32).to_le_bytes();
            let mut local = [0u8; 30];
            local[..4].copy_from_slice(b"PK\x03\x04");
            local[4] = 20;
            local[12] = 33;
            local[14..18].copy_from_slice(&crc32_checked(bytes, &mut *checkpoint)?.to_le_bytes());
            local[18..22].copy_from_slice(&size);
            local[22..26].copy_from_slice(&size);
            local[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
            let mut h = [0u8; 46];
            h[..4].copy_from_slice(b"PK\x01\x02");
            h[4] = 20;
            h[6..32].copy_from_slice(&local[4..30]);
            h[42..].copy_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(&h);
            central.extend_from_slice(name.as_bytes());
            offset += (30 + name.len() + bytes.len()) as u32;
            headers.push(local);
        }
        let mut end = [0u8; 22];
        end[..4].copy_from_slice(b"PK\x05\x06");
        let count = (files.len() as u16).to_le_bytes();
        end[8..10].copy_from_slice(&count);
        end[10..12].copy_from_slice(&count);
        end[12..16].copy_from_slice(&(central.len() as u32).to_le_bytes());
        end[16..20].copy_from_slice(&offset.to_le_bytes());
        debug_assert_eq!(offset as usize + central.len() + end.len(), len);
        checkpoint()?;
        Ok(Self {
            len,
            headers,
            central,
            end,
        })
    }

    fn write_to(
        &self,
        files: &BTreeMap<String, Vec<u8>>,
        mut out: impl Write,
        checkpoint: &mut impl FnMut() -> Result<(), &'static str>,
    ) -> Result<(), String> {
        for ((name, bytes), local) in files.iter().zip(&self.headers) {
            checkpoint()?;
            out.write_all(local).map_err(|_| WRITE)?;
            out.write_all(name.as_bytes()).map_err(|_| WRITE)?;
            for chunk in bytes.chunks(64 * 1024) {
                checkpoint()?;
                out.write_all(chunk).map_err(|_| WRITE)?;
            }
        }
        for chunk in self.central.chunks(64 * 1024) {
            checkpoint()?;
            out.write_all(chunk).map_err(|_| WRITE)?;
        }
        out.write_all(&self.end).map_err(|_| WRITE)?;
        checkpoint()?;
        Ok(())
    }
}

/// Review owns the validated musical bytes, never a second archive-sized
/// buffer. Confirmation streams the exact prepared STORE representation.
pub(crate) struct PreparedStore {
    files: BTreeMap<String, Vec<u8>>,
    layout: StoreLayout,
}

impl PreparedStore {
    pub(crate) fn new(files: BTreeMap<String, Vec<u8>>, stop: &AtomicBool) -> Result<Self, String> {
        let layout = StoreLayout::new(&files, Format::Library, &mut || cancellation(stop))?;
        Ok(Self { files, layout })
    }

    pub(crate) fn len(&self) -> usize {
        self.layout.len
    }

    #[cfg(test)]
    pub(crate) fn write_to(&self, out: impl Write) -> Result<(), String> {
        self.layout.write_to(&self.files, out, &mut || Ok(()))
    }

    pub(crate) fn write_to_cancellable(
        &self,
        out: impl Write,
        stop: &AtomicBool,
    ) -> Result<(), String> {
        self.layout
            .write_to(&self.files, out, &mut || cancellation(stop))
    }

    pub(crate) fn into_bytes(self, stop: &AtomicBool) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        out.try_reserve_exact(self.len()).map_err(|_| MEMORY)?;
        self.layout
            .write_to(&self.files, &mut out, &mut || cancellation(stop))?;
        Ok(out)
    }
}
