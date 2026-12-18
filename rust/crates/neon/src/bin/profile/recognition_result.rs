//! Export a confirmed native result without adopting the queue's live paths.
//! Only the exact MIDI, path-free job specification and result receipt
//! are included. A detached export verifies provenance metadata and MIDI,
//! not the source audio itself (which is intentionally not attached).
use super::*;

const MARKER: &str = "recognition-result.manifest";
const MIDI: &str = "transcription.mid";
const STUDIO: &str = "studio-results";
const MAX_STUDIO_COPIES: u32 = 4096;

fn verified_files(output: &Path, receipt: &[u8], marked: bool) -> Result<Outcome> {
    let guard = Directory::acquire(output)?;
    let spec_bytes = read(&output.join("job.manifest"), 4096)?;
    let mut lines = std::str::from_utf8(&spec_bytes).map_err(|_| BAD)?.lines();
    if lines.next() != Some("PIANINO-RECOGNITION-JOB-1") {
        return Err(BAD.into());
    }
    let id = field(&mut lines, "id=")?;
    id_ok(id)?;
    let spec = Spec::decode(&spec_bytes, id)?;
    let mut lines = std::str::from_utf8(receipt).map_err(|_| BAD)?.lines();
    if lines.next() != Some("PIANINO-RECOGNITION-OUTCOME-1") {
        return Err(BAD.into());
    }
    let hash = sha256(&spec_bytes);
    if revision_check::hash(field(&mut lines, "job.sha256=")?)? != hash {
        return Err(BAD.into());
    }
    let n = number(field(&mut lines, "attempt=")?, MAX_ATTEMPTS as u64)? as u32;
    let result = Outcome::decode(receipt, hash, n, spec.engine)?;
    let midi = read(&output.join(MIDI), MAX_MIDI)?;
    if n == 0
        || result.phase != Phase::Ready
        || midi.len() as u64 != result.size
        || sha256(&midi) != result.result
        || pianino_midi::parse(&midi).map(|s| s.notes.len() as u64) != Ok(result.notes)
    {
        return Err(BAD.into());
    }
    let mut inventory = super::super::destination::Files::default();
    inventory.record("job.manifest", &spec_bytes)?;
    inventory.record(MIDI, &midi)?;
    if marked {
        inventory.record(MARKER, receipt)?;
    }
    inventory.confirm_with(&guard, None, None)?;
    Ok(result)
}

pub(super) fn export(root: &Path, id: &str, n: u32, expected: &str, output: &Path) -> Result<()> {
    first_start::isolated(output)?;
    first_start::outside_lab(root, output)?;
    if state(output) != State::Missing {
        return Err("Для экспорта результата нужен новый каталог.".into());
    }
    let queue = Queue::open(root)?;
    let _lock = queue.lock()?;
    let job = queue.job(id)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    let result = attempt.ready()?;
    if revision_check::hash(expected)? != result.result {
        return Err("Выбранный результат изменился; повторите проверку.".into());
    }
    let receipt = publish(&queue, &job, &attempt, n, &result, output, false)?;
    println!(
        "status=exported\nreceipt.sha256={}\nresult.sha256={}\ninput-audio=excluded\nactivation=none",
        hex(&sha256(&receipt)),
        hex(&result.result)
    );
    Ok(())
}

// An opening owns an immutable detached image, never the queue's live result
// path. A retry reuses only the exact fully verified publication; a partial,
// altered or foreign directory is retained and refused rather than replaced.
fn publish(
    queue: &Queue,
    job: &Job,
    attempt: &Attempt,
    n: u32,
    result: &Outcome,
    output: &Path,
    reuse: bool,
) -> Result<Vec<u8>> {
    job.input()?;
    let midi = read(&attempt.path.join(MIDI), MAX_MIDI)?;
    if sha256(&midi) != result.result {
        return Err(BAD.into());
    }
    let receipt = result.encode(job.hash, n);
    if reuse && state(output) != State::Missing {
        if read(&output.join(MARKER), 4096)? != receipt
            || read(&output.join("job.manifest"), 4096)? != job.spec.encode()
            || verified_files(output, &receipt, true)? != *result
        {
            return Err(BAD.into());
        }
        queue.check()?;
        job.input()?;
        if attempt.ready()? != *result {
            return Err(BAD.into());
        }
        return Ok(receipt);
    }
    let parent = Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let guard = Directory::acquire(output)?;
    bundle::create(&output.join(MIDI), &midi)?;
    bundle::create(&output.join("job.manifest"), &job.spec.encode())?;
    if verified_files(output, &receipt, false)? != *result {
        return Err(BAD.into());
    }
    queue.check()?;
    job.input()?;
    if attempt.ready()? != *result {
        return Err(BAD.into());
    }
    parent.check()?;
    publication::ready(&guard, output, MARKER, &receipt)?;
    verified_files(output, &receipt, true)?;
    Ok(receipt)
}

pub(super) fn stage(root: &Path, id: &str, n: u32, expected: &str) -> Result<()> {
    let queue = Queue::open(root)?;
    let _lock = queue.lock()?;
    let job = queue.job(id)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    let result = attempt.ready()?;
    if revision_check::hash(expected)? != result.result {
        return Err("Выбранный результат изменился; повторите проверку.".into());
    }
    job.input()?;
    let parent = root.join(STUDIO);
    if state(&parent) == State::Missing {
        fs::create_dir(&parent).map_err(|_| BAD)?;
    }
    let guard = Directory::acquire(&parent)?;
    let output = parent.join(format!("{id}-{n}-{expected}"));
    let receipt = publish(&queue, &job, &attempt, n, &result, &output, true)?;
    // Each explicit Open owns a new editable source. Its real MIDI path is
    // safe for recent/session reopening, and Save cannot adopt or replace a
    // previously edited .pianino. The immutable publication above is reused.
    let projects = root.join("studio-projects");
    if state(&projects) == State::Missing {
        fs::create_dir(&projects).map_err(|_| BAD)?;
    }
    let projects_guard = Directory::acquire(&projects)?;
    let sessions = projects.join(format!("{id}-{n}-{expected}"));
    if state(&sessions) == State::Missing {
        fs::create_dir(&sessions).map_err(|_| BAD)?;
    }
    let sessions_guard = Directory::acquire(&sessions)?;
    let midi = read(&output.join(MIDI), MAX_MIDI)?;
    if sha256(&midi) != result.result {
        return Err(BAD.into());
    }
    let mut copy = None;
    for number in 1..=MAX_STUDIO_COPIES {
        let working = sessions.join(format!("open-{number:08}"));
        match fs::create_dir(&working) {
            Ok(()) => {
                let working_guard = Directory::acquire(&working)?;
                bundle::create(&working.join(MIDI), &midi)?;
                let mut inventory = super::super::destination::Files::default();
                inventory.record(MIDI, &midi)?;
                inventory.confirm_with(&working_guard, None, None)?;
                copy = Some(number);
                break;
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(BAD.into()),
        }
    }
    let copy =
        copy.ok_or("Достигнут предел рабочих копий результата. Экспортируйте MIDI отдельно.")?;
    sessions_guard.check()?;
    projects_guard.check()?;
    guard.check()?;
    queue.check()?;
    if attempt.ready()? != result {
        return Err(BAD.into());
    }
    println!(
        "status=studio-result-ready\njob={id}\nattempt={n}\nresult.sha256={expected}\nreceipt.sha256={}\ninput-audio=excluded\nproject-copy={copy}\nactivation=none",
        hex(&sha256(&receipt))
    );
    Ok(())
}

pub(super) fn check(output: &Path, expected: &str) -> Result<()> {
    checked_path(output)?;
    let receipt = read(&output.join(MARKER), 4096)?;
    if sha256(&receipt) != revision_check::hash(expected)? {
        return Err(BAD.into());
    }
    let result = verified_files(output, &receipt, true)?;
    println!(
        "status=verified-export\nnotes={}\nresult.sha256={}\nsource-audio=not-attached\nwrites=none",
        result.notes,
        hex(&result.result)
    );
    Ok(())
}
