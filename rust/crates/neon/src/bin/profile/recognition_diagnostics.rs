//! Explicit, bounded inspection of native recognition metadata only.
//! Never opens audio, MIDI, checkpoints, models, logs or serialized paths.
//! Recorded phases do not prove a live worker or a valid musical result.
use super::*;
use std::{collections::BTreeMap, fmt::Write as _};

const MAX_METADATA: usize = 16 * 1024 * 1024;
const MAX_ROOT_ENTRIES: usize = 4096;
const MAX_ATTEMPT_ENTRIES: usize = 32;
const PHASES: [Phase; 10] = [
    Phase::Incomplete,
    Phase::Queued,
    Phase::Running,
    Phase::CancelPending,
    Phase::Ready,
    Phase::NoNotes,
    Phase::Failed,
    Phase::Cancelled,
    Phase::Interrupted,
    Phase::TimedOut,
];

#[derive(Default)]
struct Capture {
    // The bounded local binding includes metadata identities, never exported.
    binding: Vec<u8>,
    read_bytes: usize,
    pending: usize,
    jobs: usize,
    incomplete_jobs: usize,
    attempts: usize,
    current: usize,
    phases: [usize; 10],
    current_phases: [usize; 10],
    missing_inputs: usize,
    changed_input_sizes: usize,
    missing_results: usize,
    changed_result_sizes: usize,
    pending_audio: usize,
    unknown_root_entries: usize,
}

impl Capture {
    fn bind(&mut self, value: &[u8]) {
        self.binding.extend((value.len() as u64).to_le_bytes());
        self.binding.extend(sha256(value));
    }

    fn metadata(&mut self, path: &Path) -> Result<Option<Vec<u8>>> {
        match state(path) {
            State::Missing => {
                self.bind(&[0]);
                Ok(None)
            }
            State::File(size) if size <= 4096 => {
                self.read_bytes = self.read_bytes.checked_add(size as usize).ok_or(BAD)?;
                if self.read_bytes > MAX_METADATA {
                    return Err("Метаданные очереди превышают 16 МиБ; отчёт не урезан.".into());
                }
                let bytes = read(path, 4096)?;
                self.bind(&[1]);
                self.bind(&sha256(&bytes));
                Ok(Some(bytes))
            }
            _ => Err(BAD.into()),
        }
    }

    fn pending(&mut self, path: &Path) -> Result<bool> {
        let present = self.metadata(path)?.is_some();
        self.pending += usize::from(present);
        Ok(present)
    }

    fn file_shape(&mut self, path: &Path, expected: u64, input: bool) -> Result<()> {
        // Size and absence are useful facts, not an integrity verification.
        // This never opens the payload or follows a link to it.
        let (missing, changed) = match state(path) {
            State::Missing => {
                self.bind(&[0]);
                (1, 0)
            }
            State::File(size) => {
                self.bind(&[1]);
                self.bind(&size.to_le_bytes());
                (0, usize::from(size != expected))
            }
            _ => return Err(BAD.into()),
        };
        if input {
            self.missing_inputs += missing;
            self.changed_input_sizes += changed;
        } else {
            self.missing_results += missing;
            self.changed_result_sizes += changed;
        }
        Ok(())
    }

    fn entries(&mut self, path: &Path, limit: usize) -> Result<Vec<OsString>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(path).map_err(|_| BAD)? {
            if names.len() == limit {
                return Err("Превышен предел записей диагностики; отчёт не урезан.".into());
            }
            names.push(entry.map_err(|_| BAD)?.file_name());
        }
        names.sort();
        self.bind(&(names.len() as u64).to_le_bytes());
        for name in &names {
            self.bind(name.as_encoded_bytes());
        }
        Ok(names)
    }

    fn marker(&mut self, attempt: &Attempt, phase: &str) -> Result<bool> {
        let Some(bytes) = self.metadata(&attempt.path.join(format!("{phase}.manifest")))? else {
            return Ok(false);
        };
        if bytes != marker(attempt.job, attempt.n, phase) {
            return Err(BAD.into());
        }
        Ok(true)
    }

    fn attempt(&mut self, attempt: &Attempt) -> Result<Phase> {
        attempt.guard.check()?;
        let entries = self.entries(&attempt.path, MAX_ATTEMPT_ENTRIES)?;
        let queued = self.marker(attempt, "queued")?;
        let started = self.marker(attempt, "started")?;
        let cancelled = self.marker(attempt, "cancel")?;
        let mut pending = BTreeMap::new();
        for phase in ["queued", "started", "cancel", "outcome", "recovered"] {
            pending.insert(
                phase,
                self.pending(&attempt.path.join(format!("{phase}.manifest.pending")))?,
            );
        }
        let mut outcome = None;
        for name in ["outcome.manifest", "recovered.manifest"] {
            if let Some(bytes) = self.metadata(&attempt.path.join(name))? {
                if outcome.is_some() {
                    return Err(BAD.into());
                }
                let value = Outcome::decode(&bytes, attempt.job, attempt.n, attempt.engine)?;
                if name == "recovered.manifest"
                    && !matches!(value.phase, Phase::Interrupted | Phase::Cancelled)
                {
                    return Err(BAD.into());
                }
                outcome = Some(value);
            }
        }
        // Same recorded transition rules as the queue. In particular, an
        // absent terminal marker does not turn a started attempt into success.
        let phase = if !queued {
            if entries
                .iter()
                .any(|name| name != "transition.lock" && name != "queued.manifest.pending")
            {
                return Err(BAD.into());
            }
            Phase::Incomplete
        } else if let Some(value) = outcome {
            if !started && !matches!(value.phase, Phase::Cancelled | Phase::Interrupted)
                || (cancelled || pending["cancel"]) && value.phase != Phase::Cancelled
            {
                return Err(BAD.into());
            }
            if value.phase == Phase::Ready {
                self.file_shape(&attempt.path.join(TRANSCRIPTION), value.size, false)?;
                if let Some(studio) = value.studio
                    && studio.mode == payload::StudioMode::Projection
                {
                    self.file_shape(&attempt.path.join(STUDIO_MIDI), studio.size, false)?;
                }
            }
            value.phase
        } else if pending["recovered"] {
            Phase::Incomplete
        } else if cancelled || pending["cancel"] {
            Phase::CancelPending
        } else if started || pending["started"] || pending["outcome"] {
            Phase::Running
        } else {
            if [TRANSCRIPTION, STUDIO_MIDI]
                .iter()
                .any(|name| state(&attempt.path.join(name)) != State::Missing)
            {
                return Err(BAD.into());
            }
            Phase::Queued
        };
        attempt.guard.check()?;
        Ok(phase)
    }

    fn summary(&self, engine: EngineKind) -> String {
        let mut text = format!(
            "PIANINO-NATIVE-RECOGNITION-DIAGNOSTICS-1\norigin=native-recognition-queue\nstatus=recorded-summary-only\nengine={}\nstartup=manual\nlive-worker=not-observed\nreadiness=not-authorized\ninput-integrity=not-inspected\nresult-integrity=not-inspected\ncheckpoint-integrity=not-inspected\nprivate-identifiers=excluded\npayloads=excluded\n",
            engine.name()
        );
        for (key, value) in [
            ("jobs", self.jobs),
            ("jobs.preparation-incomplete", self.incomplete_jobs),
            ("attempts", self.attempts),
            ("current-attempts", self.current),
            ("pending-publications", self.pending),
            ("unpublished-audio-stages", self.pending_audio),
            ("inputs.missing", self.missing_inputs),
            ("inputs.size-mismatch", self.changed_input_sizes),
            ("results.missing", self.missing_results),
            ("results.size-mismatch", self.changed_result_sizes),
            ("unknown-root-entries-excluded", self.unknown_root_entries),
        ] {
            writeln!(text, "{key}={value}").unwrap();
        }
        for (index, phase) in PHASES.into_iter().enumerate() {
            writeln!(text, "recorded.{}={}", phase.text(), self.phases[index]).unwrap();
            writeln!(
                text,
                "current.{}={}",
                phase.text(),
                self.current_phases[index]
            )
            .unwrap();
        }
        text.push_str("writes=none\nnetwork=none\nactivation=none\n");
        text
    }
}

fn capture(root: &Path) -> Result<recognition_status::Inspection> {
    let queue = Queue::open(root)?;
    let mut capture = Capture::default();
    capture.bind(b"pianino-native-recognition-diagnostic-binding-v1");
    capture.metadata(&root.join("recognition-queue.manifest"))?;
    for name in capture.entries(root, MAX_ROOT_ENTRIES)? {
        if let Some(name) = name.to_str()
            && ["jobs", "queue.lock", "recognition-queue.manifest"].contains(&name)
        {
            continue;
        }
        if name
            .to_str()
            .is_some_and(|name| name.starts_with(".pending-audio-"))
        {
            if state(&root.join(&name)) != State::Directory {
                return Err(BAD.into());
            }
            capture.pending_audio += 1;
        } else {
            capture.unknown_root_entries += 1;
        }
    }
    let ids = queue.ids()?;
    capture.jobs = ids.len();
    for id in ids {
        capture.bind(id.as_bytes());
        let path = root.join("jobs").join(&id);
        let guard = Directory::acquire(&path)?;
        let Some(bytes) = capture.metadata(&path.join("job.manifest"))? else {
            capture.pending(&path.join("job.manifest.pending"))?;
            capture.incomplete_jobs += 1;
            guard.check()?;
            continue;
        };
        let job = queue.job(&id)?;
        if bytes != job.spec.encode() {
            return Err(BAD.into());
        }
        capture.pending(&path.join("job.manifest.pending"))?;
        capture.file_shape(&path.join("input.wav"), job.spec.bytes, true)?;
        if let Some(source) = &job.spec.source {
            let name = source
                .compressed
                .map_or("source.wav", |format| format.codec.filename());
            capture.file_shape(&path.join(name), source.bytes, true)?;
        }
        let total = job.generations()?;
        capture.bind(&total.to_le_bytes());
        if total == 0 {
            capture.incomplete_jobs += 1;
        }
        for n in 1..=total {
            let attempt = Attempt::open(&job, n)?;
            let phase = capture.attempt(&attempt)?;
            if n < total && !phase.retryable() {
                return Err(BAD.into());
            }
            let index = PHASES
                .iter()
                .position(|candidate| *candidate == phase)
                .ok_or(BAD)?;
            capture.phases[index] += 1;
            capture.attempts += 1;
            if n == total {
                capture.current_phases[index] += 1;
                capture.current += 1;
            }
        }
        job.check()?;
        guard.check()?;
    }
    queue.check()?;
    Ok(recognition_status::Inspection {
        text: capture.summary(queue.engine),
        binding: sha256(&capture.binding).to_vec(),
    })
}

pub(super) fn inspect(root: &Path) -> Result<recognition_status::Inspection> {
    let before = capture(root)?;
    let after = capture(root)?;
    if before.binding != after.binding || before.text != after.text {
        return Err("Состояние очереди изменилось. Повторите просмотр диагностики.".into());
    }
    Ok(after)
}

#[cfg(test)]
#[path = "recognition_diagnostics_tests.rs"]
mod tests;
