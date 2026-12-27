//! Confirmed local export of typed diagnostics. Sources are explicit.
//! Raw legacy logs, documents, credentials, browser data, WAV/MIDI and
//! model/worker inputs are never selected implicitly.
use super::{
    destination, first_start, hex, preparation_status, probe, publication, recognition_queue,
    revision_check, storage,
};
use crate::{State, bundle, checked_path, diagnostics, state, verify};
use pianino_midi::project_file::sha256;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::Path,
};

const BAD: &str = "Диагностический отчёт неполон, изменён или недоступен.";
const MARKER: &str = "diagnostics.manifest";
const ARCHIVE: &str = "diagnostics.zip";
const MAX_FILES: usize = 4096;
const MAX_ARCHIVE: u64 = diagnostics::MAX_EXPORT as u64 + 4096;
type Result<T> = std::result::Result<T, String>;
type Files = BTreeMap<String, Vec<u8>>;

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "diagnostic-source"),
        limit,
    )?)
}

fn queue(profile: &Path) -> String {
    let music = profile.join("Music");
    let file = music.join("queue.pnq");
    let pending = state(&music.join("queue.pnq.writing"));
    let mut text = String::from("origin=native-queue\n");
    writeln!(text, "pending={}", pending != State::Missing).unwrap();
    if state(&file) == State::Missing {
        text.push_str("status=missing\n");
    } else if let Ok(bytes) = read(&file, 500_000)
        && let Some(queue) = crate::queue::Queue::decode(&bytes)
    {
        let repeat = match queue.repeat {
            crate::queue::Repeat::Off => "off",
            crate::queue::Repeat::One => "one",
            crate::queue::Repeat::All => "all",
        };
        writeln!(
            text,
            "status=valid\nitems={}\nselected={}\nrepeat={repeat}\nshuffle={}",
            queue.items.len(),
            queue.current.is_some(),
            queue.shuffle
        )
        .unwrap();
    } else {
        text.push_str("status=needs-review\n");
    }
    // Recognition roots are chosen separately from this music profile.
    // Report the implemented capability without discovering private inputs
    // or claiming to have inspected another queue or a live worker.
    text.push_str(
        "playback-active=not-observed\nrecognition-queue=available-explicit-root\nrecognition-queue-state=not-inspected\nrecognition-inputs=excluded\n",
    );
    text
}

fn journal_part(name: &str) -> Option<(String, usize)> {
    let value = name.strip_prefix("session-")?.strip_suffix(".pndiag")?;
    let parts: Vec<_> = value.split('-').collect();
    if !matches!(parts.len(), 3 | 4)
        || !parts.iter().take(3).zip([32, 8, 2]).all(|(part, len)| {
            part.len() == len
                && part
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
    {
        return None;
    }
    let segment = if parts.len() == 4 {
        let suffix = parts[3].strip_prefix('s')?;
        if suffix.len() != 2
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return None;
        }
        let index = usize::from(u8::from_str_radix(suffix, 16).ok()?);
        if index == 0 || index >= diagnostics::MAX_SEGMENTS {
            return None;
        }
        index
    } else {
        0
    };
    Some((parts[..3].join("-"), segment))
}

#[cfg(test)]
fn journal_name(name: &str) -> bool {
    journal_part(name).is_some()
}

fn runtime(profile: &Path) -> Result<String> {
    let directory = profile.join("Diagnostics/runtime");
    let mut text = String::from("PIANINO-RUNTIME-DIAGNOSTICS-1\n");
    if state(&directory) == State::Missing {
        text.push_str("status=missing\n");
        text.push_str(&p09(profile)?);
        return Ok(text);
    }
    let guard = destination::Directory::acquire(&directory)?;
    let mut names = BTreeMap::<String, Vec<(usize, std::path::PathBuf)>>::new();
    let mut resources = BTreeMap::<String, std::path::PathBuf>::new();
    let mut failures = BTreeMap::<String, std::path::PathBuf>::new();
    let mut skipped = 0usize;
    for (scanned, entry) in fs::read_dir(&directory).map_err(|_| BAD)?.enumerate() {
        if scanned >= MAX_FILES {
            return Err("Слишком много журналов; сохранённые журналы не урезаны.".into());
        }
        let entry = entry.map_err(|_| BAD)?;
        let name = entry.file_name();
        if let Some((identity, part)) = name.to_str().and_then(journal_part) {
            names
                .entry(identity)
                .or_default()
                .push((part, entry.path()));
        } else if let Some((identity, 0)) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".pnresource"))
            .and_then(|stem| journal_part(&format!("{stem}.pndiag")))
        {
            resources.insert(identity, entry.path());
        } else if let Some((identity, 0)) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".pnfault"))
            .and_then(|stem| journal_part(&format!("{stem}.pndiag")))
        {
            failures.insert(identity, entry.path());
        } else {
            skipped += 1;
        }
    }
    let mut seen = BTreeSet::new();
    let mut included = 0usize;
    let mut duplicate = 0usize;
    let mut incomplete = 0usize;
    let mut unavailable = 0usize;
    let mut records = 0usize;
    for (identity, mut parts) in names {
        parts.sort_unstable_by_key(|(part, _)| *part);
        if parts.len() > diagnostics::MAX_SEGMENTS
            || parts
                .iter()
                .enumerate()
                .any(|(index, (part, _))| index != *part)
        {
            unavailable += 1;
            continue;
        }
        guard.check()?;
        let limit = if parts.len() == 1 {
            diagnostics::MAX_EXPORT as u64
        } else {
            diagnostics::MAX_RAW_BYTES
        };
        let files = parts
            .iter()
            .map(|(_, path)| read(path, limit))
            .collect::<Result<Vec<_>>>();
        let Ok(files) = files else {
            unavailable += 1;
            continue;
        };
        // Dedupe an exact whole chain, never individual segments. Comments
        // use a different extension and cannot enter this read path.
        let digest = if files.len() == 1 {
            sha256(&files[0])
        } else {
            let hashes = files
                .iter()
                .flat_map(|bytes| sha256(bytes))
                .collect::<Vec<_>>();
            sha256(&hashes)
        };
        if !seen.insert(digest) {
            duplicate += 1;
            continue;
        }
        let segments = files.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let Ok(log) = diagnostics::decode_segments(&segments) else {
            unavailable += 1;
            continue;
        };
        // Only the exact sidecar paired to this already verified chain is
        // opened; the reader binds its header and events to these bytes.
        let resource = match resources.remove(&identity) {
            None => "resource.status=not-recorded\n".into(),
            Some(path) => read(&path, diagnostics::resources::LIMIT)
                .ok()
                .and_then(|bytes| diagnostics::resources::report(&bytes, &segments).ok())
                .unwrap_or_else(|| "resource.status=needs-review\nraw-resource=excluded\n".into()),
        };
        let failure = match failures.remove(&identity) {
            None => String::new(),
            Some(path) => read(&path, diagnostics::faults::LIMIT)
                .ok()
                .and_then(|bytes| diagnostics::faults::report(&bytes, &segments).ok())
                .map(|summary| summary.text)
                .unwrap_or_else(|| "failure.status=needs-review\nraw-failure=excluded\n".into()),
        };
        if text
            .len()
            .saturating_add(log.text.len())
            .saturating_add(resource.len())
            .saturating_add(failure.len())
            > diagnostics::MAX_EXPORT - 8192
        {
            return Err(
                "Все выбранные журналы не помещаются; исходники сохранены, экспорт не урезан."
                    .into(),
            );
        }
        included += 1;
        incomplete += usize::from(log.incomplete);
        records += log.records;
        writeln!(text, "journal={included}").unwrap();
        text.push_str(&log.text);
        text.push_str(&resource);
        text.push_str(&failure);
    }
    guard.check()?;
    writeln!(text, "resource.unmatched={}", resources.len()).unwrap();
    if !failures.is_empty() {
        writeln!(text, "failure.unmatched={}", failures.len()).unwrap();
    }
    writeln!(text,
        "journals={included}\nrecords={records}\nduplicate={duplicate}\nincomplete={incomplete}\nunavailable={unavailable}\nunknown-excluded={skipped}\nactive-or-interrupted=not-distinguished-without-live-process\nraw-legacy-logs=excluded"
    ).unwrap();
    text.push_str(&p09(profile)?);
    Ok(text)
}

fn p09(profile: &Path) -> Result<String> {
    use pianino_neon::acapella::receipt;
    let directory = profile.join("Music/P09");
    let mut text = String::from("PIANINO-P09-DIAGNOSTICS-1\n");
    if state(&directory) == State::Missing {
        text.push_str("status=missing\n");
        return Ok(text);
    }
    let guard = destination::Directory::acquire(&directory)?;
    writeln!(
        text,
        "unfinished-write-present={}",
        state(&directory.join("last-performance.writing")) != State::Missing
    )
    .unwrap();
    let path = directory.join(receipt::FILE_NAME);
    if state(&path) == State::Missing {
        text.push_str("status=missing\n");
    } else if let Ok(bytes) = read(&path, receipt::LIMIT as u64)
        && let Ok(summary) = receipt::diagnostic_summary(&bytes)
    {
        text.push_str("status=valid-typed\n");
        text.push_str(&summary);
    } else {
        // A checksum does not make unknown fields or arbitrary text safe.
        // Preserve the source and report its state without copying bytes.
        text.push_str("status=needs-review\nraw-receipt=excluded\n");
    }
    guard.check()?;
    Ok(text)
}

fn legacy_log_status(profile: &Path) -> String {
    // Only metadata from fixed roots; no filenames or raw contents.
    let mut count = 0usize;
    let mut bytes = 0u64;
    let mut unavailable = 0usize;
    for relative in ["logs", "Diagnostics/logs"] {
        let root = profile.join(relative);
        if state(&root) == State::Missing {
            continue;
        }
        let Ok(guard) = destination::Directory::acquire(&root) else {
            unavailable += 1;
            continue;
        };
        let Ok(entries) = fs::read_dir(root) else {
            unavailable += 1;
            continue;
        };
        for item in entries.take(MAX_FILES + 1) {
            if count + unavailable >= MAX_FILES {
                unavailable += 1;
                break;
            }
            let Ok(item) = item else {
                unavailable += 1;
                continue;
            };
            match state(&item.path()) {
                State::File(size) => {
                    count += 1;
                    bytes = bytes.saturating_add(size);
                }
                _ => unavailable += 1,
            }
        }
        if guard.check().is_err() {
            unavailable += 1;
        }
    }
    format!(
        "legacy-log-files={count}\nlegacy-log-logical-bytes={bytes}\nlegacy-log-unavailable={unavailable}\nlegacy-log-contents=excluded-untyped\n"
    )
}

fn sections(selection: &str) -> Result<BTreeSet<&str>> {
    let mut result = BTreeSet::new();
    for name in selection.split(',') {
        if !matches!(
            name,
            "system" | "queue" | "runtime" | "p09" | "storage" | "attempts" | "recognition"
        ) || !result.insert(name)
        {
            return Err(
                "Выберите system,queue,runtime,p09,storage,attempts,recognition без повторов."
                    .into(),
            );
        }
    }
    Ok(result)
}

fn manifest(files: &Files) -> Vec<u8> {
    let mut report = String::from("PIANINO-DIAGNOSTIC-REPORT-1\n");
    report.push_str("scope=redacted-local-only\nprivate-attachments=excluded\nnetwork=none\n");
    for (name, bytes) in files {
        if name != "report.txt" {
            writeln!(
                report,
                "file={name};{};{}",
                bytes.len(),
                hex(&sha256(bytes))
            )
            .unwrap();
        }
    }
    report.into_bytes()
}

struct Plan {
    files: Files,
    archive: Vec<u8>,
    confirmation: [u8; 32],
}

impl Plan {
    #[cfg(test)]
    fn build(profile: &Path, selection: &str, attempt: Option<&Path>) -> Result<Self> {
        Self::build_selected(profile, selection, attempt, None)
    }

    fn build_selected(
        profile: &Path,
        selection: &str,
        attempt: Option<&Path>,
        recognition: Option<&Path>,
    ) -> Result<Self> {
        checked_path(profile)?;
        let root = destination::Directory::acquire(profile)?;
        let selected = sections(selection)?;
        if selected.contains("attempts") != attempt.is_some() {
            return Err(
                "Для attempts нужен отдельно указанный каталог попытки; иначе укажите -.".into(),
            );
        }
        if selected.contains("recognition") != recognition.is_some() {
            return Err("Для recognition нужен отдельно выбранный корень нативной очереди; иначе укажите -.".into());
        }
        let mut files = Files::new();
        let mut recognition_binding = None;
        for name in selected {
            let data = match name {
                "system" => {
                    let mut text = diagnostics::environment();
                    text.push_str("device-identifiers=excluded\ndpi=see-runtime-journal\n");
                    text.push_str(
                        "audio-loopback=windows-only-manual\naudio-loopback-state=not-observed\nrecordings=excluded\n",
                    );
                    text.push_str(&legacy_log_status(profile));
                    text
                }
                "queue" => queue(profile),
                "runtime" => runtime(profile)?,
                "p09" => p09(profile)?,
                "storage" => storage::report_text(profile, "native")?,
                "attempts" => preparation_status::diagnostic_summary(attempt.ok_or(BAD)?)?,
                "recognition" => {
                    let inspected = recognition_queue::diagnostic_summary(recognition.ok_or(BAD)?)?;
                    recognition_binding = Some(inspected.binding);
                    inspected.text
                }
                _ => unreachable!(),
            };
            files.insert(format!("{name}.txt"), data.into_bytes());
        }
        files.insert("report.txt".into(), manifest(&files));
        let archive = bundle::zip::write_diagnostics(&files)?;
        if bundle::zip::read_diagnostics(&archive)? != files {
            return Err(BAD.into());
        }
        // The confirmation is local and binds the actual selected profile
        // and attempt paths. Path-derived bytes are NOT in the exported ZIP.
        let mut frame = b"pianino-diagnostics-confirm-v1\0".to_vec();
        for path in std::iter::once(profile).chain(attempt).chain(recognition) {
            let canonical = super::comparable(super::directory_identity(path)?);
            let path = canonical.to_str().ok_or(BAD)?.as_bytes();
            frame.extend_from_slice(&(path.len() as u64).to_le_bytes());
            frame.extend_from_slice(path);
        }
        frame.extend_from_slice(&sha256(&archive));
        if let Some(binding) = recognition_binding {
            frame.extend_from_slice(b"native-recognition\0");
            frame.extend_from_slice(&binding);
        }
        root.check()?;
        Ok(Self {
            files,
            archive,
            confirmation: sha256(&frame),
        })
    }

    fn print(&self) {
        println!("PIANINO-DIAGNOSTIC-PLAN-1");
        for (name, bytes) in &self.files {
            println!("include={name};bytes={}", bytes.len());
        }
        println!("exclude=raw-logs,cookies,tokens,keys,urls,user-text,recordings,songs,models");
        println!("archive.bytes={}", self.archive.len());
        println!("plan.sha256={}", hex(&self.confirmation));
        println!("writes=none\nnetwork=none");
    }
}

pub(super) fn plan(
    profile: &Path,
    selection: &str,
    attempt: Option<&Path>,
    recognition: Option<&Path>,
) -> Result<()> {
    Plan::build_selected(profile, selection, attempt, recognition)?.print();
    Ok(())
}

fn receipt(archive: &[u8]) -> Vec<u8> {
    format!(
        "PIANINO-DIAGNOSTIC-EXPORT-1\narchive.bytes={}\narchive.sha256={}\nnetwork=none\n",
        archive.len(),
        hex(&sha256(archive))
    )
    .into_bytes()
}

fn verify_archive(output: &Path, marked: bool, expected: Option<&[u8]>) -> Result<Vec<u8>> {
    let dir = destination::Directory::acquire(output)?;
    let archive = read(&output.join(ARCHIVE), MAX_ARCHIVE)?;
    let files = bundle::zip::read_diagnostics(&archive)?;
    if files.len() < 2
        || files.get("report.txt") != Some(&manifest(&files))
        || bundle::zip::write_diagnostics(&files)? != archive
    {
        return Err(BAD.into());
    }
    let bytes = receipt(&archive);
    if expected.is_some_and(|expected| expected != bytes) {
        return Err(BAD.into());
    }
    let mut inventory = destination::Files::default();
    inventory.record(ARCHIVE, &archive)?;
    if marked {
        inventory.record(MARKER, &bytes)?;
    }
    inventory.confirm_with(&dir, None, None)?;
    Ok(bytes)
}

pub(super) fn export(
    profile: &Path,
    selection: &str,
    attempt: Option<&Path>,
    recognition: Option<&Path>,
    expected: &str,
    output: &Path,
) -> Result<()> {
    first_start::isolated(output)?;
    first_start::outside_lab(profile, output)?;
    if let Some(path) = attempt {
        first_start::outside_lab(path, output)?;
    }
    if let Some(path) = recognition {
        first_start::outside_lab(path, output)?;
    }
    if state(output) != State::Missing {
        return Err("Для отчёта нужен новый отдельный каталог.".into());
    }
    let source = destination::Directory::acquire(profile)?;
    let planned = Plan::build_selected(profile, selection, attempt, recognition)?;
    if planned.confirmation != revision_check::hash(expected)? {
        return Err("Состав отчёта изменился. Повторите просмотр.".into());
    }
    let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let dir = destination::Directory::acquire(output)?;
    bundle::create(&output.join(ARCHIVE), &planned.archive)?;
    let marker = receipt(&planned.archive);
    verify_archive(output, false, Some(&marker))?;
    if Plan::build_selected(profile, selection, attempt, recognition)?.confirmation
        != planned.confirmation
    {
        return Err("Источники отчёта изменились. Готовность не опубликована.".into());
    }
    source.check()?;
    parent.check()?;
    publication::ready(&dir, output, MARKER, &marker)?;
    verify_archive(output, true, Some(&marker))?;
    println!("Отчёт SHA-256: {}", hex(&sha256(&marker)));
    println!("Отчёт сохранён локально; отправки не было.");
    Ok(())
}

pub(super) fn check(output: &Path, expected: &str) -> Result<()> {
    checked_path(output)?;
    let marker = read(&output.join(MARKER), 4096)?;
    if sha256(&marker) != revision_check::hash(expected)? {
        return Err(BAD.into());
    }
    verify_archive(output, true, Some(&marker))?;
    println!("Диагностический архив проверен без записи.");
    Ok(())
}

#[cfg(test)]
#[path = "diagnostic_recognition_tests.rs"]
mod recognition_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_neon::acapella::{
        performance::StartTiming,
        profile::Mode,
        receipt::{EndReason, FILE_NAME, Receipt},
        scheduler::TimingStats,
    };
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "pn-p09-export-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            fs::create_dir_all(root.join("Music/P09")).unwrap();
            Self(root)
        }

        fn receipt_path(&self) -> PathBuf {
            self.0.join("Music/P09").join(FILE_NAME)
        }

        fn write_valid_receipt(&self) -> Vec<u8> {
            Receipt {
                mode: Mode::Automatic,
                monitor: true,
                offset_ms: -120,
                correction_ms: 11,
                reason: EndReason::Completed,
                frame: 44_100,
                duration: 44_100,
                audio: Some(pianino_output::State::Stopped),
                audio_faults: Some(pianino_neon::acapella::audio::fault::Faults::default()),
                audio_cleanup: Some(true),
                input_cleanup: Some(true),
                cleanup_confirmed: true,
                cleanup_failures: 0,
                start: StartTiming {
                    voice_ms: Some(7),
                    interaction_down_ms: Some(1007),
                    cleaned_ms: Some(5000),
                    ..StartTiming::default()
                },
                // A backward seek can deliver more edges than the plan
                // contains. These are bounded numeric observations, too.
                timing: Some(TimingStats {
                    total: 2,
                    processed: 2,
                    delivered: 4,
                    skipped: 2,
                    restored: 1,
                    max_due_lag_frames: 441,
                    deadline_failed: false,
                }),
            }
            .save(&self.0.join("Music/P09"))
            .unwrap();
            fs::read(self.receipt_path()).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn rehash(body: &str) -> Vec<u8> {
        format!("{body}sha256={}\n", hex(&sha256(body.as_bytes()))).into_bytes()
    }

    fn file_text<'a>(files: &'a Files, name: &str) -> &'a str {
        std::str::from_utf8(files.get(name).unwrap()).unwrap()
    }

    #[test]
    fn p09_selector_and_runtime_export_typed_receipt_without_changing_sources() {
        let fixture = Fixture::new();
        let original = fixture.write_valid_receipt();
        let directory = fixture.0.join("Music/P09");
        let private = b"fixture-private-song-and-device-identity";
        let unfinished = directory.join("last-performance.writing");
        let attachment = directory.join("private-song.wav");
        fs::write(&unfinished, private).unwrap();
        fs::write(&attachment, private).unwrap();

        let p09_plan = Plan::build(&fixture.0, "p09", None).unwrap();
        let files = bundle::zip::read_diagnostics(&p09_plan.archive).unwrap();
        assert_eq!(files, p09_plan.files);
        assert_eq!(
            files.keys().map(String::as_str).collect::<Vec<_>>(),
            ["p09.txt", "report.txt"]
        );
        assert!(bundle::zip::read(&p09_plan.archive).is_err());
        let summary = file_text(&files, "p09.txt");
        for expected in [
            "PIANINO-P09-DIAGNOSTICS-1\n",
            "unfinished-write-present=true\n",
            "status=valid-typed\nP09-RECEIPT-2\n",
            "finalization=Confirmed\n",
            "reason=Completed\n",
            "audio_cleanup=true\ninput_cleanup=true\n",
            "midi_total=2\nmidi_processed=2\nmidi_delivered=4\n",
            "physical_audio_verified=false\nphysical_game_verified=false\n",
        ] {
            assert!(summary.contains(expected), "missing {expected:?}");
        }
        assert!(file_text(&files, "report.txt").contains("file=p09.txt;"));

        // P09 is included even when the older runtime directory has never
        // been created. Also exercise its existing-directory branch.
        let missing_runtime = Plan::build(&fixture.0, "runtime", None).unwrap();
        assert!(file_text(&missing_runtime.files, "runtime.txt").ends_with(summary));
        let runtime_root = fixture.0.join("Diagnostics/runtime");
        fs::create_dir_all(&runtime_root).unwrap();
        let untyped = runtime_root.join("private-runtime.log");
        fs::write(&untyped, private).unwrap();
        let combined = Plan::build(&fixture.0, "p09,runtime", None).unwrap();
        let combined_files = bundle::zip::read_diagnostics(&combined.archive).unwrap();
        assert_eq!(combined_files, combined.files);
        assert_eq!(
            combined_files
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["p09.txt", "report.txt", "runtime.txt"]
        );
        assert_eq!(file_text(&combined_files, "p09.txt"), summary);
        assert!(file_text(&combined_files, "runtime.txt").ends_with(summary));
        assert!(file_text(&combined_files, "runtime.txt").contains("unknown-excluded=1\n"));
        for bytes in combined_files.values() {
            let text = std::str::from_utf8(bytes).unwrap();
            assert!(!text.contains(std::str::from_utf8(private).unwrap()));
            assert!(!text.contains("private-song.wav"));
            assert!(!text.contains("private-runtime.log"));
            assert!(!text.contains(fixture.0.to_str().unwrap()));
        }
        assert_eq!(fs::read(fixture.receipt_path()).unwrap(), original);
        assert_eq!(fs::read(unfinished).unwrap(), private);
        assert_eq!(fs::read(attachment).unwrap(), private);
        assert_eq!(fs::read(untyped).unwrap(), private);
    }

    #[test]
    fn p09_export_excludes_malformed_and_checksum_valid_private_fields_without_deleting_them() {
        let fixture = Fixture::new();
        let original = fixture.write_valid_receipt();
        let body = std::str::from_utf8(&original)
            .unwrap()
            .rsplit_once("sha256=")
            .unwrap()
            .0;
        let private = "fixture-private-path-and-token";
        let extended = rehash(&format!("{body}private_path={private}\n"));
        let extended_text = std::str::from_utf8(&extended).unwrap();
        let (extended_body, hash) = extended_text.rsplit_once("sha256=").unwrap();
        assert_eq!(hash.trim_end(), hex(&sha256(extended_body.as_bytes())));
        for source in [format!("untyped {private}").into_bytes(), extended] {
            fs::write(fixture.receipt_path(), &source).unwrap();
            let plan = Plan::build(&fixture.0, "p09,runtime", None).unwrap();
            let files = bundle::zip::read_diagnostics(&plan.archive).unwrap();
            let expected = "PIANINO-P09-DIAGNOSTICS-1\nunfinished-write-present=false\nstatus=needs-review\nraw-receipt=excluded\n";
            assert_eq!(file_text(&files, "p09.txt"), expected);
            assert!(file_text(&files, "runtime.txt").ends_with(expected));
            for bytes in files.values() {
                let text = std::str::from_utf8(bytes).unwrap();
                assert!(!text.contains(private));
                assert!(!text.contains("private_path="));
                assert!(!text.contains("P09-RECEIPT-"));
                assert!(!text.contains("mode=Automatic"));
            }
            assert_eq!(fs::read(fixture.receipt_path()).unwrap(), source);
        }
    }

    #[test]
    fn p09_export_normalizes_legacy_receipt_without_inventing_finalization_or_rewriting_it() {
        let fixture = Fixture::new();
        let original = fixture.write_valid_receipt();
        let body = std::str::from_utf8(&original)
            .unwrap()
            .rsplit_once("sha256=")
            .unwrap()
            .0;
        let mut legacy = String::from("P09-RECEIPT-1\n");
        for line in body.lines().skip(1) {
            if ![
                "revision=",
                "finalization=",
                "audio=",
                "audio_faults=",
                "audio_fault_codes=",
                "audio_cleanup=",
                "input_cleanup=",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix))
            {
                writeln!(legacy, "{line}").unwrap();
            }
        }
        let source = rehash(&legacy);
        fs::write(fixture.receipt_path(), &source).unwrap();
        let plan = Plan::build(&fixture.0, "p09,runtime", None).unwrap();
        let files = bundle::zip::read_diagnostics(&plan.archive).unwrap();
        let summary = file_text(&files, "p09.txt");
        assert!(summary.contains("status=valid-typed\nP09-RECEIPT-2\n"));
        assert!(summary.contains("revision=0\nfinalization=LegacyUnobserved\n"));
        assert!(
            summary
                .contains("audio=unobserved\naudio_faults=unobserved\naudio_fault_codes=unobserved\naudio_cleanup=unobserved\ninput_cleanup=unobserved\n")
        );
        assert!(!summary.contains("finalization=Confirmed"));
        assert!(file_text(&files, "runtime.txt").ends_with(summary));
        assert_eq!(fs::read(fixture.receipt_path()).unwrap(), source);
        assert!(
            fs::read_to_string(fixture.receipt_path())
                .unwrap()
                .starts_with("P09-RECEIPT-1\n")
        );
    }

    #[test]
    fn diagnostic_zip_domain_is_separate_from_library_and_cannot_contain_private_files() {
        let files = BTreeMap::from([
            ("report.txt".into(), b"report".to_vec()),
            ("queue.txt".into(), b"queue".to_vec()),
        ]);
        let archive = bundle::zip::write_diagnostics(&files).unwrap();
        assert_eq!(bundle::zip::read_diagnostics(&archive).unwrap(), files);
        assert!(bundle::zip::read(&archive).is_err());
        let mut forbidden = files;
        forbidden.insert("capture.wav".into(), b"private".to_vec());
        assert!(bundle::zip::write_diagnostics(&forbidden).is_err());
    }

    #[test]
    fn document_failure_report_preserves_typed_reason_and_rejects_arbitrary_sidecar_text() {
        use diagnostics::faults::{Fault, Operation, Reason};
        let fixture = Fixture::new();
        let directory = fixture.0.join("Diagnostics/runtime");
        let mut logger = diagnostics::Logger::start(directory.clone()).unwrap();
        assert!(logger.record_failure(Fault {
            operation: Operation::Recovery,
            reason: Reason::SourceVerification,
        }));
        assert!(logger.finish(diagnostics::Kind::Closed, diagnostics::Snapshot::default()));
        let sidecar = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|ext| ext == "pnfault"))
            .unwrap();
        let source = fs::read(&sidecar).unwrap();
        let private = b"PRIVATE-FILE-COLLECTION-EXCEPTION";
        fs::write(directory.join("private-error.txt"), private).unwrap();
        let plan = Plan::build(&fixture.0, "runtime", None).unwrap();
        let exported = bundle::zip::read_diagnostics(&plan.archive).unwrap();
        let text = file_text(&exported, "runtime.txt");
        assert!(text.contains("operation=document-recovery;reason=source-verification-failed"));
        assert!(!text.contains("PRIVATE"));
        assert_eq!(fs::read(&sidecar).unwrap(), source);
        fs::write(&sidecar, private).unwrap();
        let refused = Plan::build(&fixture.0, "runtime", None).unwrap();
        let exported = bundle::zip::read_diagnostics(&refused.archive).unwrap();
        let text = file_text(&exported, "runtime.txt");
        assert!(text.contains("failure.status=needs-review\nraw-failure=excluded"));
        assert!(!text.contains("source-verification-failed") && !text.contains("PRIVATE"));
        assert_eq!(fs::read(sidecar).unwrap(), private);
    }

    #[test]
    fn maximum_legal_rotated_journal_fits_complete_diagnostic_zip_without_private_text() {
        let fixture = Fixture::new();
        let directory = fixture.0.join("Diagnostics/runtime");
        let count = diagnostics::maximum_rotation_test_artifact(&directory).unwrap();
        assert!(count > 340_000);
        let inventory = || {
            let mut values = fs::read_dir(&directory)
                .unwrap()
                .map(|entry| {
                    let path = entry.unwrap().path();
                    (
                        path.file_name().unwrap().to_owned(),
                        sha256(&fs::read(path).unwrap()),
                    )
                })
                .collect::<Vec<_>>();
            values.sort_unstable();
            values
        };
        let before = inventory();
        let proposed = Plan::build(&fixture.0, "system,queue,runtime,p09,storage", None).unwrap();
        assert!(proposed.archive.len() as u64 <= MAX_ARCHIVE);
        let files = bundle::zip::read_diagnostics(&proposed.archive).unwrap();
        let text = std::str::from_utf8(&files["runtime.txt"]).unwrap();
        assert!(text.contains("event-record-format=typed-base64-v1"));
        let rows = text
            .lines()
            .filter(|line| line.starts_with('@'))
            .collect::<Vec<_>>();
        assert_eq!(rows.len() as u64, count);
        assert!(rows.iter().all(|line| line.len() == 77));
        assert!(text.contains(&format!("records={count};terminal=true;partial-tail=false")));
        assert!(text.contains("segments=8;continuation-partial=false"));
        assert!(text.contains("reported-failure=1;reported-pass=1"));
        assert!(!text.contains("PRIVATE-MAX-VOLUME-COMMENT"));
        assert_eq!(inventory(), before);
        // Only this synthetic CI fixture may expose its already-sanitized
        // runtime to the independent Python decoder.
        if let Some(directory) = std::env::var_os("PIANINO_COMPACT_PROOF_DIR") {
            let directory = std::path::PathBuf::from(directory);
            fs::create_dir_all(&directory).unwrap();
            let mut output = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(directory.join("runtime.txt"))
                .unwrap();
            std::io::Write::write_all(&mut output, text.as_bytes()).unwrap();
        }
    }

    #[test]
    fn rotated_runtime_export_groups_one_session_and_refuses_missing_middle() {
        let fixture = Fixture::new();
        let directory = fixture.0.join("Diagnostics/runtime");
        diagnostics::rotation_test_artifact(directory.clone()).unwrap();
        let text = runtime(&fixture.0).unwrap();
        assert!(text.contains("journals=1\nrecords=5"));
        assert!(text.contains("segments=3"));
        assert!(text.contains("reported-failure=1"));
        assert!(!text.contains("PRIVATE-ROTATION-COMMENT"));
        let middle = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .ends_with("-s01.pndiag")
            })
            .unwrap();
        fs::remove_file(middle).unwrap();
        let broken = runtime(&fixture.0).unwrap();
        assert!(broken.contains("journals=0\nrecords=0"));
        assert!(broken.contains("unavailable=1"));
        assert!(!broken.contains("PRIVATE-ROTATION-COMMENT"));
    }

    #[test]
    fn empty_invalid_and_duplicate_sections_are_refused() {
        for selection in [
            "",
            "runtime,runtime",
            "system,../logs",
            "cookies",
            "runtime,",
        ] {
            assert!(sections(selection).is_err());
        }
        assert!(sections("system,queue,runtime").is_ok());
        assert!(sections("p09").is_ok());
        assert!(sections("p09,p09").is_err());
        assert!(journal_name(
            "session-00000000000000000000000000000000-00000001-00.pndiag"
        ));
        assert!(!journal_name("password.pndiag"));
        let base = "session-00000000000000000000000000000000-00000001-00";
        assert_eq!(journal_part(&format!("{base}-s01.pndiag")).unwrap().1, 1);
        for bad in ["s00", "s08", "sff", "s1", "s01.pncomment"] {
            assert!(!journal_name(&format!("{base}-{bad}.pndiag")), "{bad}");
        }
    }
}
