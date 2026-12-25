//! Explicit native local recognition queue. One cooperating process at a
//! time, immutable input images and numbered attempts. No automatic restart,
//! model download, network, old profile access or deletion of failed work.
//! This is the CLI backend, not a desktop task scheduler.
use super::{
    destination::Directory, first_start, hex, probe, publication, recognition_status,
    revision_check, switch_lab,
};
use crate::{State, bundle, checked_path, state, verify};
use pianino_midi::project_file::sha256;
#[cfg(test)]
use pianino_midi::project_file::sha256_reader;
#[path = "recognition_file_digest.rs"]
mod file_digest;
use file_digest::{FileDigest, digest_reader};
#[path = "recognition_verified_reader.rs"]
mod verified_reader;
use pianino_neon::recognition_selection::{self as selection, Selection, Span};
use pianino_neon::recognition_source::{self as compressed, Codec};
use pianino_recognition::options::{BasicPitch, Options};
use pianino_recognition::{CANCELLED, Model, PIN, SAMPLE_RATE, audio, writer};
use std::{
    ffi::OsString,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use verified_reader::VerifiedReader;

const BAD: &str = "Очередь или попытка распознавания неполна, повреждена или изменена.";
const STALE: &str = "Выберите актуальный номер попытки; прежнее состояние не изменено.";
const ROOT: &[u8] =
    b"PIANINO-RECOGNITION-QUEUE-1\nengine=basic-pitch\nsource=local-wav\nstartup=manual\n";
const DETTATO_ROOT: &[u8] =
    b"PIANINO-RECOGNITION-QUEUE-1\nengine=dettato-native\nsource=local-wav\nstartup=manual\n";

const AUDIO_ROOT: &[u8] =
    b"PIANINO-RECOGNITION-QUEUE-2\nengine=basic-pitch\nsource=local-audio\nstartup=manual\n";
const AUDIO_DETTATO_ROOT: &[u8] =
    b"PIANINO-RECOGNITION-QUEUE-2\nengine=dettato-native\nsource=local-audio\nstartup=manual\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EngineKind {
    BasicPitch,
    Dettato,
}

impl EngineKind {
    fn name(self) -> &'static str {
        match self {
            Self::BasicPitch => "basic-pitch",
            Self::Dettato => "dettato-native",
        }
    }

    fn root(self) -> &'static [u8] {
        match self {
            Self::BasicPitch => ROOT,
            Self::Dettato => DETTATO_ROOT,
        }
    }

    fn root_kind(self, audio: bool) -> &'static [u8] {
        if !audio {
            return self.root();
        }
        match self {
            Self::BasicPitch => AUDIO_ROOT,
            Self::Dettato => AUDIO_DETTATO_ROOT,
        }
    }

    fn model(self) -> &'static str {
        match self {
            Self::BasicPitch => PIN,
            Self::Dettato => pianino_recognition::dettato::checkpoint::MODEL_LOCK,
        }
    }

    fn sample_limit(self) -> u64 {
        match self {
            Self::BasicPitch => (SAMPLE_RATE * 1800) as u64,
            Self::Dettato => 192_000 * 1800,
        }
    }

    fn note_limit(self) -> u64 {
        match self {
            Self::BasicPitch => 100_000,
            Self::Dettato => 200_000,
        }
    }

    fn validate_reader(self, input: &mut (impl Read + Seek), size: u64) -> Result<usize> {
        let stop = AtomicBool::new(false);
        match self {
            Self::BasicPitch => audio::validate_compatible_wav_reader(input, size, &stop),
            Self::Dettato => audio::validate_selected_wav_reader(input, size, &stop),
        }
    }

    #[cfg(test)]
    fn validate(self, bytes: &[u8]) -> Result<usize> {
        let stop = AtomicBool::new(false);
        match self {
            Self::BasicPitch => audio::validate_compatible_wav_bytes(bytes, &stop),
            Self::Dettato => {
                let mut source = audio::SourceBytes::open(bytes, &stop)?;
                source.validate(&stop)?;
                Ok(source.frames())
            }
        }
    }
}
const QUEUE_LOCK: &[u8] = b"PIANINO-RECOGNITION-QUEUE-LOCK-1\n";
const ATTEMPT_LOCK: &[u8] = b"PIANINO-RECOGNITION-ATTEMPT-LOCK-1\n";
const MAX_WAV: u64 = 512 * 1024 * 1024;
const MAX_MIDI: u64 = 32 * 1024 * 1024;
const MAX_JOBS: usize = 128;
const MAX_ATTEMPTS: u32 = 64;
#[path = "recognition_runtime.rs"]
mod runtime;
use runtime::Runtime;
type Digest = [u8; 32];
type Result<T> = std::result::Result<T, String>;

#[path = "recognition_diagnostics.rs"]
mod diagnostics;

pub(super) fn diagnostic_summary(root: &Path) -> Result<recognition_status::Inspection> {
    diagnostics::inspect(root)
}

/// A detached result binds provenance metadata to verified MIDI bytes. Source
/// audio is deliberately not included; callers must compare its identity with
/// their own retained capture rather than treating this as an audio readback.
pub(super) struct DiagnosticResultBinding {
    pub job_id: String,
    pub attempt: u32,
    pub engine: &'static str,
    pub input_sha256: Digest,
    pub input_bytes: u64,
    pub source_sha256: Digest,
    pub source_bytes: u64,
    pub midi: Vec<u8>,
    pub midi_sha256: Digest,
    pub receipt: Vec<u8>,
}

pub(super) fn diagnostic_result_binding(
    output: &Path,
    expected_receipt: &str,
) -> Result<DiagnosticResultBinding> {
    result_export::binding(output, expected_receipt)
}

#[path = "recognition_payload.rs"]
mod payload;
use payload::{ResultFiles, STUDIO_MIDI, Studio, TRANSCRIPTION};

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "recognition-queue"),
        limit,
    )?)
}

fn field<'a>(lines: &mut impl Iterator<Item = &'a str>, key: &str) -> Result<&'a str> {
    lines
        .next()
        .and_then(|s| s.strip_prefix(key))
        .ok_or_else(|| BAD.into())
}

fn number(value: &str, limit: u64) -> Result<u64> {
    let n: u64 = value.parse().map_err(|_| BAD)?;
    if n > limit || n.to_string() != value {
        return Err(BAD.into());
    }
    Ok(n)
}

fn id_ok(id: &str) -> Result<()> {
    if !recognition_status::guid(id) {
        return Err("Нужен идентификатор из 32 строчных шестнадцатеричных символов.".into());
    }
    Ok(())
}

fn outside_file(root: &Path, file: &Path) -> Result<()> {
    checked_path(file)?;
    let root = super::comparable(super::directory_identity(root)?);
    let file = super::comparable(fs::canonicalize(file).map_err(|_| BAD)?);
    if file.starts_with(&root) {
        return Err("Исходный файл должен находиться вне очереди.".into());
    }
    Ok(())
}

struct Queue {
    path: PathBuf,
    root: Directory,
    jobs: Directory,
    engine: EngineKind,
    audio: bool,
}
impl Queue {
    fn open(path: &Path) -> Result<Self> {
        first_start::isolated(path)?;
        let root = Directory::acquire(path)?;
        let jobs = Directory::acquire(&path.join("jobs"))?;
        let manifest = read(&path.join("recognition-queue.manifest"), 4096)?;
        let (engine, audio) = match manifest.as_slice() {
            ROOT => (EngineKind::BasicPitch, false),
            DETTATO_ROOT => (EngineKind::Dettato, false),
            AUDIO_ROOT => (EngineKind::BasicPitch, true),
            AUDIO_DETTATO_ROOT => (EngineKind::Dettato, true),
            _ => return Err(BAD.into()),
        };
        let queue = Self {
            path: path.to_owned(),
            root,
            jobs,
            engine,
            audio,
        };
        queue.check()?;
        Ok(queue)
    }

    fn check(&self) -> Result<()> {
        self.root.check()?;
        self.jobs.check()?;
        if read(&self.path.join("recognition-queue.manifest"), 4096)?
            != self.engine.root_kind(self.audio)
        {
            return Err(BAD.into());
        }
        Ok(())
    }

    fn lock(&self) -> Result<switch_lab::Lock> {
        self.check()?;
        switch_lab::acquire_lock(&self.path.join("queue.lock"), QUEUE_LOCK)
    }

    fn ids(&self) -> Result<Vec<String>> {
        self.check()?;
        let mut ids = Vec::new();
        for item in fs::read_dir(self.path.join("jobs")).map_err(|_| BAD)? {
            if ids.len() >= MAX_JOBS {
                return Err("Превышен предел очереди: 128 задач.".into());
            }
            let item = item.map_err(|_| BAD)?;
            let id = item.file_name().into_string().map_err(|_| BAD)?;
            id_ok(&id)?;
            if state(&item.path()) != State::Directory {
                return Err(BAD.into());
            }
            ids.push(id);
        }
        ids.sort_unstable();
        self.check()?;
        Ok(ids)
    }

    fn job(&self, id: &str) -> Result<Job> {
        id_ok(id)?;
        self.check()?;
        let job = Job::load(&self.path.join("jobs").join(id), id)?;
        if job.spec.engine != self.engine
            || !self.audio
                && job
                    .spec
                    .source
                    .as_ref()
                    .is_some_and(|source| source.compressed.is_some())
        {
            return Err(BAD.into());
        }
        Ok(job)
    }
}

fn init(path: &Path) -> Result<()> {
    init_kind(path, EngineKind::BasicPitch)
}

fn init_kind(path: &Path, engine: EngineKind) -> Result<()> {
    init_format(path, engine, false)
}

fn init_format(path: &Path, engine: EngineKind, audio: bool) -> Result<()> {
    first_start::isolated(path)?;
    if state(path) != State::Missing {
        return Err("Очереди нужен новый отдельный каталог.".into());
    }
    let parent = Directory::acquire(path.parent().ok_or(BAD)?)?;
    fs::create_dir(path).map_err(|_| BAD)?;
    let root = Directory::acquire(path)?;
    fs::create_dir(path.join("jobs")).map_err(|_| BAD)?;
    bundle::create(&path.join("queue.lock"), QUEUE_LOCK)?;
    root.check()?;
    parent.check()?;
    publication::ready(
        &root,
        path,
        "recognition-queue.manifest",
        engine.root_kind(audio),
    )?;
    Queue::open(path)?.check()?;
    println!("Создана отдельная очередь. Автозапуск выключен.");
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SelectedSource {
    bytes: u64,
    hash: Digest,
    request: Selection,
    span: Span,
    compressed: Option<CompressedFormat>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CompressedFormat {
    codec: Codec,
    channels: u16,
}

impl SelectedSource {
    fn encode(&self) -> String {
        let [start, end] = self.request.arguments();
        let kind = self.compressed.map_or_else(|| "selection=wav-frames\n".into(), |source| {
            format!("selection=decoded-frames\nsource.codec={}\nsource.decoder={}\nsource.channels={}\n", source.codec.name(), source.codec.decoder(), source.channels)
        });
        format!(
            "{kind}source.bytes={}\nsource.sha256={}\nsource.rate={}\nsource.frames={}\nselection.start-us={start}\nselection.end-us={end}\nselection.first-frame={}\nselection.end-frame={}\n",
            self.bytes,
            hex(&self.hash),
            self.span.rate,
            self.span.source_frames,
            self.span.first,
            self.span.end
        )
    }

    fn decode<'a>(lines: &mut impl Iterator<Item = &'a str>, compressed: bool) -> Result<Self> {
        if field(lines, "selection=")?
            != if compressed {
                "decoded-frames"
            } else {
                "wav-frames"
            }
        {
            return Err(BAD.into());
        }
        let compressed = if compressed {
            let codec = Codec::parse(field(lines, "source.codec=")?).ok_or(BAD)?;
            if field(lines, "source.decoder=")? != codec.decoder() {
                return Err(BAD.into());
            }
            let channels = number(field(lines, "source.channels=")?, 2)? as u16;
            if channels == 0 {
                return Err(BAD.into());
            }
            Some(CompressedFormat { codec, channels })
        } else {
            None
        };
        let bytes = number(field(lines, "source.bytes=")?, MAX_WAV)?;
        let hash = revision_check::hash(field(lines, "source.sha256=")?)?;
        let rate = number(field(lines, "source.rate=")?, 192_000)? as u32;
        let source_frames = number(field(lines, "source.frames=")?, 10_800 * 192_000)?;
        let request = Selection::arguments_read(
            field(lines, "selection.start-us=")?,
            field(lines, "selection.end-us=")?,
        )?;
        let first = number(field(lines, "selection.first-frame=")?, source_frames)?;
        let end = number(field(lines, "selection.end-frame=")?, source_frames)?;
        if bytes < if compressed.is_some() { 4 } else { 44 }
            || rate < 8000
            || source_frames > 10_800 * u64::from(rate)
            || first >= end
            || end - first > 1800 * u64::from(rate)
            || request.frames(rate, source_frames)? != (first..end)
        {
            return Err(BAD.into());
        }
        Ok(Self {
            bytes,
            hash,
            request,
            span: Span {
                rate,
                source_frames,
                first,
                end,
            },
            compressed,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Spec {
    id: String,
    bytes: u64,
    input: Digest,
    engine: EngineKind,
    source: Option<SelectedSource>,
    options: Option<Options>,
}
impl Spec {
    fn encode(&self) -> Vec<u8> {
        let version = if self.options.is_some() {
            4
        } else if self
            .source
            .as_ref()
            .is_some_and(|source| source.compressed.is_some())
        {
            3
        } else if self.source.is_some() {
            2
        } else {
            1
        };
        let selection = self
            .source
            .as_ref()
            .map_or_else(|| "selection=whole-wav\n".into(), SelectedSource::encode);
        let options = self.options.map_or(String::new(), |value| {
            format!("options={}\n", value.encode())
        });
        format!("PIANINO-RECOGNITION-JOB-{version}\nid={}\ninput.bytes={}\ninput.sha256={}\nengine={}\nmodel.sha256={}\n{options}{selection}",
            self.id, self.bytes, hex(&self.input), self.engine.name(), self.engine.model()).into_bytes()
    }

    fn decode(bytes: &[u8], id: &str) -> Result<Self> {
        let mut lines = std::str::from_utf8(bytes)
            .map_err(|_| BAD)?
            .lines()
            .peekable();
        let version = lines.next().ok_or(BAD)?;
        if !matches!(
            version,
            "PIANINO-RECOGNITION-JOB-1"
                | "PIANINO-RECOGNITION-JOB-2"
                | "PIANINO-RECOGNITION-JOB-3"
                | "PIANINO-RECOGNITION-JOB-4"
        ) || field(&mut lines, "id=")? != id
        {
            return Err(BAD.into());
        }
        let size = number(field(&mut lines, "input.bytes=")?, MAX_WAV)?;
        let input = revision_check::hash(field(&mut lines, "input.sha256=")?)?;
        let engine = match field(&mut lines, "engine=")? {
            "basic-pitch" => EngineKind::BasicPitch,
            "dettato-native" => EngineKind::Dettato,
            _ => return Err(BAD.into()),
        };
        if field(&mut lines, "model.sha256=")? != engine.model() {
            return Err(BAD.into());
        }
        let options = if version == "PIANINO-RECOGNITION-JOB-4" {
            let value = Options::decode(field(&mut lines, "options=")?)?;
            if value.engine() != engine.name() {
                return Err(BAD.into());
            }
            Some(value)
        } else {
            None
        };
        let source = if options.is_some() {
            match lines.peek().copied() {
                Some("selection=whole-wav") => None,
                Some("selection=wav-frames") => Some(SelectedSource::decode(&mut lines, false)?),
                Some("selection=decoded-frames") => Some(SelectedSource::decode(&mut lines, true)?),
                _ => return Err(BAD.into()),
            }
        } else if version != "PIANINO-RECOGNITION-JOB-1" {
            Some(SelectedSource::decode(
                &mut lines,
                version == "PIANINO-RECOGNITION-JOB-3",
            )?)
        } else {
            None
        };
        let spec = Self {
            id: id.to_owned(),
            bytes: size,
            input,
            engine,
            source,
            options,
        };
        if spec.bytes < 44 || spec.encode() != bytes {
            return Err(BAD.into());
        }
        Ok(spec)
    }

    fn basic_options(&self) -> Result<BasicPitch> {
        match (self.engine, self.options) {
            (EngineKind::BasicPitch, None) => Ok(BasicPitch::default()),
            (EngineKind::BasicPitch, Some(Options::BasicPitch(value))) => Ok(value),
            _ => Err(BAD.into()),
        }
    }
}

struct Job {
    path: PathBuf,
    guard: Directory,
    attempts: Directory,
    spec: Spec,
    hash: Digest,
}
impl Job {
    fn load(path: &Path, id: &str) -> Result<Self> {
        let guard = Directory::acquire(path)?;
        let bytes = read(&path.join("job.manifest"), 4096)?;
        let spec = Spec::decode(&bytes, id)?;
        let attempts = Directory::acquire(&path.join("attempts"))?;
        let job = Self {
            path: path.to_owned(),
            guard,
            attempts,
            spec,
            hash: sha256(&bytes),
        };
        job.check()?;
        Ok(job)
    }

    fn check(&self) -> Result<()> {
        self.guard.check()?;
        self.attempts.check()?;
        if read(&self.path.join("job.manifest"), 4096)? != self.spec.encode() {
            return Err(BAD.into());
        }
        Ok(())
    }

    #[cfg(test)]
    fn input(&self) -> Result<Vec<u8>> {
        self.check()?;
        let bytes = read(&self.path.join("input.wav"), MAX_WAV)?;
        if bytes.len() as u64 != self.spec.bytes || sha256(&bytes) != self.spec.input {
            return Err("Сохранённый WAV изменён; анализ не запущен.".into());
        }
        if let Some(source) = &self.spec.source {
            let name = source
                .compressed
                .map_or("source.wav", |format| format.codec.filename());
            let stop = AtomicBool::new(false);
            verify::with_stable_file(
                &probe(self.path.join(name), "recognition-queue-original"),
                MAX_WAV,
                |file, size| {
                    if size != source.bytes {
                        return Err(BAD);
                    }
                    let mut original = file;
                    if let Some(format) = source.compressed {
                        // No decoder is reopened: a codec update cannot
                        // change a committed job's selected PCM.
                        format
                            .codec
                            .verify_reader(&mut original, size, &stop)
                            .map_err(|_| BAD)?;
                    } else if selection::verify_prepared_reader(
                        &mut original,
                        size,
                        source.request,
                        &bytes,
                    )? != source.span
                    {
                        return Err(BAD);
                    }
                    original.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                    if sha256_reader(original, &stop).map_err(|_| BAD)? != source.hash {
                        return Err("Сохранённый исходник фрагмента изменён; анализ не запущен.");
                    }
                    Ok(())
                },
            )?;
            if let Some(format) = source.compressed {
                compressed::validate_prepared(&bytes, format.channels, source.span)?;
            }
        }
        Ok(bytes)
    }

    /// When the caller does not need to run a model, verify the retained
    /// input and original with bounded buffers rather than owning PCM.
    /// Encoded-source jobs verify their retained codec header, complete
    /// original digest and exact decoded WAV geometry without re-decoding.
    fn verify_input(&self) -> Result<()> {
        self.verify_input_cancellable(&AtomicBool::new(false))
    }

    fn verify_input_cancellable(&self, stop: &AtomicBool) -> Result<()> {
        self.check()?;
        verify::with_stable_file(
            &probe(self.path.join("input.wav"), "recognition-queue"),
            MAX_WAV,
            |mut input, size| self.verify_source_image(&mut input, size, stop, false),
        )?;
        Ok(())
    }

    /// The only caller passing an already verified image is the owner
    /// of a freshly constructed block ledger with the complete spec SHA.
    /// Every source/geometry check is shared with the ordinary readback.
    fn verify_source_image(
        &self,
        input: &mut (impl Read + Seek),
        size: u64,
        stop: &AtomicBool,
        verified: bool,
    ) -> std::result::Result<(), &'static str> {
        let cancelled = || {
            if stop.load(Ordering::Acquire) {
                Err("Проверка исходной записи отменена.")
            } else {
                Ok(())
            }
        };
        cancelled()?;
        if size != self.spec.bytes {
            return Err("Сохранённый WAV изменён; анализ не запущен.");
        }
        if let Some(source) = &self.spec.source {
            if let Some(format) = source.compressed {
                verify::with_stable_file(
                    &probe(
                        self.path.join(format.codec.filename()),
                        "recognition-queue-original",
                    ),
                    MAX_WAV,
                    |mut original, original_size| {
                        if original_size != source.bytes {
                            return Err(BAD);
                        }
                        format
                            .codec
                            .verify_reader(&mut original, original_size, stop)
                            .map_err(|_| BAD)?;
                        original.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                        if digest_reader(original, original_size, stop).map_err(|_| BAD)?
                            != source.hash
                        {
                            return Err(
                                "Сохранённый исходник фрагмента изменён; анализ не запущен.",
                            );
                        }
                        Ok(())
                    },
                )?;
                compressed::validate_prepared_reader(
                    input,
                    size,
                    format.channels,
                    source.span,
                    stop,
                )
                .map_err(|_| BAD)?;
                if !verified {
                    input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                    if digest_reader(input, size, stop).map_err(|_| BAD)? != self.spec.input {
                        return Err("Сохранённый WAV изменён; анализ не запущен.");
                    }
                }
                return cancelled();
            }
            verify::with_stable_file(
                &probe(self.path.join("source.wav"), "recognition-queue-original"),
                MAX_WAV,
                |mut original, original_size| {
                    if original_size != source.bytes {
                        return Err(BAD);
                    }
                    let geometry = selection::SelectedReader::new_cancellable(
                        &mut original,
                        original_size,
                        source.request,
                        stop,
                    )?
                    .into_geometry();
                    if geometry.span != source.span || geometry.byte_len() != size {
                        return Err(BAD);
                    }
                    audio::validate_selected_wav_reader(input, size, stop).map_err(|_| BAD)?;
                    input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                    original.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                    // A ledger already proves the entire approved WAV.
                    // Still compare each selected byte to the original.
                    let mut input_hash = (!verified).then(|| FileDigest::new(size));
                    let mut original_hash = FileDigest::new(original_size);
                    let mut scratch = [0u8; 65536];
                    let mut selected = [0u8; 65536];
                    input
                        .read_exact(&mut selected[..geometry.header.len()])
                        .map_err(|_| BAD)?;
                    if selected[..geometry.header.len()] != geometry.header {
                        return Err(BAD);
                    }
                    if let Some(hash) = &mut input_hash {
                        hash.update(&geometry.header).map_err(|_| BAD)?;
                    }
                    let mut position = 0;
                    let mut compared = geometry.header.len() as u64;
                    while position < original_size {
                        cancelled()?;
                        let n = (original_size - position).min(scratch.len() as u64) as usize;
                        original.read_exact(&mut scratch[..n]).map_err(|_| BAD)?;
                        original_hash.update(&scratch[..n]).map_err(|_| BAD)?;
                        if let Some(part) = geometry.intersection(position, n) {
                            let bytes = &scratch[part];
                            input
                                .read_exact(&mut selected[..bytes.len()])
                                .map_err(|_| BAD)?;
                            if selected[..bytes.len()] != *bytes {
                                return Err(BAD);
                            }
                            if let Some(hash) = &mut input_hash {
                                hash.update(bytes).map_err(|_| BAD)?;
                            }
                            compared += bytes.len() as u64;
                        }
                        position += n as u64;
                    }
                    if compared != size
                        || input.read(&mut selected[..1]).map_err(|_| BAD)? != 0
                        || original.read(&mut scratch[..1]).map_err(|_| BAD)? != 0
                        || input_hash
                            .map(|hash| hash.finish().map_err(|_| BAD))
                            .transpose()?
                            .is_some_and(|hash| hash != self.spec.input)
                    {
                        return Err("Сохранённый WAV изменён; анализ не запущен.");
                    }
                    if original_hash.finish().map_err(|_| BAD)? != source.hash {
                        return Err("Сохранённый исходник фрагмента изменён; анализ не запущен.");
                    }
                    cancelled()
                },
            )?;
        } else if !verified {
            input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
            if digest_reader(input, size, stop).map_err(|_| BAD)? != self.spec.input {
                return Err("Сохранённый WAV изменён; анализ не запущен.");
            }
        }
        cancelled()
    }

    /// The descriptor, full SHA and immutable block ledger are created
    /// together, then the original/geometry checks consume verified bytes.
    /// The full input need not be hashed twice before model admission.
    fn verified_input(&self) -> Result<VerifiedReader<fs::File>> {
        self.verified_input_cancellable(&AtomicBool::new(false))
    }

    fn verified_input_cancellable(&self, stop: &AtomicBool) -> Result<VerifiedReader<fs::File>> {
        self.check()?;
        verify::with_stable_file(
            &probe(self.path.join("input.wav"), "recognition-queue"),
            MAX_WAV,
            |file, size| {
                if size != self.spec.bytes {
                    return Err(BAD);
                }
                let mut reader = VerifiedReader::open(
                    file.try_clone().map_err(|_| BAD)?,
                    size,
                    self.spec.input,
                    stop,
                )
                .map_err(|_| BAD)?;
                self.verify_source_image(&mut reader, size, stop, true)?;
                reader.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                Ok(reader)
            },
        )
        .map_err(Into::into)
    }

    fn generations(&self) -> Result<u32> {
        self.check()?;
        let mut found = Vec::new();
        for entry in fs::read_dir(self.path.join("attempts")).map_err(|_| BAD)? {
            if found.len() >= MAX_ATTEMPTS as usize {
                return Err(BAD.into());
            }
            let entry = entry.map_err(|_| BAD)?;
            let name = entry.file_name().into_string().map_err(|_| BAD)?;
            let n: u32 = name.parse().map_err(|_| BAD)?;
            if n == 0
                || n > MAX_ATTEMPTS
                || attempt_name(n) != name
                || state(&entry.path()) != State::Directory
            {
                return Err(BAD.into());
            }
            found.push(n);
        }
        found.sort_unstable();
        if found.iter().copied().ne(1..=found.len() as u32) {
            return Err(BAD.into());
        }
        self.check()?;
        Ok(found.len() as u32)
    }

    fn validate_previous(&self, current: u32) -> Result<()> {
        for n in 1..current {
            if !Attempt::open(self, n)?.status()?.retryable() {
                return Err(
                    "История попыток не согласована; автоматического восстановления нет.".into(),
                );
            }
        }
        Ok(())
    }

    fn current(&self, generation: u32) -> Result<Attempt> {
        if generation == 0 || self.generations()? != generation {
            return Err(STALE.into());
        }
        self.validate_previous(generation)?;
        Attempt::open(self, generation)
    }

    fn new_attempt(&self, n: u32) -> Result<()> {
        if n == 0 || n > MAX_ATTEMPTS || n != self.generations()? + 1 {
            return Err(STALE.into());
        }
        self.validate_previous(n)?;
        let path = self.path.join("attempts").join(attempt_name(n));
        fs::create_dir(&path).map_err(|_| BAD)?;
        let guard = Directory::acquire(&path)?;
        bundle::create(&path.join("transition.lock"), ATTEMPT_LOCK)?;
        let bytes = marker(self.hash, n, "queued");
        self.check()?;
        publication::ready(&guard, &path, "queued.manifest", &bytes)?;
        Ok(())
    }
}

fn attempt_name(n: u32) -> String {
    format!("{n:08}")
}

fn marker(job: Digest, n: u32, phase: &str) -> Vec<u8> {
    format!(
        "PIANINO-RECOGNITION-ATTEMPT-1\njob.sha256={}\nattempt={n}\nphase={phase}\n",
        hex(&job)
    )
    .into_bytes()
}

fn inspect_whole(engine: EngineKind, wav: &Path) -> Result<(u64, Digest, usize)> {
    verify::with_stable_file(
        &probe(wav.to_owned(), "recognition-queue"),
        MAX_WAV,
        |mut input, size| {
            Ok((|| -> Result<_> {
                let samples = engine.validate_reader(&mut input, size)?;
                input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                let hash = digest_reader(input, size, &AtomicBool::new(false)).map_err(|_| BAD)?;
                Ok((size, hash, samples))
            })())
        },
    )?
}

fn plan(root: &Path, wav: &Path) -> Result<()> {
    if Codec::from_path(wav).is_some() {
        return plan_range(
            root,
            wav,
            Selection {
                start_us: 0,
                end_us: None,
            },
        );
    }
    let queue = Queue::open(root)?;
    outside_file(root, wav)?;
    let (size, hash, samples) = inspect_whole(queue.engine, wav)?;
    queue.check()?;
    println!(
        "PIANINO-RECOGNITION-ADD-PLAN-1\ninput.bytes={}\ninput.sha256={}\nsamples={}\nengine={}\nwrites=none",
        size,
        hex(&hash),
        samples,
        queue.engine.name()
    );
    Ok(())
}

fn add(root: &Path, id: &str, wav: &Path, expected: &str) -> Result<()> {
    if Codec::from_path(wav).is_some() {
        return add_range(
            root,
            id,
            wav,
            expected,
            Selection {
                start_us: 0,
                end_us: None,
            },
        );
    }
    id_ok(id)?;
    let queue = Queue::open(root)?;
    let _lock = queue.lock()?;
    outside_file(root, wav)?;
    let (size, hash, _) = inspect_whole(queue.engine, wav)?;
    if revision_check::hash(expected)? != hash {
        return Err("WAV изменился; повторите просмотр.".into());
    }
    let ids = queue.ids()?;
    if ids.len() >= MAX_JOBS || ids.iter().any(|name| name == id) {
        return Err("Идентификатор занят или очередь заполнена.".into());
    }
    for old in ids {
        let path = queue.path.join("jobs").join(&old);
        if state(&path.join("job.manifest")) == State::Missing {
            continue; // preserve the incomplete preparation, never reuse it
        }
        if queue.job(&old)?.spec.input == hash {
            return Err("Точный WAV уже представлен в очереди; используйте повтор задачи.".into());
        }
    }
    let spec = Spec {
        id: id.to_owned(),
        bytes: size,
        input: hash,
        engine: queue.engine,
        source: None,
        options: None,
    };
    publish_source_with(&queue, id, spec, None, |stage, spec| {
        copy_confirmed_file(wav, &stage.join("input.wav"), spec.bytes, spec.input)
    })
}

#[cfg(test)]
struct RangePlan {
    prepared: selection::Prepared,
    spec: Spec,
    #[cfg(test)]
    receipt: String,
    digest: Digest,
}

#[cfg(test)]
fn range_plan(queue: &Queue, wav: &Path, request: Selection) -> Result<RangePlan> {
    range_plan_options(queue, wav, request, None)
}

struct SourceIdentity {
    bytes: u64,
    hash: Digest,
}

fn check_source_path(wav: &Path) -> Result<()> {
    if wav
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("mid") || s.eq_ignore_ascii_case("midi"))
    {
        return Err("Это готовый MIDI. Откройте композицию без распознавания.".into());
    }
    checked_path(wav)?;
    Ok(())
}

#[cfg(test)]
fn prepare_source(
    wav: &Path,
    request: Selection,
    allow_compressed: bool,
) -> Result<(
    SourceIdentity,
    selection::Prepared,
    Option<CompressedFormat>,
)> {
    check_source_path(wav)?;
    Ok(if Codec::from_path(wav).is_some() {
        if !allow_compressed {
            return Err("Эта очередь принимает только WAV. Создайте новую локальную аудиоочередь; прежние задачи сохранены.".into());
        }
        let result = compressed::prepare_verified(wav, request, &AtomicBool::new(false))?;
        let format = CompressedFormat {
            codec: result.codec,
            channels: result.channels,
        };
        (
            SourceIdentity {
                bytes: result.original_bytes,
                hash: result.original_digest,
            },
            selection::Prepared {
                bytes: result.bytes,
                span: result.span,
            },
            Some(format),
        )
    } else {
        let (source, prepared) = verify::with_stable_file(
            &probe(wav.to_owned(), "recognition-queue-original"),
            MAX_WAV,
            |file, size| {
                let mut file = file;
                let prepared = selection::prepare_reader(&mut file, size, request)?;
                file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                let hash = sha256_reader(file, &AtomicBool::new(false)).map_err(|_| BAD)?;
                Ok((SourceIdentity { bytes: size, hash }, prepared))
            },
        )?;
        (source, prepared, None)
    })
}

struct SourcePreview {
    source: SourceIdentity,
    bytes: u64,
    input: Digest,
    span: Span,
    compressed: Option<CompressedFormat>,
    samples: Option<usize>,
    assessment: Option<audio::AudioAssessment>,
}

fn inspect_compressed(
    wav: &Path,
    request: Selection,
    allow_compressed: bool,
    engine: Option<EngineKind>,
    inspect_activity: bool,
) -> Result<(SourcePreview, compressed::Spool)> {
    check_source_path(wav)?;
    if !allow_compressed {
        return Err("Эта очередь принимает только WAV. Создайте новую локальную аудиоочередь; прежние задачи сохранены.".into());
    }
    let stop = AtomicBool::new(false);
    let result = compressed::prepare_verified_spooled(wav, request, &stop)?;
    let mut input = result.bytes;
    let bytes = input.byte_len();
    let samples = engine
        .map(|e| e.validate_reader(&mut input, bytes))
        .transpose()?;
    let assessment = inspect_activity
        .then(|| audio::assess_reader(&mut input, bytes, &stop))
        .transpose()?;
    input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    let digest = digest_reader(&mut input, bytes, &stop).map_err(|_| BAD)?;
    input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    let preview = SourcePreview {
        source: SourceIdentity {
            bytes: result.original_bytes,
            hash: result.original_digest,
        },
        bytes,
        input: digest,
        span: result.span,
        compressed: Some(CompressedFormat {
            codec: result.codec,
            channels: result.channels,
        }),
        samples,
        assessment,
    };
    Ok((preview, input))
}

/// Read-only planning does not own the whole selected PCM in RAM. WAV
/// uses its virtual range; compressed inputs decode into bounded private
/// scratch storage with the same canonical float PCM and original digest.
fn inspect_source(
    wav: &Path,
    request: Selection,
    allow_compressed: bool,
    engine: Option<EngineKind>,
    inspect_activity: bool,
) -> Result<SourcePreview> {
    check_source_path(wav)?;
    let stop = AtomicBool::new(false);
    if Codec::from_path(wav).is_some() {
        return inspect_compressed(wav, request, allow_compressed, engine, inspect_activity)
            .map(|(preview, _)| preview);
    }
    verify::with_stable_file(
        &probe(wav.to_owned(), "recognition-queue-original"),
        MAX_WAV,
        |mut file, size| {
            Ok((|| -> Result<SourcePreview> {
                let (bytes, span, input, samples, assessment) = {
                    let mut selected = selection::SelectedReader::new(&mut file, size, request)?;
                    let bytes = selected.byte_len();
                    let span = selected.span();
                    let samples = if let Some(engine) = engine {
                        Some(
                            engine
                                .validate_reader(&mut selected, bytes)
                                .map_err(|_| BAD)?,
                        )
                    } else {
                        audio::validate_selected_wav_reader(&mut selected, bytes, &stop)
                            .map_err(|_| BAD)?;
                        None
                    };
                    let assessment = inspect_activity
                        .then(|| audio::assess_reader(&mut selected, bytes, &stop))
                        .transpose()?;
                    selected.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                    let input = digest_reader(selected, bytes, &stop).map_err(|_| BAD)?;
                    (bytes, span, input, samples, assessment)
                };
                file.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
                let hash = digest_reader(file, size, &stop).map_err(|_| BAD)?;
                Ok(SourcePreview {
                    source: SourceIdentity { bytes: size, hash },
                    bytes,
                    input,
                    span,
                    compressed: None,
                    samples,
                    assessment,
                })
            })())
        },
    )?
}

fn source_inspect(wav: &Path, request: Selection) -> Result<()> {
    let preview = inspect_source(wav, request, true, None, true)?;
    let assessment = preview.assessment.ok_or(BAD)?;
    let span = preview.span;
    println!(
        "PIANINO-SOURCE-INSPECTION-1\nsource.sha256={}\ninput.sha256={}\nsource.frames={}\nselection.first-frame={}\nselection.end-frame={}\n{}writes=none",
        hex(&preview.source.hash),
        hex(&preview.input),
        span.source_frames,
        span.first,
        span.end,
        assessment.encode(),
    );
    Ok(())
}

fn validate_plan_options(queue: &Queue, options: Option<Options>) -> Result<()> {
    if let Some(options) = options {
        options.validate()?;
        if options.engine() != queue.engine.name() {
            return Err("Параметры относятся к другому движку очереди.".into());
        }
    }
    Ok(())
}

#[cfg(test)]
fn range_plan_options(
    queue: &Queue,
    wav: &Path,
    request: Selection,
    options: Option<Options>,
) -> Result<RangePlan> {
    validate_plan_options(queue, options)?;
    outside_file(&queue.path, wav)?;
    let (source, prepared, compressed) = prepare_source(wav, request, queue.audio)?;
    let samples = queue.engine.validate(&prepared.bytes)?;
    let preview = SourcePreview {
        source,
        bytes: prepared.bytes.len() as u64,
        input: sha256(&prepared.bytes),
        span: prepared.span,
        compressed,
        samples: Some(samples),
        assessment: None,
    };
    let spec = range_spec(queue, request, options, &preview);
    let (_receipt, digest) = range_receipt(&spec, samples)?;
    queue.check()?;
    Ok(RangePlan {
        prepared,
        spec,
        #[cfg(test)]
        receipt: _receipt,
        digest,
    })
}

fn range_spec(
    queue: &Queue,
    request: Selection,
    options: Option<Options>,
    preview: &SourcePreview,
) -> Spec {
    Spec {
        // Plan identity excludes an eventual job ID, but includes every input
        // and selection field. Publication binds it to the chosen ID later.
        id: "00000000000000000000000000000000".into(),
        bytes: preview.bytes,
        input: preview.input,
        engine: queue.engine,
        source: Some(SelectedSource {
            bytes: preview.source.bytes,
            hash: preview.source.hash,
            request,
            span: preview.span,
            compressed: preview.compressed,
        }),
        options,
    }
}

fn range_receipt(spec: &Spec, samples: usize) -> Result<(String, Digest)> {
    let version = if spec.options.is_some() {
        4
    } else if spec.source.as_ref().ok_or(BAD)?.compressed.is_some() {
        3
    } else {
        2
    };
    let settings = spec.options.map_or(String::new(), |value| {
        format!("options={}\n", value.encode())
    });
    let receipt = format!(
        "PIANINO-RECOGNITION-ADD-PLAN-{version}\ninput.bytes={}\ninput.sha256={}\nsamples={samples}\nengine={}\n{settings}{}writes=none\n",
        spec.bytes,
        hex(&spec.input),
        spec.engine.name(),
        spec.source.as_ref().ok_or(BAD)?.encode()
    );
    let digest = sha256(receipt.as_bytes());
    Ok((receipt, digest))
}

fn read_only_range_plan(
    queue: &Queue,
    wav: &Path,
    request: Selection,
    options: Option<Options>,
    inspect_activity: bool,
) -> Result<(String, Digest, SourcePreview)> {
    validate_plan_options(queue, options)?;
    outside_file(&queue.path, wav)?;
    let preview = inspect_source(
        wav,
        request,
        queue.audio,
        Some(queue.engine),
        inspect_activity,
    )?;
    let spec = range_spec(queue, request, options, &preview);
    let (receipt, digest) = range_receipt(&spec, preview.samples.ok_or(BAD)?)?;
    queue.check()?;
    Ok((receipt, digest, preview))
}

fn plan_range(root: &Path, wav: &Path, request: Selection) -> Result<()> {
    let queue = Queue::open(root)?;
    let (receipt, digest, _) = read_only_range_plan(&queue, wav, request, None, false)?;
    println!("{receipt}plan.sha256={}", hex(&digest));
    Ok(())
}

fn add_range(root: &Path, id: &str, wav: &Path, expected: &str, request: Selection) -> Result<()> {
    add_options(root, id, wav, expected, request, None)
}

fn plan_options(root: &Path, wav: &Path, request: Selection, options: Options) -> Result<()> {
    let queue = Queue::open(root)?;
    let (receipt, digest, _) = read_only_range_plan(&queue, wav, request, Some(options), false)?;
    println!("{receipt}plan.sha256={}", hex(&digest));
    Ok(())
}

fn plan_options_inspect(
    root: &Path,
    wav: &Path,
    request: Selection,
    options: Options,
) -> Result<()> {
    let queue = Queue::open(root)?;
    let (receipt, digest, preview) =
        read_only_range_plan(&queue, wav, request, Some(options), true)?;
    let assessment = preview.assessment.ok_or(BAD)?;
    let digest = hex(&digest);
    println!("{receipt}plan.sha256={digest}");
    print!(
        "PIANINO-SOURCE-PROBE-1\nplan.sha256={digest}\ninput.sha256={}\n{}",
        hex(&preview.input),
        assessment.encode()
    );
    Ok(())
}

fn add_options(
    root: &Path,
    id: &str,
    wav: &Path,
    expected: &str,
    request: Selection,
    options: Option<Options>,
) -> Result<()> {
    id_ok(id)?;
    let queue = Queue::open(root)?;
    let _lock = queue.lock()?;
    let (spec, digest, prepared) = if Codec::from_path(wav).is_some() {
        validate_plan_options(&queue, options)?;
        outside_file(&queue.path, wav)?;
        let (preview, prepared) =
            inspect_compressed(wav, request, queue.audio, Some(queue.engine), false)?;
        let spec = range_spec(&queue, request, options, &preview);
        let (_, digest) = range_receipt(&spec, preview.samples.ok_or(BAD)?)?;
        queue.check()?;
        (spec, digest, Some(prepared))
    } else {
        let (_, digest, preview) = read_only_range_plan(&queue, wav, request, options, false)?;
        (range_spec(&queue, request, options, &preview), digest, None)
    };
    if revision_check::hash(expected)? != digest {
        return Err("Исходник или фрагмент изменился; повторите предварительную проверку.".into());
    }
    let ids = queue.ids()?;
    if ids.len() >= MAX_JOBS || ids.iter().any(|old| old == id) {
        return Err("Идентификатор занят или очередь заполнена.".into());
    }
    for old in ids {
        let path = queue.path.join("jobs").join(&old);
        if state(&path.join("job.manifest")) != State::Missing {
            let saved = queue.job(&old)?.spec;
            if saved.input == spec.input && saved.options == spec.options {
                return Err(
                    "Точный WAV уже представлен в очереди; используйте повтор задачи.".into(),
                );
            }
        }
    }
    if let Some(mut prepared) = prepared {
        publish_source_with(&queue, id, spec, Some(wav), move |stage, spec| {
            write_prepared_image(&mut prepared, &stage.join("input.wav"), spec)
        })
    } else {
        publish_source_images(&queue, id, spec, |stage, spec| {
            copy_approved_range(wav, stage, spec)
        })
    }
}

/// Copy the exact approved decoded image from the private scratch
/// descriptor. The digest of every byte actually written must match.
fn write_prepared_image(input: &mut (impl Read + Seek), path: &Path, spec: &Spec) -> Result<()> {
    input.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
    bundle::create_with(path, |out| {
        let mut hash = FileDigest::new(spec.bytes);
        let mut remaining = spec.bytes;
        let mut scratch = [0u8; 65536];
        while remaining != 0 {
            let count = remaining.min(scratch.len() as u64) as usize;
            input.read_exact(&mut scratch[..count]).map_err(|_| BAD)?;
            out.write_all(&scratch[..count]).map_err(|_| BAD)?;
            hash.update(&scratch[..count]).map_err(|_| BAD)?;
            remaining -= count as u64;
        }
        if input.read(&mut scratch[..1]).map_err(|_| BAD)? != 0
            || hash.finish().map_err(|_| BAD)? != spec.input
        {
            return Err("Подготовленный фрагмент изменился; задача не опубликована.".into());
        }
        Ok(())
    })
}

/// Copy the approved original into the private stage with a fresh stable
/// descriptor. The hash of bytes actually written must still equal the
/// plan; replacement between planning and publication cannot create a job.
fn copy_confirmed_source(from: &Path, to: &Path, expected: &SelectedSource) -> Result<()> {
    copy_confirmed_file(from, to, expected.bytes, expected.hash)
}

fn copy_confirmed_file(
    from: &Path,
    to: &Path,
    expected_bytes: u64,
    expected_hash: Digest,
) -> Result<()> {
    verify::with_stable_file(
        &probe(from.to_owned(), "recognition-queue-original"),
        MAX_WAV,
        |mut input, size| {
            if size != expected_bytes {
                return Err(BAD);
            }
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut output = options.open(to).map_err(|_| BAD)?;
            let mut hash = FileDigest::new(size);
            let mut remaining = size;
            let mut scratch = [0u8; 65536];
            while remaining != 0 {
                let n = remaining.min(scratch.len() as u64) as usize;
                input.read_exact(&mut scratch[..n]).map_err(|_| BAD)?;
                output.write_all(&scratch[..n]).map_err(|_| BAD)?;
                hash.update(&scratch[..n]).map_err(|_| BAD)?;
                remaining -= n as u64;
            }
            if input.read(&mut scratch[..1]).map_err(|_| BAD)? != 0
                || hash.finish().map_err(|_| BAD)? != expected_hash
            {
                return Err("Исходник изменился после проверки; задача не опубликована.");
            }
            output.sync_all().map_err(|_| BAD)?;
            Ok(())
        },
    )?;
    Ok(())
}

/// Produce the canonical selected file only from the copied, approved
/// source. The exact digest and span must still match the preflight.
#[cfg(test)]
fn write_selected_source(stage: &Path, spec: &Spec) -> Result<()> {
    let expected = spec
        .source
        .as_ref()
        .filter(|s| s.compressed.is_none())
        .ok_or(BAD)?;
    verify::with_stable_file(
        &probe(stage.join("source.wav"), "recognition-queue-original"),
        MAX_WAV,
        |mut file, size| {
            if size != expected.bytes {
                return Err(BAD);
            }
            let mut selected = selection::SelectedReader::new(&mut file, size, expected.request)?;
            if selected.byte_len() != spec.bytes || selected.span() != expected.span {
                return Err(BAD);
            }
            // The same exclusive, synced, failure-cleaned file writer used
            // for other bundles. Neither an incomplete stage nor a changed
            // source can enter the published jobs inventory.
            Ok(bundle::create_with(&stage.join("input.wav"), |out| {
                let mut hash = FileDigest::new(spec.bytes);
                let mut remaining = spec.bytes;
                let mut scratch = [0u8; 65536];
                while remaining != 0 {
                    let count = remaining.min(scratch.len() as u64) as usize;
                    selected
                        .read_exact(&mut scratch[..count])
                        .map_err(|_| BAD)?;
                    out.write_all(&scratch[..count]).map_err(|_| BAD)?;
                    hash.update(&scratch[..count]).map_err(|_| BAD)?;
                    remaining -= count as u64;
                }
                if selected.read(&mut scratch[..1]).map_err(|_| BAD)? != 0
                    || hash.finish().map_err(|_| BAD)? != spec.input
                {
                    return Err("Фрагмент изменился после подтверждения.".into());
                }
                Ok(())
            }))
        },
    )?
}

#[cfg(test)]
fn publish_source(
    queue: &Queue,
    id: &str,
    spec: Spec,
    input: Vec<u8>,
    original: Option<&Path>,
) -> Result<()> {
    publish_source_with(queue, id, spec, original, move |stage, _| {
        bundle::create(&stage.join("input.wav"), &input)
    })
}

/// Build outside the live jobs inventory. Forced cancellation has exactly two
/// outcomes: an unpublished diagnostic stage, or one fully verified queued job.
fn publish_source_with(
    queue: &Queue,
    id: &str,
    spec: Spec,
    original: Option<&Path>,
    write_input: impl FnOnce(&Path, &Spec) -> Result<()>,
) -> Result<()> {
    if original.is_some() != spec.source.is_some() {
        return Err(BAD.into());
    }
    publish_source_images(queue, id, spec, |stage, spec| {
        if let Some(original) = original {
            let source = spec.source.as_ref().ok_or(BAD)?;
            let name = source
                .compressed
                .map_or("source.wav", |format| format.codec.filename());
            copy_confirmed_source(original, &stage.join(name), source)?;
        }
        write_input(stage, spec)
    })
}

/// Copy the exact approved original and canonical selection from the
/// same stable descriptor in one traversal. Both digests are independent;
/// a mismatch aborts before the manifest or live job can be published.
fn copy_approved_range(wav: &Path, stage: &Path, spec: &Spec) -> Result<()> {
    let expected = spec
        .source
        .as_ref()
        .filter(|s| s.compressed.is_none())
        .ok_or(BAD)?;
    verify::with_stable_file(
        &probe(wav.to_owned(), "recognition-queue-original"),
        MAX_WAV,
        |mut source, size| {
            if size != expected.bytes {
                return Err(BAD);
            }
            let geometry = selection::SelectedReader::new(&mut source, size, expected.request)?
                .into_geometry();
            if geometry.span != expected.span || geometry.byte_len() != spec.bytes {
                return Err(BAD);
            }
            source.seek(SeekFrom::Start(0)).map_err(|_| BAD)?;
            Ok(bundle::create_with(&stage.join("source.wav"), |original| {
                bundle::create_with(&stage.join("input.wav"), |input| {
                    let mut source_hash = FileDigest::new(size);
                    let mut input_hash = FileDigest::new(spec.bytes);
                    input.write_all(&geometry.header).map_err(|_| BAD)?;
                    input_hash.update(&geometry.header).map_err(|_| BAD)?;
                    let mut written = geometry.header.len() as u64;
                    let mut position = 0;
                    let mut scratch = [0u8; 65536];
                    while position < size {
                        let n = (size - position).min(scratch.len() as u64) as usize;
                        source.read_exact(&mut scratch[..n]).map_err(|_| BAD)?;
                        original.write_all(&scratch[..n]).map_err(|_| BAD)?;
                        source_hash.update(&scratch[..n]).map_err(|_| BAD)?;
                        if let Some(part) = geometry.intersection(position, n) {
                            let bytes = &scratch[part];
                            input.write_all(bytes).map_err(|_| BAD)?;
                            input_hash.update(bytes).map_err(|_| BAD)?;
                            written += bytes.len() as u64;
                        }
                        position += n as u64;
                    }
                    if written != spec.bytes
                        || source.read(&mut scratch[..1]).map_err(|_| BAD)? != 0
                        || source_hash.finish().map_err(|_| BAD)? != expected.hash
                        || input_hash.finish().map_err(|_| BAD)? != spec.input
                    {
                        return Err(
                            "Исходник изменился после проверки; задача не опубликована.".into()
                        );
                    }
                    Ok(())
                })
            }))
        },
    )?
}

fn publish_source_images(
    queue: &Queue,
    id: &str,
    mut spec: Spec,
    write_images: impl FnOnce(&Path, &Spec) -> Result<()>,
) -> Result<()> {
    // The GUI derives the ID from the approval. A cancelled unpublished stage
    // must not prevent the same source/approval from being prepared again.
    // Keep old diagnostic bytes, and exclusively create a fresh stage while
    // the queue lock is held. Never reuse a partial directory.
    let mut stage = None;
    for number in 1..=1024 {
        let path = queue.path.join(format!(".pending-audio-{id}-{number:04}"));
        match fs::create_dir(&path) {
            Ok(()) => {
                stage = Some(path);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(BAD.into()),
        }
    }
    let stage = stage.ok_or("Сохранено 1024 неполных подготовки этого источника; перенесите диагностические папки .pending-audio из очереди.")?;
    {
        let guard = Directory::acquire(&stage)?;
        fs::create_dir(stage.join("attempts")).map_err(|_| BAD)?;
        write_images(&stage, &spec)?;
        spec.id = id.to_owned();
        queue.check()?;
        publication::ready(&guard, &stage, "job.manifest", &spec.encode())?;
        let job = Job::load(&stage, id)?;
        job.verify_input()?;
        job.new_attempt(1)?;
        if job.current(1)?.status()? != Phase::Queued {
            return Err(BAD.into());
        }
        publication::sync_dir(&stage)?;
        publication::boundary("job.manifest", "audio-stage-verified")?;
    }
    queue.check()?;
    publication::move_new(&stage, &queue.path.join("jobs").join(id))?;
    publication::sync_dir(&queue.path.join("jobs"))?;
    publication::boundary("job.manifest", "audio-job-published")?;
    queue.job(id)?.verify_input()?;
    println!("job={id}\nattempt=1\nstatus=queued\nactivation=none");
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Incomplete,
    Queued,
    Running,
    CancelPending,
    Ready,
    NoNotes,
    Failed,
    Cancelled,
    Interrupted,
    TimedOut,
}

impl Phase {
    fn text(self) -> &'static str {
        match self {
            Self::Incomplete => "preparation-incomplete",
            Self::Queued => "queued",
            Self::Running => "running-or-interrupted",
            Self::CancelPending => "cancel-requested",
            Self::Ready => "ready",
            Self::NoNotes => "no-notes",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
            Self::TimedOut => "timed-out",
        }
    }

    fn terminal(self) -> bool {
        matches!(
            self,
            Self::Ready
                | Self::NoNotes
                | Self::Failed
                | Self::Cancelled
                | Self::Interrupted
                | Self::TimedOut
        )
    }

    fn retryable(self) -> bool {
        self != Self::Ready && (self.terminal() || self == Self::Incomplete)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Outcome {
    phase: Phase,
    samples: u64,
    notes: u64,
    size: u64,
    result: Digest,
    // None preserves the exact historical V1 encoding. Only new ready
    // Dettato results publish the separately bound representation metadata.
    studio: Option<Studio>,
}
impl Outcome {
    fn empty(phase: Phase) -> Self {
        Self {
            phase,
            samples: 0,
            notes: 0,
            size: 0,
            result: [0; 32],
            studio: None,
        }
    }

    fn encode(&self, job: Digest, n: u32) -> Vec<u8> {
        let version = if self.studio.is_some() { 2 } else { 1 };
        let mut text = format!(
            "PIANINO-RECOGNITION-OUTCOME-{version}\njob.sha256={}\nattempt={n}\nstatus={}\nsamples={}\nnotes={}\nresult.bytes={}\nresult.sha256={}\n",
            hex(&job),
            self.phase.text(),
            self.samples,
            self.notes,
            self.size,
            hex(&self.result)
        );
        if let Some(studio) = self.studio {
            text.push_str(&studio.encode());
        }
        text.into_bytes()
    }

    fn decode(bytes: &[u8], job: Digest, n: u32, engine: EngineKind) -> Result<Self> {
        let mut lines = std::str::from_utf8(bytes).map_err(|_| BAD)?.lines();
        let v2 = match lines.next() {
            Some("PIANINO-RECOGNITION-OUTCOME-1") => false,
            Some("PIANINO-RECOGNITION-OUTCOME-2") if engine == EngineKind::Dettato => true,
            _ => return Err(BAD.into()),
        };
        if revision_check::hash(field(&mut lines, "job.sha256=")?)? != job
            || number(field(&mut lines, "attempt=")?, MAX_ATTEMPTS as u64)? != n as u64
        {
            return Err(BAD.into());
        }
        let status = field(&mut lines, "status=")?;
        let phase = [
            Phase::Ready,
            Phase::NoNotes,
            Phase::Failed,
            Phase::Cancelled,
            Phase::Interrupted,
            Phase::TimedOut,
        ]
        .into_iter()
        .find(|phase| phase.text() == status)
        .ok_or(BAD)?;
        let value = Self {
            phase,
            samples: number(field(&mut lines, "samples=")?, engine.sample_limit())?,
            notes: number(field(&mut lines, "notes=")?, engine.note_limit())?,
            size: number(field(&mut lines, "result.bytes=")?, MAX_MIDI)?,
            result: revision_check::hash(field(&mut lines, "result.sha256=")?)?,
            studio: if v2 {
                Some(Studio::decode(&mut lines)?)
            } else {
                None
            },
        };
        let valid = match value.phase {
            Phase::Ready => {
                value.samples > 0 && value.notes > 0 && value.size > 0 && value.result != [0; 32]
            }
            Phase::NoNotes => {
                value.samples > 0 && value.notes == 0 && value.size == 0 && value.result == [0; 32]
            }
            _ => value == Self::empty(value.phase),
        };
        if !valid
            || value.studio.is_some_and(|studio| !studio.valid(&value))
            || value.encode(job, n) != bytes
        {
            return Err(BAD.into());
        }
        Ok(value)
    }

    fn check_selected(
        &self,
        job: Digest,
        n: u32,
        expected: &str,
        receipt: Option<&str>,
    ) -> Result<()> {
        if revision_check::hash(expected)? != self.result {
            return Err("Выбранный результат изменился; повторите проверку.".into());
        }
        if self.studio.is_some() && receipt.is_none() {
            return Err("Для двух результатов нужна актуальная проверка квитанции попытки.".into());
        }
        if let Some(receipt) = receipt
            && revision_check::hash(receipt)? != sha256(&self.encode(job, n))
        {
            return Err("Квитанция результата изменилась; повторите проверку.".into());
        }
        Ok(())
    }
}

struct Attempt {
    path: PathBuf,
    guard: Directory,
    job: Digest,
    n: u32,
    engine: EngineKind,
}

impl Attempt {
    fn open(job: &Job, n: u32) -> Result<Self> {
        let path = job.path.join("attempts").join(attempt_name(n));
        Ok(Self {
            guard: Directory::acquire(&path)?,
            path,
            job: job.hash,
            n,
            engine: job.spec.engine,
        })
    }

    fn lock(&self) -> Result<switch_lab::Lock> {
        self.guard.check()?;
        switch_lab::acquire_lock(&self.path.join("transition.lock"), ATTEMPT_LOCK)
    }

    // A cancellation writer may have published its marker while still
    // owning the short transition lease. The worker must not mistake that
    // normal handoff for a failed inference or abandon its terminal record.
    fn lock_for_commit(&self) -> Result<switch_lab::Lock> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            self.guard.check()?;
            match self.lock() {
                Ok(lock) => return Ok(lock),
                Err(error) if Instant::now() >= deadline => return Err(error),
                Err(_) => std::thread::sleep(Duration::from_millis(15)),
            }
        }
    }

    fn mark(&self, phase: &str) -> Result<()> {
        publication::ready(
            &self.guard,
            &self.path,
            &format!("{phase}.manifest"),
            &marker(self.job, self.n, phase),
        )?;
        Ok(())
    }

    fn has(&self, phase: &str) -> Result<bool> {
        let file = self.path.join(format!("{phase}.manifest"));
        if state(&file) == State::Missing {
            return Ok(false);
        }
        if read(&file, 4096)? != marker(self.job, self.n, phase) {
            return Err(BAD.into());
        }
        Ok(true)
    }

    fn pending(&self, phase: &str) -> bool {
        state(&self.path.join(format!("{phase}.manifest.pending"))) != State::Missing
    }

    fn cancel_signal(&self) -> bool {
        state(&self.path.join("cancel.manifest")) != State::Missing || self.pending("cancel")
    }

    fn publish_outcome(&self, name: &str, outcome: &Outcome) -> Result<()> {
        publication::ready(
            &self.guard,
            &self.path,
            name,
            &outcome.encode(self.job, self.n),
        )?;
        Ok(())
    }

    fn outcome(&self) -> Result<Option<Outcome>> {
        let mut found = None;
        for name in ["outcome.manifest", "recovered.manifest"] {
            let file = self.path.join(name);
            if state(&file) == State::Missing {
                continue;
            }
            if found.is_some() {
                return Err(BAD.into());
            }
            let outcome = Outcome::decode(&read(&file, 4096)?, self.job, self.n, self.engine)?;
            if name == "recovered.manifest"
                && !matches!(outcome.phase, Phase::Interrupted | Phase::Cancelled)
            {
                return Err(BAD.into());
            }
            if outcome.phase == Phase::Ready {
                ResultFiles::read(&outcome, &self.path)?;
            }
            found = Some(outcome);
        }
        Ok(found)
    }

    fn status(&self) -> Result<Phase> {
        self.inspect().map(|(phase, _)| phase)
    }

    fn ready(&self) -> Result<Outcome> {
        match self.inspect()? {
            (Phase::Ready, Some(outcome)) => Ok(outcome),
            _ => Err(BAD.into()),
        }
    }

    fn inspect(&self) -> Result<(Phase, Option<Outcome>)> {
        self.guard.check()?;
        if !self.has("queued")? {
            // A genuine interruption during new_attempt can only leave
            // the lease and the pending queue marker. Never mistake lost
            // metadata on a finished attempt for a retryable preparation.
            for entry in fs::read_dir(&self.path).map_err(|_| BAD)? {
                let name = entry.map_err(|_| BAD)?.file_name();
                if name != "transition.lock" && name != "queued.manifest.pending" {
                    return Err(BAD.into());
                }
            }
            self.guard.check()?;
            return Ok((Phase::Incomplete, None));
        }
        let started = self.has("started")?;
        let cancelled = self.has("cancel")? || self.pending("cancel");
        if let Some(value) = self.outcome()? {
            if !started && !matches!(value.phase, Phase::Cancelled | Phase::Interrupted) {
                return Err(BAD.into());
            }
            if cancelled && value.phase != Phase::Cancelled {
                return Err(BAD.into());
            }
            return Ok((value.phase, Some(value)));
        }
        if self.pending("recovered") {
            return Ok((Phase::Incomplete, None));
        }
        if cancelled {
            return Ok((Phase::CancelPending, None));
        }
        if started || self.pending("started") || self.pending("outcome") {
            return Ok((Phase::Running, None));
        }
        if [TRANSCRIPTION, STUDIO_MIDI]
            .iter()
            .any(|name| state(&self.path.join(name)) != State::Missing)
        {
            return Err(BAD.into());
        }
        Ok((Phase::Queued, None))
    }
}

fn list(root: &Path) -> Result<()> {
    let queue = Queue::open(root)?;
    println!(
        "PIANINO-NATIVE-RECOGNITION-QUEUE-1\nstartup=manual\nlive-worker=not-observed\ninput-integrity=check-on-run-or-check-result"
    );
    if queue.engine == EngineKind::Dettato {
        println!("engine=dettato-native;experimental=true");
    }
    for id in queue.ids()? {
        let path = queue.path.join("jobs").join(&id);
        if state(&path.join("job.manifest")) == State::Missing {
            println!("job={id};status=preparation-incomplete");
            continue;
        }
        let job = queue.job(&id)?;
        let n = job.generations()?;
        if n == 0 {
            println!("job={id};attempt=0;status=preparation-incomplete");
        }
        for generation in 1..=n {
            let a = Attempt::open(&job, generation)?;
            let phase = a.status()?;
            if generation < n && !phase.retryable() {
                return Err(BAD.into());
            }
            println!(
                "job={id};attempt={generation};status={};current={}",
                phase.text(),
                generation == n
            );
        }
    }
    queue.check()?;
    println!("writes=none");
    Ok(())
}

enum Analysis {
    Notes {
        samples: usize,
        notes: usize,
        midi: Vec<u8>,
    },
    Dettato {
        samples: usize,
        notes: usize,
        output: writer::Dettato,
    },
    Empty {
        samples: usize,
    },
    Failed,
    Cancelled,
}

#[cfg(test)]
fn infer(model: &Path, bytes: &[u8], stop: &AtomicBool) -> Analysis {
    infer_inner(
        model,
        &mut std::io::Cursor::new(bytes),
        bytes.len() as u64,
        stop,
        BasicPitch::default(),
        None,
    )
}

fn infer_inner(
    model: &Path,
    input: &mut (impl Read + Seek),
    size: u64,
    stop: &AtomicBool,
    options: BasicPitch,
    checkpoints: Option<(&Job, u32, bool)>,
) -> Analysis {
    let mut run = || -> Result<Analysis> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let model = Model::load(&read(model, 230_444)?)?;
        let pcm = audio::read_compatible_wav_reader(input, size, stop)?;
        let notes = if let Some((job, attempt, resume)) = checkpoints {
            use pianino_recognition::checkpoint::Identity;
            let identity = Identity::new(job.hash, job.spec.input, &pcm, stop)?;
            let mut cache = recognition_checkpoint::Store::open(job, attempt, resume, identity)?;
            println!("checkpoint.mode={}", if resume { "resume" } else { "new" });
            println!("checkpoint.windows.available={}", cache.completed());
            model.recognize_cached_options(
                &pcm,
                stop,
                &mut cache,
                options,
                |done, total, restored| {
                    use std::io::Write;
                    println!(
                        "stage=checkpoint;done={done};total={total};source={}",
                        if restored { "restored" } else { "computed" }
                    );
                    let _ = std::io::stdout().flush();
                },
            )?
        } else {
            model.recognize_options(&pcm, stop, options, |done, total| {
                use std::io::Write;
                println!("stage=inference;done={done};total={total}");
                let _ = std::io::stdout().flush();
            })?
        };
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        if notes.is_empty() {
            return Ok(Analysis::Empty { samples: pcm.len() });
        }
        let midi = writer::basic_cancellable(&notes, pcm.len() as f64 / SAMPLE_RATE as f64, stop)?;
        if pianino_midi::parse(&midi).map(|song| song.notes.len()) != Ok(notes.len()) {
            return Err(BAD.into());
        }
        Ok(Analysis::Notes {
            samples: pcm.len(),
            notes: notes.len(),
            midi,
        })
    };
    match run() {
        Ok(result) => result,
        Err(error) if error == CANCELLED => Analysis::Cancelled,
        Err(_) => {
            if checkpoints.is_some() {
                // No private error/path in the durable outcome or stdout.
                println!("checkpoint-error=refused;next=explicit-fresh-run");
            }
            Analysis::Failed
        }
    }
}

#[cfg(test)]
fn run_with(
    root: &Path,
    id: &str,
    n: u32,
    work: impl FnOnce(&[u8], &AtomicBool) -> Analysis,
) -> Result<Phase> {
    run_context(root, id, n, EngineKind::BasicPitch, |_, bytes, stop| {
        work(bytes, stop)
    })
}

#[cfg(test)]
fn run_context(
    root: &Path,
    id: &str,
    n: u32,
    engine: EngineKind,
    work: impl FnOnce(&Job, &[u8], &AtomicBool) -> Analysis,
) -> Result<Phase> {
    run_context_with(
        root,
        id,
        n,
        engine,
        |job, _| job.input(),
        |job, bytes, stop, _| work(job, bytes, stop),
    )
}

fn run_verified_context(
    root: &Path,
    id: &str,
    n: u32,
    engine: EngineKind,
    work: impl FnOnce(&Job, &mut VerifiedReader<fs::File>, &AtomicBool) -> Analysis,
) -> Result<Phase> {
    run_verified_context_with_runtime(root, id, n, engine, |job, input, stop, _| {
        work(job, input, stop)
    })
}

fn run_verified_context_with_runtime(
    root: &Path,
    id: &str,
    n: u32,
    engine: EngineKind,
    work: impl FnOnce(&Job, &mut VerifiedReader<fs::File>, &AtomicBool, &Runtime) -> Analysis,
) -> Result<Phase> {
    run_context_with(root, id, n, engine, Job::verified_input_cancellable, work)
}

fn run_context_with<T>(
    root: &Path,
    id: &str,
    n: u32,
    engine: EngineKind,
    load: impl FnOnce(&Job, &AtomicBool) -> Result<T>,
    work: impl FnOnce(&Job, &mut T, &AtomicBool, &Runtime) -> Analysis,
) -> Result<Phase> {
    run_context_with_finalization(root, id, n, engine, load, work, |job, stop| {
        job.verify_input_cancellable(stop)
    })
}

fn run_context_with_finalization<T>(
    root: &Path,
    id: &str,
    n: u32,
    engine: EngineKind,
    load: impl FnOnce(&Job, &AtomicBool) -> Result<T>,
    work: impl FnOnce(&Job, &mut T, &AtomicBool, &Runtime) -> Analysis,
    verify_final: impl FnOnce(&Job, &AtomicBool) -> Result<()>,
) -> Result<Phase> {
    let queue = Queue::open(root)?;
    if queue.engine != engine {
        return Err("Выберите команду для движка этой очереди.".into());
    }
    // One worker and no concurrent queue mutations until the terminal
    // receipt is durable. A separate short lease serializes cancel/commit.
    let _lock = queue.lock()?;
    let job = queue.job(id)?;
    let attempt = job.current(n)?;
    // Refuse stale attempts before reading a potentially 512 MiB input.
    {
        let _transition = attempt.lock()?;
        if attempt.status()? != Phase::Queued {
            return Err(STALE.into());
        }
    }
    let stop = AtomicBool::new(false);
    let timed_out = AtomicBool::new(false);
    let runtime = Runtime::new(engine == EngineKind::Dettato);
    let result = std::thread::scope(|scope| -> Result<Option<(Analysis, Result<()>)>> {
        let (done, receiver) = mpsc::channel::<()>();
        scope.spawn({
            let attempt = &attempt;
            let stop = &stop;
            let timed_out = &timed_out;
            let runtime = &runtime;
            move || {
                // The same cancellation owner covers preparation and
                // inference. The model-runtime deadline begins only at
                // the actual started transition, as before.
                while let Err(mpsc::RecvTimeoutError::Timeout) =
                    receiver.recv_timeout(Duration::from_millis(15))
                {
                    if attempt.cancel_signal() {
                        stop.store(true, Ordering::Release);
                        break;
                    }
                    if runtime.expired() {
                        timed_out.store(true, Ordering::Release);
                        stop.store(true, Ordering::Release);
                        break;
                    }
                }
            }
        });
        let loaded = load(&job, &stop);
        let mut input = {
            let _transition = attempt.lock_for_commit()?;
            match attempt.status()? {
                // A queued cancellation already published the terminal
                // receipt. Never create a started marker or run a model.
                Phase::Cancelled if attempt.cancel_signal() => return Ok(None),
                Phase::Queued => {}
                _ => return Err(STALE.into()),
            }
            let input = loaded?;
            attempt.mark("started")?;
            runtime.start();
            input
        };
        let result = work(&job, &mut input, &stop, &runtime);
        // Close the clock at the actual inference boundary. A late timer
        // tick cannot convert a timely completion into a timeout.
        if runtime.finish() {
            timed_out.store(true, Ordering::Release);
            stop.store(true, Ordering::Release);
        }
        drop(input);
        // Keep the same cancellation watcher alive during the expensive
        // final source verification. Its inference clock is already closed.
        // A cancelled/timed-out attempt may publish only a non-musical
        // terminal receipt; it does not need a second full scan.
        let verified = if attempt.cancel_signal() || timed_out.load(Ordering::Acquire) {
            Err("Итоговая проверка источника прервана.".into())
        } else {
            verify_final(&job, &stop)
        };
        let _ = done.send(());
        Ok(Some((result, verified)))
    })?;
    let Some((result, verified)) = result else {
        return Ok(Phase::Cancelled);
    };
    // All cancellation requests are ordered against this final commit.
    let _transition = attempt.lock_for_commit()?;
    let phase = attempt.status()?;
    if !matches!(phase, Phase::Running | Phase::CancelPending) {
        return Err(STALE.into());
    }
    queue.check()?;
    job.check()?;
    let outcome = if attempt.cancel_signal() {
        Outcome::empty(Phase::Cancelled)
    } else if timed_out.load(Ordering::Acquire) {
        Outcome::empty(Phase::TimedOut)
    } else {
        // If a pending cancellation vanished or verification otherwise
        // failed, never treat a skipped/aborted scan as verified input.
        verified?;
        match result {
            Analysis::Cancelled => Outcome::empty(Phase::Cancelled),
            Analysis::Failed => Outcome::empty(Phase::Failed),
            Analysis::Empty { samples } => Outcome {
                samples: samples as u64,
                ..Outcome::empty(Phase::NoNotes)
            },
            Analysis::Notes {
                samples,
                notes,
                midi,
            } => {
                if engine != EngineKind::BasicPitch {
                    return Err(BAD.into());
                }
                if midi.len() as u64 > MAX_MIDI
                    || pianino_midi::parse(&midi).map(|song| song.notes.len()) != Ok(notes)
                {
                    return Err(BAD.into());
                }
                let outcome = Outcome {
                    phase: Phase::Ready,
                    samples: samples as u64,
                    notes: notes as u64,
                    size: midi.len() as u64,
                    result: sha256(&midi),
                    studio: None,
                };
                bundle::create(&attempt.path.join("transcription.mid"), &midi)?;
                if read(&attempt.path.join("transcription.mid"), MAX_MIDI)? != midi {
                    return Err(BAD.into());
                }
                outcome
            }
            Analysis::Dettato {
                samples,
                notes,
                output,
            } => {
                if engine != EngineKind::Dettato || output.transcription.len() as u64 > MAX_MIDI {
                    return Err(BAD.into());
                }
                let mut outcome = Outcome {
                    phase: Phase::Ready,
                    samples: samples as u64,
                    notes: notes as u64,
                    size: output.transcription.len() as u64,
                    result: sha256(&output.transcription),
                    studio: None,
                };
                outcome.studio = Some(Studio::from_writer(&output, &outcome)?);
                Outcome::decode(&outcome.encode(job.hash, n), job.hash, n, engine)?;
                let files = ResultFiles::verify(&outcome, output.transcription, output.studio)?;
                bundle::create(&attempt.path.join(TRANSCRIPTION), &files.transcription)?;
                if let Some(projection) = &files.projection {
                    bundle::create(&attempt.path.join(STUDIO_MIDI), projection)?;
                }
                ResultFiles::read(&outcome, &attempt.path)?;
                outcome
            }
        }
    };
    let encoded = outcome.encode(job.hash, n);
    Outcome::decode(&encoded, job.hash, n, job.spec.engine)?;
    attempt.publish_outcome("outcome.manifest", &outcome)?;
    if attempt.status()? != outcome.phase {
        return Err(BAD.into());
    }
    Ok(outcome.phase)
}

fn run(root: &Path, id: &str, n: u32, model: &Path) -> Result<()> {
    checked_path(model)?;
    let phase =
        run_verified_context(
            root,
            id,
            n,
            EngineKind::BasicPitch,
            |job, input, stop| match job.spec.basic_options() {
                Ok(options) => infer_inner(model, input, job.spec.bytes, stop, options, None),
                Err(_) => Analysis::Failed,
            },
        )?;
    println!("job={id}\nattempt={n}\nstatus={}", phase.text());
    Ok(())
}

fn run_checkpoint(root: &Path, id: &str, n: u32, model: &Path, resume: bool) -> Result<()> {
    checked_path(model)?;
    let phase =
        run_verified_context(
            root,
            id,
            n,
            EngineKind::BasicPitch,
            |job, input, stop| match job.spec.basic_options() {
                Ok(options) => infer_inner(
                    model,
                    input,
                    job.spec.bytes,
                    stop,
                    options,
                    Some((job, n, resume)),
                ),
                Err(_) => Analysis::Failed,
            },
        )?;
    println!("job={id}\nattempt={n}\nstatus={}", phase.text());
    Ok(())
}

fn cancel(root: &Path, id: &str, n: u32) -> Result<()> {
    let queue = Queue::open(root)?;
    let job = queue.job(id)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    if job.generations()? != n {
        return Err(STALE.into());
    }
    let phase = attempt.status()?;
    if !matches!(phase, Phase::Queued | Phase::Running | Phase::CancelPending) {
        return Err(STALE.into());
    }
    if !attempt.cancel_signal() {
        attempt.mark("cancel")?;
    }
    if phase == Phase::Queued {
        attempt.publish_outcome("outcome.manifest", &Outcome::empty(Phase::Cancelled))?;
        println!("status=cancelled");
    } else {
        println!("status=cancel-requested");
    }
    Ok(())
}

fn recover(root: &Path, id: &str, n: u32) -> Result<()> {
    let queue = Queue::open(root)?;
    // An active cooperating worker must hold this lease. No PID guessing.
    let _lock = queue.lock()?;
    let job = queue.job(id)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    if !matches!(attempt.status()?, Phase::Running | Phase::CancelPending) {
        return Err(STALE.into());
    }
    let phase = if attempt.cancel_signal() {
        Phase::Cancelled
    } else {
        Phase::Interrupted
    };
    attempt.publish_outcome("recovered.manifest", &Outcome::empty(phase))?;
    println!("status={}\nactivation=none", phase.text());
    Ok(())
}

fn retry(root: &Path, id: &str, n: u32) -> Result<()> {
    let queue = Queue::open(root)?;
    let _lock = queue.lock()?;
    let job = queue.job(id)?;
    if n == 0 {
        if job.generations()? != 0 {
            return Err(STALE.into());
        }
    } else {
        let attempt = job.current(n)?;
        if !attempt.status()?.retryable() {
            return Err("Сначала завершите или явно восстановите текущую попытку.".into());
        }
    }
    job.verify_input()?;
    job.new_attempt(n + 1)?;
    println!(
        "job={id}\nattempt={}\nstatus=queued\nactivation=none",
        n + 1
    );
    Ok(())
}

fn check_result(root: &Path, id: &str, n: u32) -> Result<()> {
    let queue = Queue::open(root)?;
    let job = queue.job(id)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    let outcome = attempt.ready()?;
    let files = ResultFiles::read(&outcome, &attempt.path)?;
    job.verify_input()?;
    let mut text = format!(
        "status=verified\nnotes={}\nsamples={}\nresult.sha256={}\n",
        outcome.notes,
        outcome.samples,
        hex(&outcome.result)
    );
    if job.spec.engine == EngineKind::Dettato || job.spec.options.is_some() {
        text.push_str(&format!(
            "outcome.sha256={}\n",
            hex(&sha256(&outcome.encode(job.hash, n)))
        ));
    }
    if job.spec.engine == EngineKind::Dettato {
        text.push_str(&files.studio.encode());
    }
    if let Some(options) = job.spec.options {
        text.push_str(&format!(
            "job.sha256={}\noptions={}\n",
            hex(&job.hash),
            options.encode()
        ));
    }
    println!("{text}writes=none");
    Ok(())
}

pub(super) fn command(args: &[OsString]) -> Option<Result<()>> {
    let command = args.first()?.to_str()?;
    let count = match command {
        "--recognition-init"
        | "--recognition-dettato-init"
        | "--recognition-audio-init"
        | "--recognition-dettato-audio-init"
        | "--recognition-list" => 2,
        "--recognition-plan" => 3,
        "--recognition-range-plan" => 5,
        "--recognition-options-plan" | "--recognition-options-plan-inspect" => 6,
        "--recognition-source-inspect" => 4,
        "--recognition-options-add" => 8,
        "--recognition-range-add" => 7,
        "--recognition-add"
        | "--recognition-run"
        | "--recognition-run-checkpoint"
        | "--recognition-resume"
        | "--recognition-dettato-run"
        | "--recognition-dettato-run-checkpoint"
        | "--recognition-dettato-resume"
        | "--recognition-stage-result"
        | "--recognition-stage-audition" => 5,
        "--recognition-export-result" => 6,
        "--recognition-export-wav"
        | "--recognition-export-wav-cancellable"
        | "--recognition-export-wav-verified"
        | "--recognition-export-wav-verified-cancellable" => 8,
        "--recognition-check-wav" => 3,
        "--recognition-dettato-cpu-plan" => 7,
        "--recognition-check-export" => 3,
        "--recognition-cancel"
        | "--recognition-recover"
        | "--recognition-retry"
        | "--recognition-check-result"
        | "--recognition-checkpoints"
        | "--recognition-dettato-checkpoints" => 4,
        _ => return None,
    };
    let extended = matches!(
        command,
        "--recognition-export-result"
            | "--recognition-stage-result"
            | "--recognition-stage-audition"
    ) && args.len() == count + 1;
    if args.len() != count && !extended {
        return Some(Err(
            "Неверное число аргументов очереди распознавания.".into()
        ));
    }
    let root = Path::new(&args[1]);
    let text = |i: usize| args[i].to_str().ok_or_else(|| BAD.to_owned());
    let n = || -> Result<u32> { Ok(number(text(3)?, MAX_ATTEMPTS as u64)? as u32) };
    Some((|| match command {
        "--recognition-init" => init(root),
        "--recognition-dettato-init" => init_kind(root, EngineKind::Dettato),
        "--recognition-audio-init" => init_format(root, EngineKind::BasicPitch, true),
        "--recognition-dettato-audio-init" => init_format(root, EngineKind::Dettato, true),
        "--recognition-list" => list(root),
        "--recognition-plan" => plan(root, Path::new(&args[2])),
        "--recognition-add" => add(root, text(2)?, Path::new(&args[3]), text(4)?),
        "--recognition-range-plan" => plan_range(
            root,
            Path::new(&args[2]),
            Selection::arguments_read(text(3)?, text(4)?)?,
        ),
        "--recognition-range-add" => add_range(
            root,
            text(2)?,
            Path::new(&args[3]),
            text(4)?,
            Selection::arguments_read(text(5)?, text(6)?)?,
        ),
        "--recognition-source-inspect" => {
            source_inspect(root, Selection::arguments_read(text(2)?, text(3)?)?)
        }
        "--recognition-options-plan-inspect" => plan_options_inspect(
            root,
            Path::new(&args[2]),
            Selection::arguments_read(text(3)?, text(4)?)?,
            Options::decode(text(5)?)?,
        ),
        "--recognition-options-plan" => plan_options(
            root,
            Path::new(&args[2]),
            Selection::arguments_read(text(3)?, text(4)?)?,
            Options::decode(text(5)?)?,
        ),
        "--recognition-options-add" => add_options(
            root,
            text(2)?,
            Path::new(&args[3]),
            text(4)?,
            Selection::arguments_read(text(5)?, text(6)?)?,
            Some(Options::decode(text(7)?)?),
        ),
        "--recognition-run" => run(root, text(2)?, n()?, Path::new(&args[4])),
        "--recognition-run-checkpoint" | "--recognition-resume" => run_checkpoint(
            root,
            text(2)?,
            n()?,
            Path::new(&args[4]),
            command == "--recognition-resume",
        ),
        "--recognition-checkpoints" => recognition_checkpoint::inspect(root, text(2)?, n()?),
        "--recognition-dettato-run"
        | "--recognition-dettato-run-checkpoint"
        | "--recognition-dettato-resume" => dettato_queue::run(
            root,
            text(2)?,
            n()?,
            Path::new(&args[4]),
            match command {
                "--recognition-dettato-run-checkpoint" => Some(false),
                "--recognition-dettato-resume" => Some(true),
                _ => None,
            },
        ),
        "--recognition-dettato-checkpoints" => dettato_queue::inspect(root, text(2)?, n()?),
        "--recognition-dettato-cpu-plan" => cpu_plan::inspect(
            root,
            text(2)?,
            n()?,
            text(4)?,
            Path::new(&args[5]),
            text(6)?,
        ),
        "--recognition-cancel" => cancel(root, text(2)?, n()?),
        "--recognition-recover" => recover(root, text(2)?, n()?),
        "--recognition-retry" => retry(root, text(2)?, n()?),
        "--recognition-check-result" => check_result(root, text(2)?, n()?),
        "--recognition-export-result" => result_export::export(
            root,
            text(2)?,
            n()?,
            text(4)?,
            Path::new(&args[5]),
            if extended { Some(text(6)?) } else { None },
        ),
        "--recognition-export-wav"
        | "--recognition-export-wav-cancellable"
        | "--recognition-export-wav-verified"
        | "--recognition-export-wav-verified-cancellable" => result_export::export_wav(
            result_export::ArchiveWavRequest {
                root,
                id: text(2)?,
                attempt: n()?,
                expected: text(4)?,
                output: Path::new(&args[5]),
                tone: match text(6)? {
                    "classic" => pianino_preview::Tone::Classic,
                    "expressive" => pianino_preview::Tone::Expressive,
                    _ => return Err("Выберите classic или expressive.".into()),
                },
                outcome: text(7)?,
            },
            command.ends_with("-cancellable"),
            command.contains("-verified"),
        ),
        "--recognition-check-wav" => result_export::check_wav(root, text(2)?),
        "--recognition-stage-result" => result_export::stage(
            root,
            text(2)?,
            n()?,
            text(4)?,
            if extended { Some(text(5)?) } else { None },
        ),
        "--recognition-stage-audition" => result_export::stage_audition(
            root,
            text(2)?,
            n()?,
            text(4)?,
            if extended { Some(text(5)?) } else { None },
        ),
        "--recognition-check-export" => result_export::check(root, text(2)?),
        _ => unreachable!(),
    })())
}

#[path = "recognition_dettato.rs"]
mod dettato_queue;

#[path = "recognition_cpu_plan.rs"]
mod cpu_plan;

#[path = "recognition_checkpoint.rs"]
mod recognition_checkpoint;

#[path = "recognition_result.rs"]
mod result_export;

#[path = "recognition_audio_diagnostics.rs"]
mod audio_diagnostics;
pub(super) fn diagnostic_audio_analyze(
    root: &Path,
    expected: &str,
    run_id: &str,
    engine: &str,
    model: &Path,
) -> Result<pianino_neon::audio_diagnostics::Report> {
    audio_diagnostics::analyze(root, expected, run_id, engine, model)
}

#[cfg(test)]
#[path = "recognition_queue_tests.rs"]
mod tests;
