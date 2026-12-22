//! Export a confirmed native result without adopting the queue's live paths.
//! Exact full/projection MIDI, a path-free job specification and result receipt
//! are included. A detached export verifies provenance metadata and both MIDI,
//! not the source audio itself (which is intentionally not attached).
use super::*;

const MARKER: &str = "recognition-result.manifest";
const MIDI: &str = TRANSCRIPTION;
const STUDIO: &str = "studio-results";
const MAX_STUDIO_COPIES: u32 = 4096;

fn verified_files(output: &Path, receipt: &[u8], marked: bool) -> Result<Outcome> {
    Ok(verified_image(output, receipt, marked)?.1)
}

fn verified_image(
    output: &Path,
    receipt: &[u8],
    marked: bool,
) -> Result<(Spec, Outcome, ResultFiles, u32)> {
    let guard = Directory::acquire(output)?;
    let spec_bytes = read(&output.join("job.manifest"), 4096)?;
    let mut lines = std::str::from_utf8(&spec_bytes).map_err(|_| BAD)?.lines();
    // The canonical decoder below owns the version allowlist, including
    // selected WAV (V2) and decoded-source (V3) provenance. Do not narrow
    // detached results to whole-WAV jobs before that validation runs.
    lines.next().ok_or(BAD)?;
    let id = field(&mut lines, "id=")?;
    id_ok(id)?;
    let spec = Spec::decode(&spec_bytes, id)?;
    let mut lines = std::str::from_utf8(receipt).map_err(|_| BAD)?.lines();
    if !matches!(
        lines.next(),
        Some("PIANINO-RECOGNITION-OUTCOME-1" | "PIANINO-RECOGNITION-OUTCOME-2")
    ) {
        return Err(BAD.into());
    }
    let hash = sha256(&spec_bytes);
    if revision_check::hash(field(&mut lines, "job.sha256=")?)? != hash {
        return Err(BAD.into());
    }
    let n = number(field(&mut lines, "attempt=")?, MAX_ATTEMPTS as u64)? as u32;
    let result = Outcome::decode(receipt, hash, n, spec.engine)?;
    if n == 0 || result.phase != Phase::Ready {
        return Err(BAD.into());
    }
    let files = ResultFiles::read(&result, output)?;
    let mut inventory = super::super::destination::Files::default();
    inventory.record("job.manifest", &spec_bytes)?;
    inventory.record(MIDI, &files.transcription)?;
    if let Some(projection) = &files.projection {
        inventory.record(STUDIO_MIDI, projection)?;
    }
    if marked {
        inventory.record(MARKER, receipt)?;
    }
    inventory.confirm_with(&guard, None, None)?;
    Ok((spec, result, files, n))
}

pub(super) fn binding(output: &Path, expected: &str) -> Result<DiagnosticResultBinding> {
    checked_path(output)?;
    let receipt = read(&output.join(MARKER), 4096)?;
    if sha256(&receipt) != revision_check::hash(expected)? {
        return Err(BAD.into());
    }
    let (spec, result, files, attempt) = verified_image(output, &receipt, true)?;
    let (source_bytes, source_sha256) = spec
        .source
        .as_ref()
        .map_or((spec.bytes, spec.input), |source| {
            (source.bytes, source.hash)
        });
    Ok(DiagnosticResultBinding {
        job_id: spec.id,
        attempt,
        engine: spec.engine.name(),
        input_sha256: spec.input,
        input_bytes: spec.bytes,
        source_sha256,
        source_bytes,
        midi: files.transcription,
        midi_sha256: result.result,
        receipt,
    })
}

pub(super) fn export(
    root: &Path,
    id: &str,
    n: u32,
    expected: &str,
    output: &Path,
    expected_outcome: Option<&str>,
) -> Result<()> {
    first_start::isolated(output)?;
    first_start::outside_lab(root, output)?;
    if state(output) != State::Missing {
        return Err("Для экспорта результата нужен новый каталог.".into());
    }
    let queue = Queue::open(root)?;
    // A completed attempt is immutable. Its transition lease and exact source
    // readback are sufficient; another job may own the heavy-worker lease.
    let job = queue.job(id)?;
    check_options_receipt(&job, expected_outcome)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    let result = attempt.ready()?;
    result.check_selected(job.hash, n, expected, expected_outcome)?;
    let receipt = publish(&queue, &job, &attempt, n, &result, output, false)?;
    println!(
        "status=exported\nreceipt.sha256={}\nresult.sha256={}\ninput-audio=excluded\nactivation=none",
        hex(&sha256(&receipt)),
        hex(&result.result)
    );
    Ok(())
}

/// Explicit, separately bound WAV request. Never select studio.mid for this
/// operation, even when the ready result contains a piano projection.
pub(super) struct ArchiveWavRequest<'a> {
    pub(super) root: &'a Path,
    pub(super) id: &'a str,
    pub(super) attempt: u32,
    pub(super) expected: &'a str,
    pub(super) outcome: &'a str,
    pub(super) output: &'a Path,
    pub(super) tone: pianino_preview::Tone,
}

impl ArchiveWavRequest<'_> {
    fn receipt(&self) -> String {
        let tone = match self.tone {
            pianino_preview::Tone::Classic => "classic",
            pianino_preview::Tone::Expressive => "expressive",
        };
        format!(
            "status=exported-wav\njob={}\nattempt={}\nresult.sha256={}\nreceipt.sha256={}\ntone={tone}\nrender=full-midi\nencoding=pcm16-stereo-44100\ninput-audio=excluded\nactivation=none\n",
            self.id, self.attempt, self.expected, self.outcome
        )
    }
}

pub(super) fn render_wav(
    request: &ArchiveWavRequest<'_>,
    bank: &pianino_preview::bank::Bank,
    stop: &AtomicBool,
) -> Result<pianino_preview::archive::ArchiveExport> {
    if stop.load(Ordering::Acquire) {
        return Err(pianino_preview::wav::CANCELLED.into());
    }
    let output = checked_path(request.output)?;
    first_start::isolated(&output)?;
    first_start::outside_lab(request.root, &output)?;
    if state(&output) != State::Missing {
        return Err("Для WAV нужен новый файл, не существующий каталог или запись.".into());
    }
    let parent = Directory::acquire(output.parent().ok_or(BAD)?)?;
    let queue = Queue::open(request.root)?;
    let job = queue.job(request.id)?;
    if job.spec.engine != EngineKind::Dettato {
        return Err("Полный инструментальный WAV доступен для результата Dettato.".into());
    }
    let attempt = job.current(request.attempt)?;
    let _transition = attempt.lock()?;
    let result = attempt.ready()?;
    result.check_selected(
        job.hash,
        request.attempt,
        request.expected,
        Some(request.outcome),
    )?;
    job.verify_input()?;
    let files = ResultFiles::read(&result, &attempt.path)?;
    let song = pianino_midi::parse(&files.transcription).map_err(|_| BAD)?;
    if song.notes.len() as u64 != result.notes {
        return Err(BAD.into());
    }
    queue.check()?;
    job.check()?;
    if attempt.ready()? != result {
        return Err(BAD.into());
    }
    parent.check()?;
    // Keep both directory and attempt leases alive while rendering. The
    // renderer owns the captured, hash-verified full MIDI, not a mutable path.
    pianino_preview::archive::export_headroom(&song, bank, request.tone, &output, stop)
}

fn authorize_wav(mut input: impl std::io::Read) -> Result<()> {
    let mut start = [0u8];
    if input.read_exact(&mut start).is_err() || start != *b"S" {
        return Err(pianino_preview::wav::CANCELLED.into());
    }
    Ok(())
}

fn cancel_wav_on_input(mut input: impl std::io::Read, stop: &AtomicBool) {
    let mut byte = [0u8];
    // Any subsequent input, EOF or read failure revokes authorization.
    // No bytes from this pipe are interpreted as filenames or commands.
    loop {
        match input.read(&mut byte) {
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            _ => break,
        }
    }
    stop.store(true, Ordering::Release);
}

pub(super) fn export_wav(
    request: ArchiveWavRequest<'_>,
    cooperative: bool,
    verified: bool,
) -> Result<()> {
    // The monitor exists only in the explicitly supervised companion command.
    // It is intentionally process-lifetime: successful publication must not
    // block waiting for EOF from the still-open parent's writer.
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    if cooperative {
        authorize_wav(std::io::stdin())?;
        let observed = std::sync::Arc::clone(&stop);
        std::thread::Builder::new()
            .name("archive-wav-cancel-input".into())
            .spawn(move || cancel_wav_on_input(std::io::stdin(), &observed))
            .map_err(|_| "Не удалось начать контроль отмены WAV.")?;
    }
    // The installed companion uses the same verified bundled piano bank.
    // Do not search the working directory or accept an arbitrary bank path.
    const STOCK_BANK: &str = "32935e764759bd96e85131883f61376fcb4e6964cfe8bd72d6b8d1cc51cacdb6";
    let path = std::env::current_exe()
        .map_err(|_| BAD)?
        .with_file_name("bank.bin");
    let bytes = read(&path, 28_681_288)?;
    if hex(&sha256(&bytes)) != STOCK_BANK {
        return Err("Штатный звуковой банк рядом со Студией изменён.".into());
    }
    let bank = pianino_preview::bank::Bank::decode(&bytes)?;
    drop(bytes);
    let report = render_wav(&request, &bank, &stop)?;
    print!("{}", request.receipt());
    if verified {
        println!("{}readback=verified-before-publication", report.pcm.lines());
    }
    Ok(())
}

/// Read-only check of a previously retained PCM receipt, not inference.
pub(super) fn check_wav(path: &Path, receipt: &str) -> Result<()> {
    let path = checked_path(path)?;
    let expected = pianino_preview::wav::ArchivePcm::parse_lines(receipt)?;
    let cancel = AtomicBool::new(false);
    let actual = verify::with_stable_file(
        &probe(path, "archive-wav-readback"),
        expected.bytes(),
        |file, bytes| {
            if bytes != expected.bytes() {
                return Err("Размер сохранённого WAV изменился.");
            }
            pianino_preview::wav::inspect_archive(file, expected.frames, &cancel)
                .map_err(|_| "PCM сохранённого WAV не подтверждён.")
        },
    )?;
    if actual != expected {
        return Err("SHA-256 или PCM сохранённого WAV изменились.".into());
    }
    print!("status=verified-wav\n{}writes=none\n", actual.lines());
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
    job.verify_input()?;
    let files = ResultFiles::read(result, &attempt.path)?;
    let receipt = result.encode(job.hash, n);
    if reuse && state(output) != State::Missing {
        if read(&output.join(MARKER), 4096)? != receipt
            || read(&output.join("job.manifest"), 4096)? != job.spec.encode()
            || verified_files(output, &receipt, true)? != *result
        {
            return Err(BAD.into());
        }
        queue.check()?;
        job.verify_input()?;
        if attempt.ready()? != *result {
            return Err(BAD.into());
        }
        return Ok(receipt);
    }
    let parent = Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let guard = Directory::acquire(output)?;
    bundle::create(&output.join(MIDI), &files.transcription)?;
    if let Some(projection) = &files.projection {
        bundle::create(&output.join(STUDIO_MIDI), projection)?;
    }
    bundle::create(&output.join("job.manifest"), &job.spec.encode())?;
    if verified_files(output, &receipt, false)? != *result {
        return Err(BAD.into());
    }
    queue.check()?;
    job.verify_input()?;
    if attempt.ready()? != *result {
        return Err(BAD.into());
    }
    parent.check()?;
    publication::ready(&guard, output, MARKER, &receipt)?;
    verified_files(output, &receipt, true)?;
    Ok(receipt)
}

pub(super) fn stage(
    root: &Path,
    id: &str,
    n: u32,
    expected: &str,
    expected_outcome: Option<&str>,
) -> Result<()> {
    let queue = Queue::open(root)?;
    // Publish a new owned result copy without excluding another job's worker.
    // The selected completed attempt still holds its own transition lease.
    let job = queue.job(id)?;
    check_options_receipt(&job, expected_outcome)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    let result = attempt.ready()?;
    result.check_selected(job.hash, n, expected, expected_outcome)?;
    let source_files = ResultFiles::read(&result, &attempt.path)?;
    // Refuse drums-only/legacy multiport before creating any publication or
    // working copy. Export remains independently available for the full MIDI.
    source_files.selected()?;
    drop(source_files);
    job.verify_input()?;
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
    let files = ResultFiles::read(&result, &output)?;
    let (selected_name, selected_bytes) = files.selected()?;
    let mut copy = None;
    for number in 1..=MAX_STUDIO_COPIES {
        let working = sessions.join(format!("open-{number:08}"));
        match fs::create_dir(&working) {
            Ok(()) => {
                let working_guard = Directory::acquire(&working)?;
                if result.studio.is_some() || job.spec.options.is_some() {
                    // A V2 working copy is self-contained: the original and
                    // its receipt remain beside the selected editable source.
                    bundle::create(&working.join(MIDI), &files.transcription)?;
                    if let Some(projection) = &files.projection {
                        bundle::create(&working.join(STUDIO_MIDI), projection)?;
                    }
                    bundle::create(&working.join("job.manifest"), &job.spec.encode())?;
                    verified_files(&working, &receipt, false)?;
                    publication::ready(&working_guard, &working, MARKER, &receipt)?;
                    verified_files(&working, &receipt, true)?;
                } else {
                    bundle::create(&working.join(selected_name), selected_bytes)?;
                    let mut inventory = super::super::destination::Files::default();
                    inventory.record(selected_name, selected_bytes)?;
                    inventory.confirm_with(&working_guard, None, None)?;
                }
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
    let mut response = format!(
        "status=studio-result-ready\njob={id}\nattempt={n}\nresult.sha256={expected}\nreceipt.sha256={}\ninput-audio=excluded\nproject-copy={copy}\n",
        hex(&sha256(&receipt))
    );
    if expected_outcome.is_some() {
        response.push_str(&format!(
            "studio.file={selected_name}\nstudio.sha256={}\n",
            hex(&files.studio.result)
        ));
    }
    println!("{response}activation=none");
    Ok(())
}

fn check_options_receipt(job: &Job, receipt: Option<&str>) -> Result<()> {
    if job.spec.options.is_some() && receipt.is_none() {
        return Err("Проверьте квитанцию результата с закреплёнными параметрами.".into());
    }
    Ok(())
}

/// Audition publishes only the verified immutable image. It never creates an
/// editable project, changes the selected attempt or starts another inference.
pub(super) fn stage_audition(
    root: &Path,
    id: &str,
    n: u32,
    expected: &str,
    expected_outcome: Option<&str>,
) -> Result<()> {
    let queue = Queue::open(root)?;
    let job = queue.job(id)?;
    check_options_receipt(&job, expected_outcome)?;
    let attempt = job.current(n)?;
    let _transition = attempt.lock()?;
    let result = attempt.ready()?;
    result.check_selected(job.hash, n, expected, expected_outcome)?;
    let files = ResultFiles::read(&result, &attempt.path)?;
    let (filename, midi) = files.projection.as_ref().map_or(
        (TRANSCRIPTION, files.transcription.as_slice()),
        |projection| (STUDIO_MIDI, projection.as_slice()),
    );
    // A legacy multiport result may be exportable but not playable here.
    // Reject before publication; the full export is still independently valid.
    let song = pianino_midi::parse(midi).map_err(
        |_| "Для этого полного MIDI нет воспроизводимой проекции. Сохраните полный MIDI.",
    )?;
    if song.notes.iter().any(|note| note.port != 0) {
        return Err(
            "Для этого полного MIDI нет воспроизводимой проекции. Сохраните полный MIDI.".into(),
        );
    }
    let selected = sha256(midi);
    let parent = root.join("recognition-auditions");
    if state(&parent) == State::Missing {
        fs::create_dir(&parent).map_err(|_| BAD)?;
    }
    let guard = Directory::acquire(&parent)?;
    let output = parent.join(format!("{id}-{n}-{expected}"));
    let receipt = publish(&queue, &job, &attempt, n, &result, &output, true)?;
    guard.check()?;
    println!(
        "status=audition-result-ready\njob={id}\nattempt={n}\nresult.sha256={expected}\nreceipt.sha256={}\naudition.file={filename}\naudition.sha256={}\ninput-audio=excluded\nactivation=none",
        hex(&sha256(&receipt)),
        hex(&selected)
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

#[cfg(test)]
mod wav_control_tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn recognition_wav_control_requires_start_and_treats_eof_as_cancel() {
        for input in [b"".as_slice(), b"C", b"\0", b"s"] {
            assert_eq!(
                authorize_wav(Cursor::new(input)).unwrap_err(),
                pianino_preview::wav::CANCELLED
            );
        }
        let mut input = Cursor::new(b"S");
        authorize_wav(&mut input).unwrap();
        let stop = AtomicBool::new(false);
        cancel_wav_on_input(&mut input, &stop);
        assert!(stop.load(Ordering::Acquire));
        let stop = AtomicBool::new(false);
        cancel_wav_on_input(Cursor::new(b"X"), &stop);
        assert!(stop.load(Ordering::Acquire));
    }
}
