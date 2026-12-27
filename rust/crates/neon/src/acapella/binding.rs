//! Persistent P09 attachment metadata, separate from the MIDI library and
//! source audio. Loading a record never opens the audio or starts playback.
//! A song's stable library ID AND source digest are required.

use super::{audio::analysis::ScanProgress, metadata_writer};
use pianino_midi::project_file::{sha256, sha256_reader};
use pianino_output::OperationError;
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MAGIC: &[u8; 8] = b"PNVOCAL1";
const PENDING_MAGIC: &[u8; 8] = b"PNVOCAL2";
const MAX_PATH: usize = 32 * 1024;
const MAX_CATALOG_FILES: usize = 4096;
const MAX_CATALOG_TRACKS: usize = 256;
const MAX_RECORD: usize = 8 + 8 + 32 + 8 + 32 + 1 + 8 + 1 + 4 + MAX_PATH + 32;
const BAD: &str = "Повреждена привязка вокальной дорожки.";
const IO: &str = "Не удалось сохранить или прочитать привязку вокала.";
const CHANGED: &str = "Вокальный файл изменился. Выберите его заново.";
const CONFLICT: &str = "Привязка изменилась. Обновите настройки композиции.";
const BUSY: &str = "Привязка занята другой записью. Исходные данные не изменены.";
const CATALOG_CANCELLED: &str = "Чтение библиотеки вокала отменено.";
const RELINK: &str = "Параметры вокала перенесены. Нажмите «Найти» и выберите тот же аудиофайл перед прослушиванием или выступлением.";

#[path = "binding/portable.rs"]
mod portable;
pub use portable::Portable;
#[cfg(test)]
#[path = "binding/cancellation_tests.rs"]
mod cancellation_tests;
#[cfg(test)]
#[path = "binding/portable_tests.rs"]
mod portable_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SongIdentity {
    pub id: u64,
    pub digest: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub enabled: bool,
    pub volume: u8,
    pub offset_ms: i64,
    pub normalize: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            volume: 100,
            offset_ms: 0,
            normalize: false,
        }
    }
}

/// Editing granularity, not a persisted audio setting. The selected
/// offset remains an exact signed number of milliseconds in Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OffsetStep {
    #[default]
    Coarse,
    Fine,
    Exact,
}

impl OffsetStep {
    pub fn milliseconds(self) -> i64 {
        match self {
            Self::Coarse => 100,
            Self::Fine => 10,
            Self::Exact => 1,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Coarse => Self::Fine,
            Self::Fine => Self::Exact,
            Self::Exact => Self::Coarse,
        }
    }

    pub fn adjust(self, offset: i64, forward: bool) -> i64 {
        let step = self.milliseconds();
        offset.saturating_add(if forward { step } else { -step })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Fingerprint {
    bytes: u64,
    digest: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    song: SongIdentity,
    path: PathBuf,
    fingerprint: Fingerprint,
    needs_relink: bool,
    pub settings: Settings,
}

fn path_text(path: &Path) -> Result<&str, &'static str> {
    let text = path
        .to_str()
        .ok_or("Путь вокала должен быть корректным Unicode.")?;
    if !path.is_absolute() || text.is_empty() || text.len() > MAX_PATH || text.contains('\0') {
        return Err("Выберите локальный аудиофайл с полным путём.");
    }
    if !path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            ["mp3", "wav", "flac", "ogg"]
                .iter()
                .any(|s| ext.eq_ignore_ascii_case(s))
        })
    {
        return Err("Выберите MP3, WAV, FLAC или OGG.");
    }
    Ok(text)
}

fn fingerprint(path: &Path, stop: &AtomicBool) -> Result<Fingerprint, String> {
    path_text(path)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut input = options
        .open(path)
        .map_err(|_| "Вокальный файл недоступен.")?;
    fingerprint_open(path, &mut input, stop, None)
}

/// Report actual file bytes read, not elapsed time. The SHA-256 reader
/// and every source identity check are unchanged.
struct HashRead<'a, R> {
    input: R,
    progress: &'a ScanProgress,
    bytes: u64,
    total: u64,
    next: u64,
}

impl<R: Read> HashRead<'_, R> {
    fn boundary(total: u64, percent: u64) -> u64 {
        if percent >= 99 {
            return u64::MAX;
        }
        (u128::from(total) * u128::from(percent + 1)).div_ceil(100) as u64
    }
}

impl<R: Read> Read for HashRead<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.input.read(buf)?;
        self.bytes = self.bytes.saturating_add(n as u64);
        if self.bytes >= self.next {
            let percent = (u128::from(self.bytes) * 100 / u128::from(self.total)).min(99) as u64;
            self.progress.publish_hash(percent);
            self.next = Self::boundary(self.total, percent);
        }
        Ok(n)
    }
}

fn fingerprint_open(
    path: &Path,
    input: &mut File,
    stop: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> Result<Fingerprint, String> {
    fingerprint_open_typed(path, input, stop, progress).map_err(legacy_read_error)
}

fn legacy_read_error(error: OperationError) -> String {
    match error {
        OperationError::Cancelled => "Проверка вокального файла отменена.".into(),
        OperationError::Fault(error) => error,
    }
}

fn source_digest(input: impl Read, stop: &AtomicBool) -> Result<[u8; 32], OperationError> {
    // sha256_reader retries every Interrupted returned by the input. Its
    // own Interrupted outcome therefore comes only from a cancellation
    // checkpoint, never from a completed read failure or a later token.
    sha256_reader(input, stop).map_err(|error| match error.kind() {
        io::ErrorKind::Interrupted => OperationError::Cancelled,
        _ => OperationError::Fault("Не удалось прочитать вокальный файл.".into()),
    })
}

fn fingerprint_open_typed(
    path: &Path,
    input: &mut File,
    stop: &AtomicBool,
    progress: Option<&ScanProgress>,
) -> Result<Fingerprint, OperationError> {
    let before = input.metadata().map_err(|_| IO)?;
    if !before.is_file() || before.len() == 0 {
        return Err("Выберите непустой обычный аудиофайл.".into());
    }
    let modified = before.modified().map_err(|_| IO)?;
    let digest = if let Some(progress) = progress {
        let total = before.len();
        progress.publish_hash(0);
        source_digest(
            HashRead {
                input: &mut *input,
                progress,
                bytes: 0,
                total,
                next: HashRead::<&mut File>::boundary(total, 0),
            },
            stop,
        )
    } else {
        source_digest(&mut *input, stop)
    }?;
    let after = input.metadata().map_err(|_| IO)?;
    #[cfg(windows)]
    let current_file =
        crate::file_identity::reopen_same(input, path, false).map_err(|_| CHANGED)?;
    #[cfg(windows)]
    let current = current_file.metadata().map_err(|_| CHANGED)?;
    #[cfg(not(windows))]
    let current = fs::metadata(path).map_err(|_| CHANGED)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // Compare the same inode and change clock before and after hashing.
        let identity = |m: &fs::Metadata| (m.dev(), m.ino(), m.ctime(), m.ctime_nsec());
        if identity(&before) != identity(&after) || identity(&after) != identity(&current) {
            return Err(CHANGED.into());
        }
    }
    if after.len() != before.len()
        || after.modified().map_err(|_| IO)? != modified
        || !current.is_file()
        || current.len() != before.len()
        || current.modified().map_err(|_| IO)? != modified
    {
        return Err(CHANGED.into());
    }
    Ok(Fingerprint {
        bytes: before.len(),
        digest,
    })
}

/// Local Windows read lease. Deny write/delete sharing while the decoder
/// uses the selected file, including on a compressed restart. This does
/// not claim protection against a filesystem or privileged OS failure.
#[cfg(windows)]
pub(crate) struct PinnedSource {
    file: File,
    path: PathBuf,
    canonical: PathBuf,
    bytes: u64,
    modified: std::time::SystemTime,
}

#[cfg(windows)]
impl PinnedSource {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Revalidate the path at each decoder open, without rereading the
    /// complete source. The verified file remains read-locked throughout.
    #[cfg(test)]
    pub(crate) fn check_path(&self, stop: &AtomicBool) -> Result<(), String> {
        self.check_path_typed(stop).map_err(legacy_read_error)
    }

    pub(crate) fn check_path_typed(&self, stop: &AtomicBool) -> Result<(), OperationError> {
        OperationError::check_stop(stop)?;
        if fs::canonicalize(&self.path).map_err(|_| CHANGED)? != self.canonical {
            return Err(CHANGED.into());
        }
        let held = self.file.metadata().map_err(|_| CHANGED)?;
        let current_file = crate::file_identity::reopen_same(&self.file, &self.path, false)
            .map_err(|_| CHANGED)?;
        let current = current_file.metadata().map_err(|_| CHANGED)?;
        for info in [held, current] {
            if !info.is_file()
                || info.len() != self.bytes
                || info.modified().map_err(|_| CHANGED)? != self.modified
            {
                return Err(CHANGED.into());
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
impl PinnedSource {
    /// Open and hash once under the read-only lease. Selection and
    /// preparation can share this same verified handle.
    fn open_typed(
        path: &Path,
        stop: &AtomicBool,
        progress: Option<&ScanProgress>,
    ) -> Result<(Self, Fingerprint), OperationError> {
        use std::{
            os::windows::fs::OpenOptionsExt,
            path::{Component, Prefix},
        };

        path_text(path)?;
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return Err("Выберите локальный вокальный файл на диске.".into());
        }
        OperationError::check_stop(stop)?;
        let canonical = fs::canonicalize(path).map_err(|_| CHANGED)?;
        let mut file = File::options()
            .read(true)
            .share_mode(1) // FILE_SHARE_READ; deny write and delete.
            .open(path)
            .map_err(|_| "Вокальный файл недоступен или открыт для изменения.")?;
        let fingerprint = fingerprint_open_typed(path, &mut file, stop, progress)?;
        let pin = Self {
            modified: file.metadata().and_then(|m| m.modified()).map_err(|_| IO)?,
            file,
            path: path.to_path_buf(),
            canonical,
            bytes: fingerprint.bytes,
        };
        pin.check_path_typed(stop)?;
        Ok((pin, fingerprint))
    }
}

impl Binding {
    /// Acquire a read-only source lease and verify the saved identity.
    #[cfg(windows)]
    pub(crate) fn pin(&self, stop: &AtomicBool) -> Result<PinnedSource, String> {
        self.pin_tracked(stop, None)
    }

    #[cfg(windows)]
    pub(crate) fn pin_tracked(
        &self,
        stop: &AtomicBool,
        progress: Option<&ScanProgress>,
    ) -> Result<PinnedSource, String> {
        self.pin_tracked_typed(stop, progress)
            .map_err(legacy_read_error)
    }

    #[cfg(windows)]
    pub(crate) fn pin_tracked_typed(
        &self,
        stop: &AtomicBool,
        progress: Option<&ScanProgress>,
    ) -> Result<PinnedSource, OperationError> {
        self.require_local()?;
        let (pin, fingerprint) = PinnedSource::open_typed(&self.path, stop, progress)?;
        if fingerprint != self.fingerprint {
            return Err(CHANGED.into());
        }
        Ok(pin)
    }

    #[cfg(windows)]
    pub(crate) fn attach_pinned_typed(
        song: SongIdentity,
        path: PathBuf,
        settings: Settings,
        stop: &AtomicBool,
        progress: Option<&ScanProgress>,
    ) -> Result<(Self, PinnedSource), OperationError> {
        if song.id == 0 || settings.volume > 100 {
            return Err(BAD.into());
        }
        let (pin, fingerprint) = PinnedSource::open_typed(&path, stop, progress)?;
        let binding = Self {
            song,
            path,
            fingerprint,
            needs_relink: false,
            settings,
        };
        Ok((binding, pin))
    }

    #[cfg(windows)]
    pub(crate) fn reuse_pinned_typed(
        &self,
        song: SongIdentity,
        settings: Settings,
        stop: &AtomicBool,
        progress: Option<&ScanProgress>,
    ) -> Result<(Self, PinnedSource), OperationError> {
        if song.id == 0 || settings.volume > 100 {
            return Err(BAD.into());
        }
        let pin = self.pin_tracked_typed(stop, progress)?;
        let binding = Self {
            song,
            path: self.path.clone(),
            fingerprint: self.fingerprint,
            needs_relink: false,
            settings,
        };
        Ok((binding, pin))
    }

    #[cfg(windows)]
    pub(crate) fn relocate_pinned_typed(
        mut self,
        path: PathBuf,
        stop: &AtomicBool,
        progress: Option<&ScanProgress>,
    ) -> Result<(Self, PinnedSource), OperationError> {
        let (pin, fingerprint) = PinnedSource::open_typed(&path, stop, progress)?;
        if fingerprint != self.fingerprint {
            return Err(CHANGED.into());
        }
        self.path = path;
        self.needs_relink = false;
        Ok((self, pin))
    }

    /// Hash the chosen file on a cancellable worker. This validates identity,
    /// not codec contents; the decoder must separately validate before play.
    pub fn attach(
        song: SongIdentity,
        path: PathBuf,
        settings: Settings,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        if song.id == 0 || settings.volume > 100 {
            return Err(BAD.into());
        }
        let fingerprint = fingerprint(&path, stop)?;
        Ok(Self {
            song,
            path,
            fingerprint,
            needs_relink: false,
            settings,
        })
    }

    pub fn song(&self) -> SongIdentity {
        self.song
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Saved source size is only a cheap availability hint. A matching size
    /// never authorizes reuse; verify still checks the complete source hash.
    pub(super) fn source_bytes(&self) -> u64 {
        self.fingerprint.bytes
    }

    /// Pending records contain only a display name, never a usable relative
    /// path. Only explicit relocation with matching bytes makes them local.
    pub fn needs_relink(&self) -> bool {
        self.needs_relink
    }

    fn require_local(&self) -> Result<(), &'static str> {
        if self.needs_relink {
            Err(RELINK)
        } else {
            Ok(())
        }
    }

    /// Export saved metadata even when an external file is absent. Playback
    /// and relocation authenticate its bytes separately, never its basename.
    pub fn portable(&self) -> Result<Portable, &'static str> {
        let filename = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(BAD)?
            .to_owned();
        let value = Portable {
            filename,
            bytes: self.fingerprint.bytes,
            digest: self.fingerprint.digest,
            settings: self.settings,
        };
        value.validate()?;
        Ok(value)
    }

    /// Bind portable metadata to the checked, local composition identity.
    /// Importing cannot open a file, activate a device or perform input.
    pub fn from_portable(song: SongIdentity, value: &Portable) -> Result<Self, &'static str> {
        value.validate()?;
        if song.id == 0 {
            return Err(BAD);
        }
        Ok(Self {
            song,
            path: PathBuf::from(&value.filename),
            fingerprint: Fingerprint {
                bytes: value.bytes,
                digest: value.digest,
            },
            needs_relink: true,
            settings: value.settings,
        })
    }

    /// Match the exact source identity, not the song or editable settings.
    /// A cached analysis still needs a fresh read lease and SHA-256 check.
    pub(crate) fn same_audio_source(&self, other: &Self) -> bool {
        !self.needs_relink
            && !other.needs_relink
            && self.path == other.path
            && self.fingerprint == other.fingerprint
    }

    pub fn verify(&self, stop: &AtomicBool) -> Result<(), String> {
        self.require_local()?;
        if fingerprint(&self.path, stop)? != self.fingerprint {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    /// Reuse only the verified audio identity; never import another
    /// composition's enable flag, offset, volume, or normalization.
    pub fn reuse_for(
        &self,
        song: SongIdentity,
        settings: Settings,
        stop: &AtomicBool,
    ) -> Result<Self, String> {
        if song.id == 0 || settings.volume > 100 {
            return Err(BAD.into());
        }
        self.verify(stop)?;
        Ok(Self {
            song,
            path: self.path.clone(),
            fingerprint: self.fingerprint,
            needs_relink: false,
            settings,
        })
    }

    /// A moved file must have the same digest; replacing content is explicit.
    pub fn relocate(&mut self, path: PathBuf, stop: &AtomicBool) -> Result<(), String> {
        if fingerprint(&path, stop)? != self.fingerprint {
            return Err(CHANGED.into());
        }
        self.path = path;
        self.needs_relink = false;
        Ok(())
    }

    pub fn replace_audio(&mut self, path: PathBuf, stop: &AtomicBool) -> Result<(), String> {
        let next = Self::attach(self.song, path, self.settings, stop)?;
        *self = next;
        Ok(())
    }

    fn encode(&self) -> Result<Vec<u8>, &'static str> {
        let path = if self.needs_relink {
            self.portable()?.validate()?;
            self.path.to_str().ok_or(BAD)?
        } else {
            path_text(&self.path)?
        };
        if self.song.id == 0 || self.settings.volume > 100 || self.fingerprint.bytes == 0 {
            return Err(BAD);
        }
        let mut bytes = if self.needs_relink {
            PENDING_MAGIC.to_vec()
        } else {
            MAGIC.to_vec()
        };
        bytes.extend(self.song.id.to_le_bytes());
        bytes.extend(self.song.digest);
        bytes.extend(self.fingerprint.bytes.to_le_bytes());
        bytes.extend(self.fingerprint.digest);
        bytes.push(self.settings.volume);
        bytes.extend(self.settings.offset_ms.to_le_bytes());
        bytes.push(u8::from(self.settings.enabled) | (u8::from(self.settings.normalize) << 1));
        bytes.extend((path.len() as u32).to_le_bytes());
        bytes.extend(path.as_bytes());
        bytes.extend(sha256(&bytes));
        Ok(bytes)
    }

    fn decode(bytes: &[u8], expected: SongIdentity) -> Option<Self> {
        fn take<const N: usize>(raw: &mut &[u8]) -> Option<[u8; N]> {
            let (field, tail) = raw.split_first_chunk()?;
            *raw = tail;
            Some(*field)
        }
        if bytes.len() > MAX_RECORD {
            return None;
        }
        let (payload, digest) = bytes.split_last_chunk::<32>()?;
        if sha256(payload) != *digest {
            return None;
        }
        let (needs_relink, mut raw) = if let Some(raw) = payload.strip_prefix(PENDING_MAGIC) {
            (true, raw)
        } else {
            (false, payload.strip_prefix(MAGIC)?)
        };
        let song = SongIdentity {
            id: u64::from_le_bytes(take(&mut raw)?),
            digest: take(&mut raw)?,
        };
        let fingerprint = Fingerprint {
            bytes: u64::from_le_bytes(take(&mut raw)?),
            digest: take(&mut raw)?,
        };
        let [volume] = take(&mut raw)?;
        let offset_ms = i64::from_le_bytes(take(&mut raw)?);
        let [flags] = take(&mut raw)?;
        let len = u32::from_le_bytes(take(&mut raw)?) as usize;
        if song != expected
            || song.id == 0
            || fingerprint.bytes == 0
            || volume > 100
            || flags & !3 != 0
            || raw.len() != len
        {
            return None;
        }
        let path = PathBuf::from(std::str::from_utf8(raw).ok()?);
        let binding = Self {
            song,
            path,
            fingerprint,
            needs_relink,
            settings: Settings {
                enabled: flags & 1 != 0,
                normalize: flags & 2 != 0,
                volume,
                offset_ms,
            },
        };
        if needs_relink {
            let value = binding.portable().ok()?;
            if binding.path.to_str()? != value.filename {
                return None;
            }
        } else {
            path_text(&binding.path).ok()?;
        }
        Some(binding)
    }
}

#[derive(Default)]
pub struct Catalog {
    pub tracks: Vec<Binding>,
    pub skipped: usize,
    pub truncated: bool,
    linked: Vec<Vec<SongIdentity>>,
}

impl Catalog {
    /// All metadata owners of this exact path/fingerprint pair. Different
    /// song settings still contribute one audio row and distinct links.
    pub fn linked_songs(&self, source: &Binding) -> &[SongIdentity] {
        self.tracks
            .iter()
            .zip(&self.linked)
            .find(|(track, _)| track.same_audio_source(source))
            .map_or(&[], |(_, linked)| linked.as_slice())
    }
}

fn record_identity(path: &Path) -> Option<SongIdentity> {
    if path.extension()?.to_str()? != "pnv" {
        return None;
    }
    let (id, digest) = path.file_stem()?.to_str()?.split_once('-')?;
    if id.len() != 16
        || digest.len() != 64
        || !id
            .bytes()
            .chain(digest.bytes())
            .all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let id = u64::from_str_radix(id, 16).ok()?;
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&digest[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(SongIdentity { id, digest: bytes })
}

pub struct Store {
    root: PathBuf,
}

impl Store {
    /// Supply the current profile root, never a legacy profile directory.
    pub fn new(profile: &Path) -> Self {
        Self {
            root: profile.join("vocals.v1"),
        }
    }

    fn record(&self, song: SongIdentity) -> Result<PathBuf, &'static str> {
        if !self.root.is_absolute() || song.id == 0 {
            return Err(BAD);
        }
        use std::fmt::Write as _;
        let mut name = format!("{:016x}-", song.id);
        for byte in song.digest {
            write!(name, "{byte:02x}").expect("write to string");
        }
        Ok(self.root.join(format!("{name}.pnv")))
    }

    fn check_missing_storage(&self) -> Result<(), &'static str> {
        // Windows can report NotFound for a child of an ordinary file. A
        // missing record/root is benign only below an existing directory.
        // Locate entries without following links, then follow the first one:
        // valid directory links keep working; dangling links are not absence.
        for path in self.root.ancestors() {
            match fs::symlink_metadata(path) {
                Ok(_) => {
                    return match fs::metadata(path) {
                        Ok(metadata) if metadata.is_dir() => Ok(()),
                        _ => Err(IO),
                    };
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Err(IO),
            }
        }
        Err(IO)
    }

    pub fn load(&self, song: SongIdentity) -> Result<Option<Binding>, &'static str> {
        match File::open(self.record(song)?) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_RECORD as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| IO)?;
                Binding::decode(&bytes, song).map(Some).ok_or(BAD)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.check_missing_storage()?;
                Ok(None)
            }
            Err(_) => Err(IO),
        }
    }

    /// Read only bounded metadata records; never decode or open audio
    /// while listing the saved vocal library. Selection is verified
    /// separately by reuse_for. Invalid records are not rewritten.
    pub fn catalog(&self, stop: &AtomicBool) -> Result<Catalog, &'static str> {
        self.catalog_with(|| {
            if stop.load(Ordering::Acquire) {
                Err(CATALOG_CANCELLED)
            } else {
                Ok(())
            }
        })
    }

    /// Keep cancellation separate from storage faults for workers which may
    /// receive a late Stop after this operation has already failed.
    pub fn catalog_typed(&self, stop: &AtomicBool) -> Result<Catalog, OperationError> {
        self.catalog_with(|| OperationError::check_stop(stop))
    }

    fn catalog_with<E: From<&'static str>>(
        &self,
        check: impl Fn() -> Result<(), E>,
    ) -> Result<Catalog, E> {
        if !self.root.is_absolute() {
            return Err(BAD.into());
        }
        // Cancellation is also authoritative when the folder is missing
        // or empty. Never publish an empty success after a cancelled scan.
        check()?;
        let mut catalog = Catalog::default();
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.check_missing_storage()?;
                check()?;
                return Ok(catalog);
            }
            Err(_) => return Err(IO.into()),
        };
        let mut records = Vec::new();
        for (i, entry) in entries.enumerate() {
            check()?;
            if i >= MAX_CATALOG_FILES {
                catalog.truncated = true;
                break;
            }
            let Ok(entry) = entry else {
                catalog.skipped += 1;
                continue;
            };
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("pnv") {
                continue;
            }
            if let Some(song) = record_identity(&path)
                && entry.file_type().is_ok_and(|t| t.is_file())
                && self.record(song).is_ok_and(|canonical| canonical == path)
            {
                records.push((path, song));
            } else {
                catalog.skipped += 1;
            }
        }
        check()?;
        records.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        // Preserve the exact first record in canonical metadata order.
        // Index only accepted full fingerprint/path pairs; duplicate checks
        // no longer rescan every retained track. No source audio is opened.
        let mut seen: HashMap<Fingerprint, HashMap<PathBuf, usize>> = HashMap::new();
        for (_, song) in records {
            check()?;
            let Ok(Some(binding)) = self.load(song) else {
                catalog.skipped += 1;
                continue;
            };
            if binding.needs_relink() {
                continue;
            }
            let paths = seen.entry(binding.fingerprint).or_default();
            if let Some(&index) = paths.get(&binding.path) {
                catalog.linked[index].push(binding.song());
                continue;
            }
            if catalog.tracks.len() == MAX_CATALOG_TRACKS {
                catalog.truncated = true;
                // Keep collecting owners of already listed sources up to
                // the existing bounded record budget.
                continue;
            }
            paths.insert(binding.path.clone(), catalog.tracks.len());
            catalog.linked.push(vec![binding.song()]);
            catalog.tracks.push(binding);
        }
        check()?;
        let mut ordered: Vec<_> = catalog.tracks.into_iter().zip(catalog.linked).collect();
        ordered.sort_by(|(a, _), (b, _)| {
            a.path
                .cmp(&b.path)
                .then_with(|| a.fingerprint.digest.cmp(&b.fingerprint.digest))
        });
        (catalog.tracks, catalog.linked) = ordered.into_iter().unzip();
        check()?;
        Ok(catalog)
    }

    /// Compare the displayed revision under a native store lease. The
    /// existing record and original MIDI/audio remain authoritative until
    /// the exact new metadata has been synced and atomically published.
    pub fn save(&self, next: &Binding, expected: Option<&Binding>) -> Result<(), &'static str> {
        let bytes = next.encode()?;
        let mut writer = metadata_writer::Writer::begin(&self.record(next.song)?, MAX_RECORD)
            .map_err(write_error)?;
        let current = writer.current().map_err(write_error)?;
        let stored = current
            .as_deref()
            .map(|raw| Binding::decode(raw, next.song).ok_or(BAD))
            .transpose()?;
        if stored.as_ref() != expected {
            return Err(CONFLICT);
        }
        writer
            .publish(&bytes, current.as_deref())
            .map_err(write_error)
    }

    pub fn remove(&self, expected: &Binding) -> Result<(), &'static str> {
        let mut writer = metadata_writer::Writer::begin(&self.record(expected.song)?, MAX_RECORD)
            .map_err(write_error)?;
        let current = writer.current().map_err(write_error)?.ok_or(CONFLICT)?;
        if Binding::decode(&current, expected.song).ok_or(BAD)? != *expected {
            return Err(CONFLICT);
        }
        writer.remove(&current).map_err(write_error)
    }
}

fn write_error(error: metadata_writer::Fault) -> &'static str {
    match error {
        metadata_writer::Fault::Busy => BUSY,
        metadata_writer::Fault::Conflict => CONFLICT,
        metadata_writer::Fault::Unknown => {
            "Неизвестная незавершённая привязка вокала. Файлы сохранены."
        }
        metadata_writer::Fault::Full => {
            "Достигнут предел сохранённых незавершённых привязок вокала."
        }
        metadata_writer::Fault::Io => IO,
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_fs::TestDir;
    use super::*;

    #[test]
    fn offset_editing_supports_signed_milliseconds_without_rounding_or_overflow() {
        let coarse = OffsetStep::default();
        let fine = coarse.next();
        let exact = fine.next();
        assert_eq!(
            [
                coarse.milliseconds(),
                fine.milliseconds(),
                exact.milliseconds()
            ],
            [100, 10, 1]
        );
        assert_eq!(exact.next(), coarse);
        let offset = coarse.adjust(0, false);
        let offset = fine.adjust(offset, true);
        let offset = exact.adjust(offset, false);
        assert_eq!(offset, -91);
        assert_eq!(exact.adjust(offset, true), -90);
        assert_eq!(exact.adjust(i64::MAX, true), i64::MAX);
        assert_eq!(exact.adjust(i64::MIN, false), i64::MIN);
    }

    fn song(id: u64, version: u8) -> SongIdentity {
        SongIdentity {
            id,
            digest: [version; 32],
        }
    }

    #[test]
    fn per_song_settings_persist_without_copying_or_changing_audio() {
        let fixture = TestDir::new("binding");
        let path = fixture.file("Вокал.MP3", b"original bytes");
        let stop = AtomicBool::new(false);
        let settings = Settings {
            enabled: true,
            volume: 73,
            offset_ms: -1234,
            normalize: true,
        };
        let one = Binding::attach(song(1, 2), path.clone(), settings, &stop).unwrap();
        let two = Binding::attach(song(2, 2), path.clone(), Settings::default(), &stop).unwrap();
        let store = Store::new(&fixture.0);
        store.save(&one, None).unwrap();
        store.save(&two, None).unwrap();
        let reopened = Store::new(&fixture.0);
        assert_eq!(reopened.load(one.song()).unwrap(), Some(one.clone()));
        assert_eq!(reopened.load(two.song()).unwrap(), Some(two.clone()));
        assert_eq!(reopened.load(song(1, 3)).unwrap(), None);
        reopened.remove(&one).unwrap();
        assert_eq!(reopened.load(one.song()).unwrap(), None);
        assert_eq!(reopened.load(two.song()).unwrap(), Some(two));
        assert_eq!(fs::read(path).unwrap(), b"original bytes");
    }

    #[test]
    fn catalog_deduplicates_audio_but_reuse_keeps_target_settings() {
        let fixture = TestDir::new("catalog");
        let stop = AtomicBool::new(false);
        let path = fixture.file("same.wav", b"original");
        let store = Store::new(&fixture.0);
        let mut settings = Settings {
            enabled: true,
            offset_ms: 1500,
            volume: 40,
            normalize: true,
        };
        let a = Binding::attach(song(1, 1), path.clone(), settings, &stop).unwrap();
        store.save(&a, None).unwrap();
        settings.offset_ms = -200;
        let b = a.reuse_for(song(2, 1), settings, &stop).unwrap();
        store.save(&b, None).unwrap();
        let bad = store.record(song(3, 1)).unwrap();
        fs::write(&bad, b"invalid metadata").unwrap();
        let catalog = store.catalog(&stop).unwrap();
        assert_eq!(catalog.tracks.len(), 1);
        assert_eq!(catalog.skipped, 1);
        assert!(!catalog.truncated);
        let c = catalog.tracks[0]
            .reuse_for(song(4, 1), Settings::default(), &stop)
            .unwrap();
        assert_eq!(c.settings, Settings::default());
        store.save(&c, None).unwrap();
        assert_eq!(store.load(a.song()).unwrap(), Some(a));
        assert_eq!(store.load(b.song()).unwrap(), Some(b));
        assert_eq!(fs::read(bad).unwrap(), b"invalid metadata");
        fs::write(&path, b"changed").unwrap();
        assert!(
            catalog.tracks[0]
                .reuse_for(song(5, 1), settings, &stop)
                .is_err()
        );
        assert_eq!(store.load(song(5, 1)).unwrap(), None);
        stop.store(true, Ordering::Release);
        assert!(store.catalog(&stop).is_err());
    }

    #[test]
    fn catalog_cancelled_missing_or_empty_directory_never_returns_success() {
        let fixture = TestDir::new("catalog-empty-cancel");
        let store = Store::new(&fixture.0);
        let stop = AtomicBool::new(true);
        assert_eq!(store.catalog(&stop).err(), Some(CATALOG_CANCELLED));
        assert!(!store.root.exists());
        fs::create_dir_all(&store.root).unwrap();
        assert_eq!(store.catalog(&stop).err(), Some(CATALOG_CANCELLED));
        stop.store(false, Ordering::Release);
        let catalog = store.catalog(&stop).unwrap();
        assert!(catalog.tracks.is_empty() && !catalog.truncated);
        assert_eq!(fs::read_dir(&store.root).unwrap().count(), 0);
    }

    #[test]
    fn indexed_catalog_matches_scalar_full_identity_and_truncation() {
        let fixture = TestDir::new("catalog-indexed");
        let store = Store::new(&fixture.0);
        fs::create_dir_all(&store.root).unwrap();
        let stop = AtomicBool::new(false);
        let mut expected: Vec<Binding> = Vec::new();
        let mut truncated = false;
        let mut original = Vec::new();
        // Repeated paths with different bytes/digests, repeated fingerprints
        // in different directories, and duplicates with different settings.
        for i in 0..600u64 {
            let group = i / 2;
            let binding = Binding {
                song: song(i + 1, 1),
                path: fixture.0.join(format!("v-{}/Same.wav", group % 101)),
                fingerprint: Fingerprint {
                    bytes: group % 3 + 1,
                    digest: [(group % 5) as u8; 32],
                },
                needs_relink: false,
                settings: Settings {
                    volume: (i % 101) as u8,
                    ..Settings::default()
                },
            };
            let path = store.record(binding.song()).unwrap();
            let bytes = binding.encode().unwrap();
            fs::write(&path, &bytes).unwrap();
            original.push((path, bytes));
            if !truncated
                && !expected
                    .iter()
                    .any(|old| old.path == binding.path && old.fingerprint == binding.fingerprint)
            {
                if expected.len() == MAX_CATALOG_TRACKS {
                    truncated = true;
                } else {
                    expected.push(binding);
                }
            }
        }
        expected.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then_with(|| a.fingerprint.digest.cmp(&b.fingerprint.digest))
        });
        // This metadata owner sorts after every omitted unique source.
        // Reaching the row limit must not hide links to a retained row.
        let mut late = expected[0].clone();
        late.song = song(1001, 1);
        let path = store.record(late.song()).unwrap();
        let bytes = late.encode().unwrap();
        fs::write(&path, &bytes).unwrap();
        original.push((path, bytes));
        let catalog = store.catalog(&stop).unwrap();
        assert!(truncated && catalog.truncated);
        assert_eq!(catalog.tracks, expected);
        assert_eq!(catalog.linked_songs(&late).last(), Some(&late.song()));
        assert_eq!(catalog.linked_songs(&late).len(), 3);
        assert_eq!(catalog.skipped, 0);
        for (path, bytes) in original {
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
        // Every audio path was deliberately absent; enumeration must never
        // open a source or silently replace a missing file.
        assert!(catalog.tracks.iter().all(|track| !track.path().exists()));
    }

    #[test]
    fn move_requires_identical_bytes_and_replace_preserves_settings() {
        let fixture = TestDir::new("binding");
        let stop = AtomicBool::new(false);
        let a = fixture.file("a.wav", b"original");
        let b = fixture.file("b.wav", b"original");
        let c = fixture.file("c.mp3", b"different");
        let settings = Settings {
            offset_ms: 500,
            ..Settings::default()
        };
        let mut binding = Binding::attach(song(1, 1), a.clone(), settings, &stop).unwrap();
        assert!(binding.relocate(c.clone(), &stop).is_err());
        assert_eq!(binding.path(), a);
        fs::remove_file(&a).unwrap();
        assert!(binding.verify(&stop).is_err());
        binding.relocate(b.clone(), &stop).unwrap();
        binding.verify(&stop).unwrap();
        fs::write(&b, b"modified").unwrap();
        assert!(binding.verify(&stop).is_err());
        binding.replace_audio(c.clone(), &stop).unwrap();
        assert_eq!(binding.path(), c);
        assert_eq!(binding.settings, settings);
        binding.verify(&stop).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn pinned_source_denies_mutation_and_releases_on_drop() {
        let fixture = TestDir::new("pin");
        let path = fixture.file("original.wav", b"original PCM");
        let moved = fixture.0.join("moved.wav");
        let stop = AtomicBool::new(false);
        let binding =
            Binding::attach(song(1, 1), path.clone(), Settings::default(), &stop).unwrap();
        let pin = binding.pin(&stop).unwrap();
        assert_eq!(fs::read(pin.path()).unwrap(), b"original PCM");
        assert!(File::options().write(true).open(&path).is_err());
        assert!(fs::rename(&path, &moved).is_err());
        assert!(fs::remove_file(&path).is_err());
        pin.check_path(&stop).unwrap();
        stop.store(true, Ordering::Release);
        assert!(pin.check_path(&stop).is_err());
        drop(pin);
        stop.store(false, Ordering::Release);
        fs::rename(&path, &moved).unwrap();
        let mut binding = binding;
        binding.relocate(moved.clone(), &stop).unwrap();
        fs::write(&moved, b"changed! PCM").unwrap();
        assert!(binding.pin(&stop).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn pinned_vocal_refuses_distinct_object_with_same_bytes_and_time() {
        let fixture = TestDir::new("pin-object");
        let path = fixture.file("original.wav", b"original PCM");
        let other = fixture.file("other.wav", b"original PCM");
        let alias = fixture.0.join("alias.wav");
        let stop = AtomicBool::new(false);
        let binding =
            Binding::attach(song(1, 1), path.clone(), Settings::default(), &stop).unwrap();
        fs::hard_link(&path, &alias).unwrap();
        let mut pin = binding.pin(&stop).unwrap();
        File::options()
            .write(true)
            .open(&other)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(pin.modified))
            .unwrap();
        assert!(crate::file_identity::reopen_same(&pin.file, &alias, false).is_ok());
        assert!(crate::file_identity::reopen_same(&pin.file, &other, false).is_err());
        assert_eq!(
            fs::metadata(&other).unwrap().modified().unwrap(),
            pin.modified
        );
        assert_eq!(fs::metadata(&other).unwrap().len(), pin.bytes);
        // Deterministically emulate the result of resolving a redirected
        // parent to another object, without relying on junction privileges
        // or racing a filesystem operation on a CI runner.
        pin.path = other.clone();
        pin.canonical = fs::canonicalize(&other).unwrap();
        assert_eq!(pin.check_path(&stop), Err(CHANGED.into()));
        assert_eq!(fs::read(path).unwrap(), b"original PCM");
        assert_eq!(fs::read(other).unwrap(), b"original PCM");
    }

    #[cfg(unix)]
    #[test]
    fn vocal_fingerprint_refuses_other_inode_with_same_length_and_time() {
        let fixture = TestDir::new("fingerprint-object");
        let path = fixture.file("original.wav", b"original PCM");
        let other = fixture.file("other.wav", b"original PCM");
        let mut file = File::open(&path).unwrap();
        File::options()
            .write(true)
            .open(&other)
            .unwrap()
            .set_times(
                fs::FileTimes::new().set_modified(file.metadata().unwrap().modified().unwrap()),
            )
            .unwrap();
        assert_eq!(
            fingerprint_open(&other, &mut file, &AtomicBool::new(false), None),
            Err(CHANGED.into())
        );
    }

    #[test]
    fn stale_save_and_remove_do_not_replace_current_record() {
        let fixture = TestDir::new("binding");
        let stop = AtomicBool::new(false);
        let path = fixture.file("track.flac", b"track");
        let first = Binding::attach(song(1, 1), path, Settings::default(), &stop).unwrap();
        let store = Store::new(&fixture.0);
        store.save(&first, None).unwrap();
        let mut updated = first.clone();
        updated.settings.volume = 25;
        store.save(&updated, Some(&first)).unwrap();
        assert_eq!(store.save(&first, None), Err(CONFLICT));
        assert_eq!(store.remove(&first), Err(CONFLICT));
        assert_eq!(store.load(first.song()).unwrap(), Some(updated));
    }

    #[test]
    fn corruption_and_existing_writer_are_never_overwritten() {
        let fixture = TestDir::new("binding");
        let stop = AtomicBool::new(false);
        let path = fixture.file("track.ogg", b"track");
        let binding = Binding::attach(song(1, 1), path, Settings::default(), &stop).unwrap();
        let store = Store::new(&fixture.0);
        store.save(&binding, None).unwrap();
        let record = store.record(binding.song()).unwrap();
        let stage = record.with_extension("writing");
        fs::write(&stage, b"other writer").unwrap();
        assert_eq!(store.save(&binding, Some(&binding)), Err(BUSY));
        assert_eq!(fs::read(&stage).unwrap(), b"other writer");
        fs::remove_file(&stage).unwrap();
        fs::write(&record, b"corrupt").unwrap();
        assert_eq!(store.load(binding.song()), Err(BAD));
        assert_eq!(store.save(&binding, None), Err(BAD));
        assert_eq!(fs::read(record).unwrap(), b"corrupt");
    }

    #[test]
    fn tracked_hash_preserves_digest_and_cancellation() {
        let fixture = TestDir::new("tracked-hash");
        let bytes: Vec<u8> = (0..140_003).map(|i| (i * 37) as u8).collect();
        let path = fixture.file("voice.wav", &bytes);
        let stop = AtomicBool::new(false);
        let progress = ScanProgress::default();
        let reference = fingerprint(&path, &stop).unwrap();
        let mut file = File::open(&path).unwrap();
        assert_eq!(
            fingerprint_open(&path, &mut file, &stop, Some(&progress)).unwrap(),
            reference
        );
        assert_eq!(reference.digest, sha256(&bytes));
        assert!(progress.display().unwrap().label().contains("99%"));
        stop.store(true, Ordering::Release);
        let mut file = File::open(&path).unwrap();
        assert!(fingerprint_open(&path, &mut file, &stop, Some(&progress)).is_err());
        assert!(progress.display().unwrap().label().contains("0%"));
        assert_eq!(fs::read(path).unwrap(), bytes);
    }

    #[test]
    fn invalid_settings_paths_and_cancel_are_rejected() {
        let fixture = TestDir::new("binding");
        let path = fixture.file("a.mp3", b"track");
        let stop = AtomicBool::new(false);
        assert!(Binding::attach(song(0, 1), path.clone(), Settings::default(), &stop).is_err());
        let settings = Settings {
            volume: 101,
            ..Settings::default()
        };
        assert!(Binding::attach(song(1, 1), path.clone(), settings, &stop).is_err());
        assert!(
            Binding::attach(
                song(1, 1),
                PathBuf::from("relative.mp3"),
                Settings::default(),
                &stop
            )
            .is_err()
        );
        assert!(
            Binding::attach(
                song(1, 1),
                path,
                Settings::default(),
                &AtomicBool::new(true)
            )
            .is_err()
        );
    }
}
