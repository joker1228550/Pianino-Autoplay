//! Experimental Dettato queue adapter. Same job/attempt lease and durable
//! publication protocol as Basic Pitch, but a distinct checkpoint format.
//! No automatic activation or cross-engine resume.
use super::*;
use pianino_recognition::dettato::{
    self, Track,
    checkpoint::{Identity, MAX_BLOCK, MAX_SEGMENTS, MAX_TOTAL, Segments, pcm_digest},
    engine::{Engine, SegmentInfo, Stage},
};
use std::collections::BTreeSet;

const DIR: &str = "dettato-checkpoints";
const MANIFEST: &str = "dettato-checkpoints.manifest";
const INVALID: &str = "Контрольные точки недоступны, изменены или несовместимы. Для пересчёта выберите обычный запуск.";

fn segment_name(index: usize) -> String {
    format!("segment-{index:06}.pchk")
}

fn pending_name(index: usize, attempt: u32) -> String {
    format!("segment-{index:06}-attempt-{attempt:08}.pending")
}

pub(super) struct Store {
    path: PathBuf,
    guard: Directory,
    identity: Identity,
    attempt: u32,
    complete: usize,
    bytes: u64,
}

impl Store {
    #[cfg(test)]
    pub(super) fn open(job: &Job, attempt: u32, resume: bool, identity: Identity) -> Result<Self> {
        Self::open_cancellable(job, attempt, resume, identity, &AtomicBool::new(false))
    }

    // Admission is read-only and bounded by the manifest/inventory limits.
    // Fresh runs repeat it after loading models, before creating anything.
    fn admit(job: &Job, attempt: u32, resume: bool, stop: &AtomicBool) -> Result<PathBuf> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        job.check()?;
        // The extra number permits inspection of the final attempt's
        // preserved pending file. It is never another writer attempt.
        if job.spec.engine != EngineKind::Dettato
            || attempt == 0
            || attempt > MAX_ATTEMPTS + 1
            || (!resume && attempt > MAX_ATTEMPTS)
        {
            return Err(INVALID.into());
        }
        let path = job.path.join(DIR);
        if resume {
            if attempt < 2 || state(&path) != State::Directory {
                return Err(INVALID.into());
            }
        } else if state(&path) != State::Missing {
            return Err(
                "Контрольные точки уже существуют. Выберите явное продолжение или обычный запуск."
                    .into(),
            );
        }
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(path)
    }

    fn open_cancellable(
        job: &Job,
        attempt: u32,
        resume: bool,
        identity: Identity,
        stop: &AtomicBool,
    ) -> Result<Self> {
        let path = Self::admit(job, attempt, resume, stop)?;
        if !resume {
            fs::create_dir(&path).map_err(|_| INVALID)?;
            let guard = Directory::acquire(&path)?;
            publication::ready(&guard, &path, MANIFEST, identity.manifest())?;
        }
        let guard = Directory::acquire(&path)?;
        let mut store = Self {
            path,
            guard,
            identity,
            attempt,
            complete: 0,
            bytes: 0,
        };
        store.scan(stop)?;
        job.check()?;
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(store)
    }

    fn check(&self) -> Result<()> {
        self.guard.check()?;
        if read(&self.path.join(MANIFEST), 4096)? != self.identity.manifest() {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn scan(&mut self, stop: &AtomicBool) -> Result<()> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()?;
        let mut complete = BTreeSet::new();
        let mut pending = BTreeSet::new();
        let mut bytes = 0u64;
        let mut count = 0usize;
        for entry in fs::read_dir(&self.path).map_err(|_| INVALID)? {
            if stop.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            count += 1;
            if count > MAX_SEGMENTS + MAX_ATTEMPTS as usize + 1 {
                return Err(INVALID.into());
            }
            let entry = entry.map_err(|_| INVALID)?;
            let name = entry.file_name().into_string().map_err(|_| INVALID)?;
            let State::File(size) = state(&entry.path()) else {
                return Err(INVALID.into());
            };
            bytes = bytes
                .checked_add(size)
                .filter(|v| *v <= MAX_TOTAL)
                .ok_or(INVALID)?;
            if name == MANIFEST {
                continue;
            }
            let rest = name.strip_prefix("segment-").ok_or(INVALID)?;
            if let Some(index) = rest.strip_suffix(".pchk") {
                let i: usize = index.parse().map_err(|_| INVALID)?;
                if i >= self.identity.segments()
                    || name != segment_name(i)
                    || size == 0
                    || size > MAX_BLOCK as u64
                    || !complete.insert(i)
                {
                    return Err(INVALID.into());
                }
            } else if let Some((index, attempt)) = rest
                .strip_suffix(".pending")
                .and_then(|s| s.split_once("-attempt-"))
            {
                let i: usize = index.parse().map_err(|_| INVALID)?;
                let n: u32 = attempt.parse().map_err(|_| INVALID)?;
                // A prior attempt may have been killed during publication.
                // Its exact pending bytes are retained, never read as data.
                if i >= self.identity.segments()
                    || n == 0
                    || n >= self.attempt
                    || n > MAX_ATTEMPTS
                    || name != pending_name(i, n)
                    || size > MAX_BLOCK as u64
                    || !pending.insert(n)
                {
                    return Err(INVALID.into());
                }
            } else {
                return Err(INVALID.into());
            }
        }
        if complete.iter().copied().ne(0..complete.len()) {
            return Err(INVALID.into());
        }
        self.complete = complete.len();
        self.bytes = bytes;
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()
    }

    pub(super) fn validate_all(
        &mut self,
        source: &mut audio::SourceReader<impl Read + Seek>,
        stop: &AtomicBool,
    ) -> Result<()> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()?;
        self.identity
            .validate_source(source.frames(), source.rate(), Some(source.rate()))?;
        let chunks = dettato::chunks_at_rate(source.frames(), source.rate() as usize)?;
        for (index, chunk) in chunks.into_iter().take(self.complete).enumerate() {
            if stop.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            let digest = pcm_digest(&source.read_range(chunk.context, stop)?, stop)?;
            if self.read_cancellable(index, digest, stop)?.is_none() {
                return Err(INVALID.into());
            }
        }
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()
    }

    pub(super) fn completed(&self) -> usize {
        self.complete
    }

    pub(super) fn total(&self) -> usize {
        self.identity.segments()
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Segments for Store {
    fn read(&mut self, index: usize, pcm: Digest) -> Result<Option<(Vec<Track>, SegmentInfo)>> {
        self.read_cancellable(index, pcm, &AtomicBool::new(false))
    }

    fn read_cancellable(
        &mut self,
        index: usize,
        pcm: Digest,
        stop: &AtomicBool,
    ) -> Result<Option<(Vec<Track>, SegmentInfo)>> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()?;
        if index >= self.identity.segments() {
            return Err(INVALID.into());
        }
        let path = self.path.join(segment_name(index));
        if index >= self.complete {
            if index != self.complete || state(&path) != State::Missing {
                return Err(INVALID.into());
            }
            return if stop.load(Ordering::Acquire) {
                Err(CANCELLED.into())
            } else {
                Ok(None)
            };
        }
        // Preserve the existing no-follow descriptor/stamp checks while
        // reading bounded blocks. A cancelled read never becomes a miss.
        let data = verify::with_stable_file(
            &probe(path, "recognition-checkpoint"),
            MAX_BLOCK as u64,
            |mut file, expected| {
                let mut data = Vec::with_capacity(expected as usize);
                let mut block = [0u8; 64 * 1024];
                while data.len() < expected as usize {
                    if stop.load(Ordering::Acquire) {
                        return Err(CANCELLED);
                    }
                    let n = (expected as usize - data.len()).min(block.len());
                    file.read_exact(&mut block[..n]).map_err(|_| INVALID)?;
                    data.extend_from_slice(&block[..n]);
                }
                if stop.load(Ordering::Acquire) {
                    return Err(CANCELLED);
                }
                Ok(data)
            },
        )?;
        let map = self.identity.decode_cancellable(index, pcm, &data, stop)?;
        self.check()?;
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(Some(map))
    }

    fn save(
        &mut self,
        index: usize,
        pcm: Digest,
        tracks: &[Track],
        info: &SegmentInfo,
    ) -> Result<()> {
        self.save_cancellable(index, pcm, tracks, info, &AtomicBool::new(false))
    }

    fn save_cancellable(
        &mut self,
        index: usize,
        pcm: Digest,
        tracks: &[Track],
        info: &SegmentInfo,
        stop: &AtomicBool,
    ) -> Result<()> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()?;
        if index != self.complete || self.attempt > MAX_ATTEMPTS {
            return Err(INVALID.into());
        }
        let data = self
            .identity
            .encode_cancellable(index, pcm, tracks, info, stop)?;
        let bytes = self
            .bytes
            .checked_add(data.len() as u64)
            .filter(|v| *v <= MAX_TOTAL)
            .ok_or(INVALID)?;
        let pending = self.path.join(pending_name(index, self.attempt));
        let final_path = self.path.join(segment_name(index));
        if state(&pending) != State::Missing || state(&final_path) != State::Missing {
            return Err(INVALID.into());
        }
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        // From the first durable write onward finish the existing atomic
        // transaction, including in-memory counters, before reporting Stop.
        // This leaves either the prior prefix or one complete new segment.
        bundle::create(&pending, &data)?;
        if read(&pending, MAX_BLOCK as u64)? != data {
            return Err(INVALID.into());
        }
        self.guard.check()?;
        publication::sync_dir(&self.path)?;
        publication::move_new(&pending, &final_path)?;
        publication::sync_dir(&self.path)?;
        self.guard.check()?;
        if read(&final_path, MAX_BLOCK as u64)? != data {
            return Err(INVALID.into());
        }
        self.complete += 1;
        self.bytes = bytes;
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(())
    }
}

/// Verify the saved target without executing that target's worker.
/// The caller already owns the queue and current-attempt leases.
pub(super) fn cpu_resume_target(
    job: &Job,
    attempt: u32,
    source: &mut audio::SourceReader<impl Read + Seek>,
    stop: &AtomicBool,
) -> Result<(&'static str, usize)> {
    if stop.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    let path = job.path.join(DIR);
    let guard = Directory::acquire(&path)?;
    let bytes = read(&path.join(MANIFEST), 4096)?;
    for target in ["portable", "avx2-no-fma"] {
        let expected = Identity::for_inspection(
            job.hash,
            job.spec.input,
            source.frames(),
            source.rate(),
            Some(source.rate()),
            target,
        )?;
        if bytes != expected.manifest() {
            continue;
        }
        let mut store = Store::open_cancellable(job, attempt, true, expected, stop)?;
        store.validate_all(source, stop)?;
        guard.check()?;
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        return Ok((target, store.completed()));
    }
    Err(INVALID.into())
}

pub(super) fn cpu_cache_absent(job: &Job) -> bool {
    state(&job.path.join(DIR)) == State::Missing
}

pub(super) fn inspect(root: &Path, id: &str, n: u32) -> Result<()> {
    let queue = Queue::open(root)?;
    if queue.engine != EngineKind::Dettato {
        return Err(INVALID.into());
    }
    let _lock = queue.lock()?;
    let job = queue.job(id)?;
    let _current = job.current(n)?;
    if state(&job.path.join(DIR)) == State::Missing {
        queue.check()?;
        job.check()?;
        println!("status=checkpoint-absent\nwrites=none\nactivation=none");
        return Ok(());
    }
    let input = job.verified_input()?;
    let stop = AtomicBool::new(false);
    let mut source = audio::SourceReader::open_reader(input, job.spec.bytes, &stop)?;
    let identity = identity(&job, &source)?;
    // Inspect the current attempt's preserved pending file as historical.
    // This path never writes, even at the 64-attempt limit.
    let mut store = Store::open_cancellable(&job, n + 1, true, identity, &stop)?;
    store.validate_all(&mut source, &stop)?;
    queue.check()?;
    job.check()?;
    println!(
        "status=checkpoint-verified\nsegments.completed={}\nsegments.total={}\ncache.bytes={}\nwrites=none\nactivation=none",
        store.completed(),
        store.total(),
        store.bytes()
    );
    Ok(())
}

fn identity(job: &Job, source: &audio::SourceReader<impl Read + Seek>) -> Result<Identity> {
    Identity::new(
        job.hash,
        job.spec.input,
        source.frames(),
        source.rate(),
        Some(source.rate()),
    )
}

pub(super) fn run(
    root: &Path,
    id: &str,
    n: u32,
    model: &Path,
    checkpoint: Option<bool>,
) -> Result<()> {
    checked_path(model)?;
    let phase = run_verified_context_with_runtime(
        root,
        id,
        n,
        EngineKind::Dettato,
        |job, input, stop, runtime| {
            let work = || -> Result<Analysis> {
                let mut source = audio::SourceReader::open_reader(input, job.spec.bytes, stop)?;
                let rate = source.rate();
                let samples = source.frames();
                // Refuse stale/incompatible resume identities, invalid
                // inventories and impossible fresh requests before loading
                // any weights. This reads no saved PCM context or payload:
                // the engine still validates each prefix block exactly once
                // before reuse, in source order, with no new work on failure.
                let mut cache = match checkpoint {
                    Some(true) => Some(Store::open_cancellable(
                        job,
                        n,
                        true,
                        identity(job, &source)?,
                        stop,
                    )?),
                    Some(false) => {
                        Store::admit(job, n, false, stop)?;
                        None
                    }
                    None => None,
                };
                // Verified pinned weights are mandatory even when all segments
                // were restored. Failure never selects Basic Pitch instead.
                let engine = match Engine::open(model, stop) {
                    Ok(engine) => engine,
                    Err(error) if error == CANCELLED => return Err(error),
                    Err(_) => {
                        println!("model-error=unavailable");
                        return Ok(Analysis::Failed);
                    }
                };
                if checkpoint == Some(false) {
                    // A model failure leaves a new checkpoint request absent.
                    // Admission is repeated to refuse a directory appearing
                    // during loading; no existing generation is replaced.
                    cache = Some(Store::open_cancellable(
                        job,
                        n,
                        false,
                        identity(job, &source)?,
                        stop,
                    )?);
                }
                if let Some(store) = &cache {
                    store.check()?;
                    println!(
                        "checkpoint.mode={};segments.available={}",
                        if checkpoint == Some(true) {
                            "resume"
                        } else {
                            "new"
                        },
                        store.completed()
                    );
                }
                let mut restored = false;
                let mut result = engine.run_ranges_cached(
                    samples,
                    rate,
                    Some(rate),
                    stop,
                    |range| source.read_range(range, stop),
                    |p| {
                        use std::io::Write;
                        match p.stage {
                            Stage::ChunkRestored => restored = true,
                            Stage::ChunkComplete => {
                                // Called by the actual graph only after context
                                // validation and any durable checkpoint save.
                                runtime.segment(p.segment, p.total, restored);
                                println!(
                                    "stage=segment;done={};total={};source={}",
                                    p.segment,
                                    p.total,
                                    if restored { "restored" } else { "computed" }
                                );
                                restored = false;
                            }
                            stage => {
                                println!("stage={stage:?};segment={};total={}", p.segment, p.total)
                            }
                        }
                        let _ = std::io::stdout().flush();
                    },
                    cache.as_mut().map(|s| s as &mut dyn Segments),
                )?;
                if let Some(warning) = result.drum_warning {
                    println!("warning={warning}");
                }
                if let Some(Options::Dettato(options)) = job.spec.options {
                    // JOB-1/2/3 preserve the native result they historically used.
                    // JOB-4 explicitly chooses the legacy worker's final filter,
                    // independently of model thresholds and saved segment bytes.
                    let keep = pianino_recognition::quiet_tail::keep(
                        result.song.notes.iter().map(|n| n.note.start),
                        &mut source,
                        stop,
                        options.suppress_quiet_tail,
                    )?;
                    let before = result.song.notes.len();
                    let mut mask = keep.into_iter();
                    result.song.notes.retain(|_| mask.next().unwrap_or(false));
                    println!("quiet-tail.removed={}", before - result.song.notes.len());
                }
                let Some(midi) = result.song.midi_cancellable(stop)? else {
                    return Ok(Analysis::Empty { samples });
                };
                let notes = result.song.notes.len();
                // Keep the full SMF1, including port and drum tracks. The
                // existing queue result verifier checks the exact MIDI bytes.
                if pianino_midi::parse(&midi.transcription).map(|song| song.notes.len())
                    != Ok(notes)
                {
                    return Err(BAD.into());
                }
                Ok(Analysis::Dettato {
                    samples,
                    notes,
                    output: midi,
                })
            };
            let result = if let Some(Options::Dettato(options)) = job.spec.options {
                dettato::with_cpu_limit(options.threads, work)
            } else {
                work()
            };
            match result {
                Ok(result) => result,
                Err(error) if error == CANCELLED => Analysis::Cancelled,
                Err(_) => {
                    if checkpoint.is_some() {
                        println!("checkpoint-error=refused;next=explicit-fresh-run");
                    }
                    Analysis::Failed
                }
            }
        },
    )?;
    println!(
        "job={id}\nattempt={n}\nstatus={}\nengine=dettato-native\nactivation=none",
        phase.text()
    );
    Ok(())
}
