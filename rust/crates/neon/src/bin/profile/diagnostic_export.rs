//! Confirmed local export of typed diagnostics. Sources are explicit.
//! Raw legacy logs, documents, credentials, browser data, WAV/MIDI and
//! model/worker inputs are never selected implicitly.
use super::{
    destination, first_start, hex, preparation_status, probe, publication, revision_check, storage,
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
    text.push_str("playback-active=not-observed\nrecognition-queue=not-implemented\n");
    text
}

fn journal_name(name: &str) -> bool {
    let Some(value) = name
        .strip_prefix("session-")
        .and_then(|s| s.strip_suffix(".pndiag"))
    else {
        return false;
    };
    let parts: Vec<_> = value.split('-').collect();
    parts.len() == 3
        && parts.iter().zip([32, 8, 2]).all(|(part, len)| {
            part.len() == len
                && part
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
}

fn runtime(profile: &Path) -> Result<String> {
    let directory = profile.join("Diagnostics/runtime");
    let mut text = String::from("PIANINO-RUNTIME-DIAGNOSTICS-1\n");
    if state(&directory) == State::Missing {
        text.push_str("status=missing\n");
        return Ok(text);
    }
    let guard = destination::Directory::acquire(&directory)?;
    let mut names = Vec::new();
    let mut skipped = 0usize;
    for entry in fs::read_dir(&directory).map_err(|_| BAD)? {
        if names.len() + skipped >= MAX_FILES {
            return Err("Слишком много журналов; сохранённые журналы не урезаны.".into());
        }
        let entry = entry.map_err(|_| BAD)?;
        let name = entry.file_name();
        if name.to_str().is_some_and(journal_name) {
            names.push(entry.path());
        } else {
            skipped += 1;
        }
    }
    names.sort_unstable();
    let mut seen = BTreeSet::new();
    let mut included = 0usize;
    let mut duplicate = 0usize;
    let mut incomplete = 0usize;
    let mut unavailable = 0usize;
    let mut records = 0usize;
    for path in names {
        guard.check()?;
        let Ok(bytes) = read(&path, diagnostics::MAX_EXPORT as u64) else {
            unavailable += 1;
            continue;
        };
        let digest = sha256(&bytes);
        if !seen.insert(digest) {
            duplicate += 1;
            continue;
        }
        let Ok(log) = diagnostics::decode(&bytes) else {
            unavailable += 1;
            continue;
        };
        if text.len().saturating_add(log.text.len()) > diagnostics::MAX_EXPORT - 2048 {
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
    }
    guard.check()?;
    writeln!(text,
        "journals={included}\nrecords={records}\nduplicate={duplicate}\nincomplete={incomplete}\nunavailable={unavailable}\nunknown-excluded={skipped}\nactive-or-interrupted=not-distinguished-without-live-process\nraw-legacy-logs=excluded"
    ).unwrap();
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
            "system" | "queue" | "runtime" | "storage" | "attempts"
        ) || !result.insert(name)
        {
            return Err("Выберите system,queue,runtime,storage,attempts без повторов.".into());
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
    fn build(profile: &Path, selection: &str, attempt: Option<&Path>) -> Result<Self> {
        checked_path(profile)?;
        let root = destination::Directory::acquire(profile)?;
        let selected = sections(selection)?;
        if selected.contains("attempts") != attempt.is_some() {
            return Err(
                "Для attempts нужен отдельно указанный каталог попытки; иначе укажите -.".into(),
            );
        }
        let mut files = Files::new();
        for name in selected {
            let data = match name {
                "system" => {
                    let mut text = diagnostics::environment();
                    text.push_str("device-identifiers=excluded\ndpi=see-runtime-journal\n");
                    text.push_str("audio-loopback=not-implemented\n");
                    text.push_str(&legacy_log_status(profile));
                    text
                }
                "queue" => queue(profile),
                "runtime" => runtime(profile)?,
                "storage" => storage::report_text(profile, "native")?,
                "attempts" => preparation_status::diagnostic_summary(attempt.ok_or(BAD)?)?,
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
        for path in std::iter::once(profile).chain(attempt) {
            let canonical = super::comparable(super::directory_identity(path)?);
            let path = canonical.to_str().ok_or(BAD)?.as_bytes();
            frame.extend_from_slice(&(path.len() as u64).to_le_bytes());
            frame.extend_from_slice(path);
        }
        frame.extend_from_slice(&sha256(&archive));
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

pub(super) fn plan(profile: &Path, selection: &str, attempt: Option<&Path>) -> Result<()> {
    Plan::build(profile, selection, attempt)?.print();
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
    expected: &str,
    output: &Path,
) -> Result<()> {
    first_start::isolated(output)?;
    first_start::outside_lab(profile, output)?;
    if let Some(path) = attempt {
        first_start::outside_lab(path, output)?;
    }
    if state(output) != State::Missing {
        return Err("Для отчёта нужен новый отдельный каталог.".into());
    }
    let source = destination::Directory::acquire(profile)?;
    let planned = Plan::build(profile, selection, attempt)?;
    if planned.confirmation != revision_check::hash(expected)? {
        return Err("Состав отчёта изменился. Повторите просмотр.".into());
    }
    let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let dir = destination::Directory::acquire(output)?;
    bundle::create(&output.join(ARCHIVE), &planned.archive)?;
    let marker = receipt(&planned.archive);
    verify_archive(output, false, Some(&marker))?;
    if Plan::build(profile, selection, attempt)?.archive != planned.archive {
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
mod tests {
    use super::*;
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
        assert!(journal_name(
            "session-00000000000000000000000000000000-00000001-00.pndiag"
        ));
        assert!(!journal_name("password.pndiag"));
    }
}
