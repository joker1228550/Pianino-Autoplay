//! One immutable, job-scoped Basic Pitch checkpoint generation. A new run
//! and an explicit resume are different commands. A corrupt/old cache is
//! preserved; the normal fresh run can ignore it without changing bytes.
use super::*;
use pianino_recognition::{
    Activations,
    checkpoint::{Identity, MAX_BLOCK, MAX_TOTAL, MAX_WINDOWS, Windows},
};
use std::collections::BTreeSet;

const DIR: &str = "basic-pitch-checkpoints";
const MANIFEST: &str = "basic-pitch-checkpoints.manifest";
const INVALID: &str = "Контрольные точки недоступны, изменены или несовместимы. Для пересчёта выберите обычный запуск.";

fn window_name(index: usize) -> String {
    format!("window-{index:06}.pchk")
}

fn pending_name(index: usize, attempt: u32) -> String {
    format!("window-{index:06}-attempt-{attempt:08}.pending")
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
    pub(super) fn open(job: &Job, attempt: u32, resume: bool, identity: Identity) -> Result<Self> {
        job.check()?;
        // The extra attempt number is reserved for read-only inspection of
        // pending files left by the final allowed attempt.
        if job.spec.engine != EngineKind::BasicPitch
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
        } else {
            if state(&path) != State::Missing {
                return Err("Контрольные точки уже существуют. Выберите явное продолжение или обычный запуск.".into());
            }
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
        store.scan()?;
        job.check()?;
        Ok(store)
    }

    fn check(&self) -> Result<()> {
        self.guard.check()?;
        if read(&self.path.join(MANIFEST), 4096)? != self.identity.manifest() {
            return Err(INVALID.into());
        }
        Ok(())
    }

    fn scan(&mut self) -> Result<()> {
        self.check()?;
        let mut complete = BTreeSet::new();
        let mut pending = BTreeSet::new();
        let mut bytes = 0u64;
        let mut count = 0usize;
        for entry in fs::read_dir(&self.path).map_err(|_| INVALID)? {
            count += 1;
            if count > MAX_WINDOWS + MAX_ATTEMPTS as usize + 1 {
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
            let rest = name.strip_prefix("window-").ok_or(INVALID)?;
            if let Some(index) = rest.strip_suffix(".pchk") {
                let i: usize = index.parse().map_err(|_| INVALID)?;
                if i >= self.identity.windows()
                    || name != window_name(i)
                    || size != self.identity.encoded_size(i)? as u64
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
                if i >= self.identity.windows()
                    || n == 0
                    || n >= self.attempt
                    || n > MAX_ATTEMPTS
                    || name != pending_name(i, n)
                    || size > self.identity.encoded_size(i)? as u64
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
        self.check()
    }

    pub(super) fn validate_all(&mut self, stop: &AtomicBool) -> Result<()> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()?;
        for index in 0..self.complete {
            if stop.load(Ordering::Acquire) {
                return Err(CANCELLED.into());
            }
            if self.read_cancellable(index, stop)?.is_none() {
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
        self.identity.windows()
    }

    pub(super) fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Windows for Store {
    fn reusable_prefix(&self) -> Option<usize> {
        Some(self.complete)
    }

    fn read(&mut self, index: usize) -> Result<Option<Activations>> {
        self.read_cancellable(index, &AtomicBool::new(false))
    }

    fn read_cancellable(&mut self, index: usize, stop: &AtomicBool) -> Result<Option<Activations>> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()?;
        if index >= self.identity.windows() {
            return Err(INVALID.into());
        }
        let path = self.path.join(window_name(index));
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
        let map = self.identity.decode_cancellable(index, &data, stop)?;
        self.check()?;
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        Ok(Some(map))
    }

    fn save(&mut self, index: usize, map: &Activations) -> Result<()> {
        self.save_cancellable(index, map, &AtomicBool::new(false))
    }

    fn save_cancellable(
        &mut self,
        index: usize,
        map: &Activations,
        stop: &AtomicBool,
    ) -> Result<()> {
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        self.check()?;
        if index != self.complete || self.attempt > MAX_ATTEMPTS {
            return Err(INVALID.into());
        }
        let data = self.identity.encode_cancellable(index, map, stop)?;
        let bytes = self
            .bytes
            .checked_add(data.len() as u64)
            .filter(|v| *v <= MAX_TOTAL)
            .ok_or(INVALID)?;
        let pending = self.path.join(pending_name(index, self.attempt));
        let final_path = self.path.join(window_name(index));
        if state(&pending) != State::Missing || state(&final_path) != State::Missing {
            return Err(INVALID.into());
        }
        if stop.load(Ordering::Acquire) {
            return Err(CANCELLED.into());
        }
        // Finish the existing atomic publication once its first durable
        // write begins. Stop leaves either the prior prefix or one complete
        // extra window, with matching counters, never a reusable partial.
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

pub(super) fn inspect(root: &Path, id: &str, n: u32) -> Result<()> {
    let queue = Queue::open(root)?;
    if queue.engine != EngineKind::BasicPitch {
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
    let mut input = job.verified_input()?;
    let stop = AtomicBool::new(false);
    let pcm = audio::read_compatible_wav_reader(&mut input, job.spec.bytes, &stop)?;
    let identity = Identity::new(job.hash, job.spec.input, &pcm, &stop)?;
    // Inspect the current attempt's preserved pending file as historical.
    // This path never writes, even at the 64-attempt limit.
    let mut store = Store::open(&job, n + 1, true, identity)?;
    store.validate_all(&stop)?;
    queue.check()?;
    job.check()?;
    println!(
        "status=checkpoint-verified\nwindows.completed={}\nwindows.total={}\ncache.bytes={}\nwrites=none\nactivation=none",
        store.completed(),
        store.total(),
        store.bytes()
    );
    Ok(())
}
