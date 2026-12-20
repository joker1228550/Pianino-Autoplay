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
use pianino_neon::recognition_selection::{self as selection, Selection, Span};
use pianino_recognition::{CANCELLED, Model, PIN, SAMPLE_RATE, audio, writer};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const BAD: &str = "Очередь или попытка распознавания неполна, повреждена или изменена.";
const STALE: &str = "Выберите актуальный номер попытки; прежнее состояние не изменено.";
const ROOT: &[u8] =
    b"PIANINO-RECOGNITION-QUEUE-1\nengine=basic-pitch\nsource=local-wav\nstartup=manual\n";
const DETTATO_ROOT: &[u8] =
    b"PIANINO-RECOGNITION-QUEUE-1\nengine=dettato-native\nsource=local-wav\nstartup=manual\n";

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

    fn validate(self, bytes: &[u8]) -> Result<usize> {
        let stop = AtomicBool::new(false);
        match self {
            Self::BasicPitch => Ok(audio::read_wav_bytes(bytes, &stop)?.len()),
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
const MAX_RUNTIME: Duration = Duration::from_secs(1800);
type Digest = [u8; 32];
type Result<T> = std::result::Result<T, String>;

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
}
impl Queue {
    fn open(path: &Path) -> Result<Self> {
        first_start::isolated(path)?;
        let root = Directory::acquire(path)?;
        let jobs = Directory::acquire(&path.join("jobs"))?;
        let manifest = read(&path.join("recognition-queue.manifest"), 4096)?;
        let engine = match manifest.as_slice() {
            ROOT => EngineKind::BasicPitch,
            DETTATO_ROOT => EngineKind::Dettato,
            _ => return Err(BAD.into()),
        };
        let queue = Self {
            path: path.to_owned(),
            root,
            jobs,
            engine,
        };
        queue.check()?;
        Ok(queue)
    }

    fn check(&self) -> Result<()> {
        self.root.check()?;
        self.jobs.check()?;
        if read(&self.path.join("recognition-queue.manifest"), 4096)? != self.engine.root() {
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
        if job.spec.engine != self.engine {
            return Err(BAD.into());
        }
        Ok(job)
    }
}

fn init(path: &Path) -> Result<()> {
    init_kind(path, EngineKind::BasicPitch)
}

fn init_kind(path: &Path, engine: EngineKind) -> Result<()> {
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
    publication::ready(&root, path, "recognition-queue.manifest", engine.root())?;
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
}

impl SelectedSource {
    fn encode(&self) -> String {
        let [start, end] = self.request.arguments();
        format!(
            "selection=wav-frames\nsource.bytes={}\nsource.sha256={}\nsource.rate={}\nsource.frames={}\nselection.start-us={start}\nselection.end-us={end}\nselection.first-frame={}\nselection.end-frame={}\n",
            self.bytes,
            hex(&self.hash),
            self.span.rate,
            self.span.source_frames,
            self.span.first,
            self.span.end
        )
    }

    fn decode<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Result<Self> {
        if field(lines, "selection=")? != "wav-frames" {
            return Err(BAD.into());
        }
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
        if bytes < 44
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
}
impl Spec {
    fn encode(&self) -> Vec<u8> {
        let version = if self.source.is_some() { 2 } else { 1 };
        let selection = self
            .source
            .as_ref()
            .map_or_else(|| "selection=whole-wav\n".into(), SelectedSource::encode);
        format!("PIANINO-RECOGNITION-JOB-{version}\nid={}\ninput.bytes={}\ninput.sha256={}\nengine={}\nmodel.sha256={}\n{selection}",
            self.id, self.bytes, hex(&self.input), self.engine.name(), self.engine.model()).into_bytes()
    }

    fn decode(bytes: &[u8], id: &str) -> Result<Self> {
        let mut lines = std::str::from_utf8(bytes).map_err(|_| BAD)?.lines();
        let version = lines.next().ok_or(BAD)?;
        if !matches!(
            version,
            "PIANINO-RECOGNITION-JOB-1" | "PIANINO-RECOGNITION-JOB-2"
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
        let source = if version == "PIANINO-RECOGNITION-JOB-2" {
            Some(SelectedSource::decode(&mut lines)?)
        } else {
            None
        };
        let spec = Self {
            id: id.to_owned(),
            bytes: size,
            input,
            engine,
            source,
        };
        if spec.bytes < 44 || spec.encode() != bytes {
            return Err(BAD.into());
        }
        Ok(spec)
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

    fn input(&self) -> Result<Vec<u8>> {
        self.check()?;
        let bytes = read(&self.path.join("input.wav"), MAX_WAV)?;
        if bytes.len() as u64 != self.spec.bytes || sha256(&bytes) != self.spec.input {
            return Err("Сохранённый WAV изменён; анализ не запущен.".into());
        }
        if let Some(source) = &self.spec.source {
            let original = read(&self.path.join("source.wav"), MAX_WAV)?;
            if original.len() as u64 != source.bytes || sha256(&original) != source.hash {
                return Err("Сохранённый исходник фрагмента изменён; анализ не запущен.".into());
            }
            let selected = selection::prepare(&original, source.request)?;
            if selected.span != source.span || selected.bytes != bytes {
                return Err(BAD.into());
            }
        }
        Ok(bytes)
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

fn plan(root: &Path, wav: &Path) -> Result<()> {
    let queue = Queue::open(root)?;
    outside_file(root, wav)?;
    let bytes = read(wav, MAX_WAV)?;
    let samples = queue.engine.validate(&bytes)?;
    queue.check()?;
    println!(
        "PIANINO-RECOGNITION-ADD-PLAN-1\ninput.bytes={}\ninput.sha256={}\nsamples={}\nengine={}\nwrites=none",
        bytes.len(),
        hex(&sha256(&bytes)),
        samples,
        queue.engine.name()
    );
    Ok(())
}

fn add(root: &Path, id: &str, wav: &Path, expected: &str) -> Result<()> {
    id_ok(id)?;
    let queue = Queue::open(root)?;
    let _lock = queue.lock()?;
    outside_file(root, wav)?;
    let bytes = read(wav, MAX_WAV)?;
    let hash = sha256(&bytes);
    if revision_check::hash(expected)? != hash {
        return Err("WAV изменился; повторите просмотр.".into());
    }
    // Validate the exact in-memory source through the real WAV decoder.
    queue.engine.validate(&bytes)?;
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
    let path = queue.path.join("jobs").join(id);
    fs::create_dir(&path).map_err(|_| BAD)?;
    let guard = Directory::acquire(&path)?;
    fs::create_dir(path.join("attempts")).map_err(|_| BAD)?;
    bundle::create(&path.join("input.wav"), &bytes)?;
    if read(&path.join("input.wav"), MAX_WAV)? != bytes {
        return Err(BAD.into());
    }
    let spec = Spec {
        id: id.to_owned(),
        bytes: bytes.len() as u64,
        input: hash,
        engine: queue.engine,
        source: None,
    };
    queue.check()?;
    publication::ready(&guard, &path, "job.manifest", &spec.encode())?;
    let job = queue.job(id)?;
    job.new_attempt(1)?;
    println!("job={id}\nattempt=1\nstatus=queued\nactivation=none");
    Ok(())
}

struct RangePlan {
    source: Vec<u8>,
    prepared: selection::Prepared,
    spec: Spec,
    receipt: String,
    digest: Digest,
}

fn range_plan(queue: &Queue, wav: &Path, request: Selection) -> Result<RangePlan> {
    outside_file(&queue.path, wav)?;
    let source = read(wav, MAX_WAV)?;
    let prepared = selection::prepare(&source, request)?;
    let samples = queue.engine.validate(&prepared.bytes)?;
    let spec = Spec {
        // Plan identity excludes an eventual job ID, but includes every input
        // and selection field. Publication binds it to the chosen ID later.
        id: "00000000000000000000000000000000".into(),
        bytes: prepared.bytes.len() as u64,
        input: sha256(&prepared.bytes),
        engine: queue.engine,
        source: Some(SelectedSource {
            bytes: source.len() as u64,
            hash: sha256(&source),
            request,
            span: prepared.span,
        }),
    };
    let receipt = format!(
        "PIANINO-RECOGNITION-ADD-PLAN-2\ninput.bytes={}\ninput.sha256={}\nsamples={samples}\nengine={}\n{}writes=none\n",
        spec.bytes,
        hex(&spec.input),
        spec.engine.name(),
        spec.source.as_ref().ok_or(BAD)?.encode()
    );
    let digest = sha256(receipt.as_bytes());
    queue.check()?;
    Ok(RangePlan {
        source,
        prepared,
        spec,
        receipt,
        digest,
    })
}

fn plan_range(root: &Path, wav: &Path, request: Selection) -> Result<()> {
    let queue = Queue::open(root)?;
    let plan = range_plan(&queue, wav, request)?;
    println!("{}plan.sha256={}", plan.receipt, hex(&plan.digest));
    Ok(())
}

fn add_range(root: &Path, id: &str, wav: &Path, expected: &str, request: Selection) -> Result<()> {
    id_ok(id)?;
    let queue = Queue::open(root)?;
    let _lock = queue.lock()?;
    let mut plan = range_plan(&queue, wav, request)?;
    if revision_check::hash(expected)? != plan.digest {
        return Err("Исходник или фрагмент изменился; повторите предварительную проверку.".into());
    }
    let ids = queue.ids()?;
    if ids.len() >= MAX_JOBS || ids.iter().any(|old| old == id) {
        return Err("Идентификатор занят или очередь заполнена.".into());
    }
    for old in ids {
        let path = queue.path.join("jobs").join(&old);
        if state(&path.join("job.manifest")) != State::Missing
            && queue.job(&old)?.spec.input == plan.spec.input
        {
            return Err("Точный WAV уже представлен в очереди; используйте повтор задачи.".into());
        }
    }
    let path = queue.path.join("jobs").join(id);
    fs::create_dir(&path).map_err(|_| BAD)?;
    let guard = Directory::acquire(&path)?;
    fs::create_dir(path.join("attempts")).map_err(|_| BAD)?;
    // The complete original remains available for an independent derivation
    // of the saved range, even after the source outside the queue is moved.
    bundle::create(&path.join("source.wav"), &plan.source)?;
    bundle::create(&path.join("input.wav"), &plan.prepared.bytes)?;
    if read(&path.join("source.wav"), MAX_WAV)? != plan.source
        || read(&path.join("input.wav"), MAX_WAV)? != plan.prepared.bytes
    {
        return Err(BAD.into());
    }
    plan.spec.id = id.to_owned();
    queue.check()?;
    publication::ready(&guard, &path, "job.manifest", &plan.spec.encode())?;
    let job = queue.job(id)?;
    job.input()?;
    job.new_attempt(1)?;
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

fn infer(model: &Path, bytes: &[u8], stop: &AtomicBool) -> Analysis {
    infer_inner(model, bytes, stop, None)
}

fn infer_inner(
    model: &Path,
    bytes: &[u8],
    stop: &AtomicBool,
    checkpoints: Option<(&Job, u32, bool)>,
) -> Analysis {
    let run = || -> Result<Analysis> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        let model = Model::load(&read(model, 230_444)?)?;
        let pcm = audio::read_wav_bytes(bytes, stop)?;
        let notes = if let Some((job, attempt, resume)) = checkpoints {
            use pianino_recognition::checkpoint::Identity;
            let identity = Identity::new(job.hash, job.spec.input, &pcm, stop)?;
            let mut cache = recognition_checkpoint::Store::open(job, attempt, resume, identity)?;
            println!("checkpoint.mode={}", if resume { "resume" } else { "new" });
            println!("checkpoint.windows.available={}", cache.completed());
            model.recognize_with(&pcm, stop, &mut cache, |done, total, restored| {
                use std::io::Write;
                println!(
                    "stage=checkpoint;done={done};total={total};source={}",
                    if restored { "restored" } else { "computed" }
                );
                let _ = std::io::stdout().flush();
            })?
        } else {
            model.recognize(&pcm, stop, |done, total| {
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
        let midi = writer::basic(&notes, pcm.len() as f64 / SAMPLE_RATE as f64)?;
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

fn run_context(
    root: &Path,
    id: &str,
    n: u32,
    engine: EngineKind,
    work: impl FnOnce(&Job, &[u8], &AtomicBool) -> Analysis,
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
    let input = job.input()?;
    {
        let _transition = attempt.lock()?;
        if attempt.status()? != Phase::Queued {
            return Err(STALE.into());
        }
        attempt.mark("started")?;
    }
    let stop = AtomicBool::new(false);
    let timed_out = AtomicBool::new(false);
    let (done, receiver) = mpsc::channel();
    let result = std::thread::scope(|scope| {
        let done = done;
        scope.spawn({
            let attempt = &attempt;
            let stop = &stop;
            let timed_out = &timed_out;
            move || {
                let start = Instant::now();
                while let Err(mpsc::RecvTimeoutError::Timeout) =
                    receiver.recv_timeout(Duration::from_millis(15))
                {
                    if attempt.cancel_signal() {
                        stop.store(true, Ordering::Release);
                        break;
                    }
                    if start.elapsed() >= MAX_RUNTIME {
                        timed_out.store(true, Ordering::Release);
                        stop.store(true, Ordering::Release);
                        break;
                    }
                }
            }
        });
        let result = work(&job, &input, &stop);
        let _ = done.send(());
        result
    });
    // Keep the queue lease but let a cancellation writer acquire the
    // transition lease while we revalidate up to 512 MiB of audio.
    drop(input);
    job.input()?;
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
    let phase = run_with(root, id, n, |bytes, stop| infer(model, bytes, stop))?;
    println!("job={id}\nattempt={n}\nstatus={}", phase.text());
    Ok(())
}

fn run_checkpoint(root: &Path, id: &str, n: u32, model: &Path, resume: bool) -> Result<()> {
    checked_path(model)?;
    let phase = run_context(root, id, n, EngineKind::BasicPitch, |job, bytes, stop| {
        infer_inner(model, bytes, stop, Some((job, n, resume)))
    })?;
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
    job.input()?;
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
    job.input()?;
    let mut text = format!(
        "status=verified\nnotes={}\nsamples={}\nresult.sha256={}\n",
        outcome.notes,
        outcome.samples,
        hex(&outcome.result)
    );
    if job.spec.engine == EngineKind::Dettato {
        text.push_str(&format!(
            "outcome.sha256={}\n",
            hex(&sha256(&outcome.encode(job.hash, n)))
        ));
        text.push_str(&files.studio.encode());
    }
    println!("{text}writes=none");
    Ok(())
}

pub(super) fn command(args: &[OsString]) -> Option<Result<()>> {
    let command = args.first()?.to_str()?;
    let count = match command {
        "--recognition-init" | "--recognition-dettato-init" | "--recognition-list" => 2,
        "--recognition-plan" => 3,
        "--recognition-range-plan" => 5,
        "--recognition-range-add" => 7,
        "--recognition-add"
        | "--recognition-run"
        | "--recognition-run-checkpoint"
        | "--recognition-resume"
        | "--recognition-dettato-run"
        | "--recognition-dettato-run-checkpoint"
        | "--recognition-dettato-resume"
        | "--recognition-stage-result" => 5,
        "--recognition-export-result" => 6,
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
        "--recognition-export-result" | "--recognition-stage-result"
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
        "--recognition-stage-result" => result_export::stage(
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

#[cfg(test)]
#[path = "recognition_queue_tests.rs"]
mod tests;
