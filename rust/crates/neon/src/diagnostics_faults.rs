//! Content-free failure details paired to the existing PNDIAG02 journal.
//! Operation and reason are closed enums. Neither paths nor exception text
//! can enter this API, the local sidecar, restart notice or exported report.
use super::{CONTINUATION_HEADER, HASH, HEADER, MAGIC_V2, V2_PAYLOAD, sha256};
use std::fmt::Write as _;

const MAGIC: &[u8; 8] = b"PNFAULT1";
const PREFIX: usize = 8 + HASH + HASH;
const BODY: usize = 8 + HASH + 2;
const RECORD: usize = BODY + HASH;
pub(crate) const LIMIT: u64 = 512 * 1024;
const BAD: &str = "Повреждены сведения об ошибке сеанса.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Operation {
    Document = 1,
    Library = 2,
    Startup = 3,
    Catalog = 4,
    Resume = 5,
    Recovery = 6,
    SoundOutputs = 7,
    SoundPreparation = 8,
    SoundExport = 9,
    Autosave = 10,
    MidiInput = 11,
    Calibration = 12,
    CatalogSearch = 13,
    CatalogPreparation = 14,
    CatalogWrite = 15,
    CatalogAudition = 16,
    SourcePreparation = 17,
    SourceAudition = 18,
    SoundAudition = 19,
    QueuePreparation = 20,
    QueueAudition = 21,
    DocumentExport = 22,
}

impl Operation {
    pub(crate) fn decode(value: u8) -> Option<Self> {
        Some(match value {
            1 => Self::Document,
            2 => Self::Library,
            3 => Self::Startup,
            4 => Self::Catalog,
            5 => Self::Resume,
            6 => Self::Recovery,
            7 => Self::SoundOutputs,
            8 => Self::SoundPreparation,
            9 => Self::SoundExport,
            10 => Self::Autosave,
            11 => Self::MidiInput,
            12 => Self::Calibration,
            13 => Self::CatalogSearch,
            14 => Self::CatalogPreparation,
            15 => Self::CatalogWrite,
            16 => Self::CatalogAudition,
            17 => Self::SourcePreparation,
            18 => Self::SourceAudition,
            19 => Self::SoundAudition,
            20 => Self::QueuePreparation,
            21 => Self::QueueAudition,
            22 => Self::DocumentExport,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::Document => "document-open",
            Self::Library => "library-selection",
            Self::Startup => "startup-document",
            Self::Catalog => "catalog-selection",
            Self::Resume => "session-resume",
            Self::Recovery => "document-recovery",
            Self::SoundOutputs => "sound-output-list",
            Self::SoundPreparation => "sound-preparation",
            Self::SoundExport => "sound-wav-export",
            Self::Autosave => "automatic-version",
            Self::MidiInput => "rehearsal-midi-input",
            Self::Calibration => "calibration-output",
            Self::CatalogSearch => "catalog-search",
            Self::CatalogPreparation => "catalog-preparation",
            Self::CatalogWrite => "catalog-save",
            Self::CatalogAudition => "catalog-audition",
            Self::SourcePreparation => "source-audition-preparation",
            Self::SourceAudition => "source-audition-output",
            Self::SoundAudition => "sound-audition-output",
            Self::QueuePreparation => "queue-preparation",
            Self::QueueAudition => "queue-audition-output",
            Self::DocumentExport => "document-export",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Document => "Открытие композиции",
            Self::Library => "Выбор из библиотеки",
            Self::Startup => "Открытие при запуске",
            Self::Catalog => "Выбор из каталога",
            Self::Resume => "Восстановление сеанса",
            Self::Recovery => "Восстановление документа",
            Self::SoundOutputs => "Список аудио- и MIDI-выходов",
            Self::SoundPreparation => "Подготовка звучания",
            Self::SoundExport => "Сохранение WAV",
            Self::Autosave => "Автосохранение версии",
            Self::MidiInput => "Вход MIDI-репетиции",
            Self::Calibration => "Калибровка аудиовыхода",
            Self::CatalogSearch => "Поиск в каталоге",
            Self::CatalogPreparation => "Подготовка выбранной композиции каталога",
            Self::CatalogWrite => "Сохранение композиции из каталога",
            Self::CatalogAudition => "Прослушивание каталога",
            Self::SourcePreparation => "Подготовка прослушивания источника",
            Self::SourceAudition => "Прослушивание источника",
            Self::SoundAudition => "Прослушивание звучания A/B",
            Self::QueuePreparation => "Подготовка очереди прослушивания",
            Self::QueueAudition => "Аудиовывод очереди прослушивания",
            Self::DocumentExport => "Экспорт композиции",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Reason {
    #[default]
    ReadOrDecode = 1,
    Preparation = 2,
    SourceVerification = 3,
    Publication = 4,
    WorkerPanic = 5,
    OutputEnumeration = 6,
    VersionWrite = 7,
    SessionPublication = 8,
    InputStream = 9,
    OutputOpen = 10,
    OutputStream = 11,
    OwnerTimer = 12,
}

impl Reason {
    pub(crate) fn decode(value: u8) -> Option<Self> {
        Some(match value {
            1 => Self::ReadOrDecode,
            2 => Self::Preparation,
            3 => Self::SourceVerification,
            4 => Self::Publication,
            5 => Self::WorkerPanic,
            6 => Self::OutputEnumeration,
            7 => Self::VersionWrite,
            8 => Self::SessionPublication,
            9 => Self::InputStream,
            10 => Self::OutputOpen,
            11 => Self::OutputStream,
            12 => Self::OwnerTimer,
            _ => return None,
        })
    }

    fn label(self) -> &'static str {
        match self {
            Self::ReadOrDecode => "read-or-decode-failed",
            Self::Preparation => "preparation-failed",
            Self::SourceVerification => "source-verification-failed",
            Self::Publication => "result-publication-failed",
            Self::WorkerPanic => "worker-panicked",
            Self::OutputEnumeration => "output-enumeration-failed",
            Self::VersionWrite => "version-write-failed",
            Self::SessionPublication => "session-publication-failed",
            Self::InputStream => "midi-input-failed",
            Self::OutputOpen => "output-open-failed",
            Self::OutputStream => "output-stream-failed",
            Self::OwnerTimer => "owner-timer-failed",
        }
    }

    fn explanation(self) -> &'static str {
        match self {
            Self::ReadOrDecode => "Не удалось прочитать или разобрать выбранную композицию.",
            Self::Preparation => "Не удалось подготовить композицию к воспроизведению.",
            Self::SourceVerification => "Не пройдена повторная проверка источника композиции.",
            Self::Publication => "Не удалось применить подготовленный документ в студии.",
            Self::WorkerPanic => "Фоновая операция аварийно прервалась.",
            Self::OutputEnumeration => "Не удалось получить список аудио- и MIDI-выходов.",
            Self::VersionWrite => "Не удалось записать автоматическую версию композиции.",
            Self::SessionPublication => {
                "Версия записана, но не удалось сохранить ссылку для продолжения сеанса."
            }
            Self::InputStream => "Не удалось открыть или завершить выбранный MIDI-вход.",
            Self::OutputOpen => "Не удалось открыть выбранный аудиовыход.",
            Self::OutputStream => "Не удалось воспроизвести сигнал калибровки.",
            Self::OwnerTimer => "Не удалось запустить таймер калибровки.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Fault {
    pub operation: Operation,
    pub reason: Reason,
}

impl Fault {
    pub(crate) fn valid(self) -> bool {
        match self.operation {
            Operation::DocumentExport => matches!(
                self.reason,
                Reason::Preparation
                    | Reason::Publication
                    | Reason::OwnerTimer
                    | Reason::WorkerPanic
            ),
            Operation::SoundOutputs => {
                matches!(self.reason, Reason::OutputEnumeration | Reason::WorkerPanic)
            }
            Operation::SoundPreparation => {
                matches!(self.reason, Reason::Preparation | Reason::WorkerPanic)
            }
            Operation::SoundExport => {
                matches!(
                    self.reason,
                    Reason::Preparation | Reason::Publication | Reason::WorkerPanic
                )
            }
            Operation::Autosave => matches!(
                self.reason,
                Reason::Preparation
                    | Reason::VersionWrite
                    | Reason::SessionPublication
                    | Reason::WorkerPanic
            ),
            Operation::MidiInput => {
                matches!(self.reason, Reason::InputStream | Reason::WorkerPanic)
            }
            Operation::Calibration => matches!(
                self.reason,
                Reason::OutputOpen
                    | Reason::OutputStream
                    | Reason::OwnerTimer
                    | Reason::WorkerPanic
            ),
            Operation::CatalogSearch => {
                matches!(self.reason, Reason::ReadOrDecode | Reason::WorkerPanic)
            }
            Operation::CatalogPreparation | Operation::SourcePreparation => {
                matches!(self.reason, Reason::Preparation | Reason::WorkerPanic)
            }
            Operation::CatalogWrite => {
                matches!(self.reason, Reason::Publication | Reason::WorkerPanic)
            }
            Operation::CatalogAudition
            | Operation::SourceAudition
            | Operation::SoundAudition
            | Operation::QueueAudition => {
                matches!(self.reason, Reason::OutputStream | Reason::WorkerPanic)
            }
            _ => matches!(
                self.reason,
                Reason::ReadOrDecode
                    | Reason::Preparation
                    | Reason::SourceVerification
                    | Reason::Publication
                    | Reason::WorkerPanic
            ),
        }
    }

    pub(crate) fn code(self) -> u16 {
        u16::from(self.operation as u8) << 8 | u16::from(self.reason as u8)
    }

    pub(crate) fn from_code(code: u16) -> Option<Self> {
        let fault = Self {
            operation: Operation::decode((code >> 8) as u8)?,
            reason: Reason::decode(code as u8)?,
        };
        fault.valid().then_some(fault)
    }

    pub(crate) fn restart_message(self) -> String {
        let explanation = match (self.operation, self.reason) {
            (Operation::SoundPreparation, Reason::Preparation) => {
                "Не удалось подготовить выбранное звучание."
            }
            (Operation::SoundExport, Reason::Publication) => {
                "Не удалось сохранить подготовленный WAV."
            }
            (Operation::SoundExport, Reason::Preparation) => {
                "Не удалось подготовить WAV к сохранению."
            }
            (Operation::Autosave, Reason::Preparation) => {
                "Не удалось подготовить или запустить автосохранение версии."
            }
            (Operation::CatalogSearch, Reason::ReadOrDecode) => {
                "Не удалось получить или разобрать страницу каталога."
            }
            (Operation::CatalogWrite, Reason::Publication) => {
                "Не удалось сохранить выбранную композицию из каталога."
            }
            (Operation::CatalogAudition, Reason::OutputStream) => {
                "Не удалось воспроизвести или завершить прослушивание композиции каталога."
            }
            (Operation::SoundAudition, Reason::OutputStream) => {
                "Не удалось воспроизвести или завершить прослушивание звучания A/B."
            }
            (Operation::DocumentExport, Reason::OwnerTimer) => {
                "Не удалось наблюдать завершение экспорта. Проверьте выбранный файл перед повтором."
            }
            (Operation::SourceAudition, Reason::OutputStream) => {
                "Не удалось воспроизвести или завершить прослушивание источника."
            }
            (Operation::QueueAudition, Reason::OutputStream) => {
                "Не удалось воспроизвести или завершить прослушивание очереди."
            }
            _ => self.reason.explanation(),
        };
        format!(
            "Сохранённая ошибка: {}. {} Подробности доступны в диагностике. Автоматического повтора нет.",
            self.operation.title(),
            explanation
        )
    }
}

pub(super) fn header(journal_identity: [u8; HASH]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(PREFIX);
    bytes.extend(MAGIC);
    bytes.extend(journal_identity);
    bytes.extend(sha256(&bytes));
    bytes
}

pub(super) fn record(sequence: u64, journal_record: &[u8], fault: Fault) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(RECORD);
    bytes.extend(sequence.to_le_bytes());
    bytes.extend(sha256(journal_record));
    bytes.extend([fault.operation as u8, fault.reason as u8]);
    bytes.extend(sha256(&bytes));
    bytes
}

pub(crate) struct Summary {
    pub text: String,
    pub last: Option<Fault>,
}

/// Validate the journal first and then every complete failure record against
/// its exact event. A partial tail is explicit; invalid full bytes cannot be
/// rendered as a known cause. No private fallback text is ever copied.
pub(crate) fn report(bytes: &[u8], journals: &[&[u8]]) -> Result<Summary, &'static str> {
    if bytes.len() > LIMIT as usize || bytes.len() < PREFIX {
        return Err(BAD);
    }
    super::decode_segments(journals)?;
    let first = journals.first().ok_or(BAD)?;
    if &first[..8] != MAGIC_V2
        || bytes[..8] != MAGIC[..]
        || bytes[8..8 + HASH] != sha256(&first[..HEADER + HASH])
        || bytes[8 + HASH..PREFIX] != sha256(&bytes[..8 + HASH])
    {
        return Err(BAD);
    }
    let mut events = journals.iter().enumerate().flat_map(|(index, segment)| {
        let start = if index == 0 {
            HEADER + HASH
        } else {
            CONTINUATION_HEADER
        };
        segment
            .get(start..)
            .unwrap_or_default()
            .chunks_exact(V2_PAYLOAD + HASH)
    });
    let mut text = String::from("failure.status=typed\n");
    let mut last = None;
    let mut previous = 0;
    let mut count = 0;
    for row in bytes[PREFIX..].chunks_exact(RECORD) {
        let sequence = u64::from_le_bytes(row[..8].try_into().unwrap());
        if sequence <= previous || row[BODY..] != sha256(&row[..BODY]) {
            return Err(BAD);
        }
        let fault = Fault {
            operation: Operation::decode(row[8 + HASH]).ok_or(BAD)?,
            reason: Reason::decode(row[9 + HASH]).ok_or(BAD)?,
        };
        if !fault.valid() {
            return Err(BAD);
        }
        let event = events
            .find(|event| super::number64(event, 0) == sequence)
            .ok_or(BAD)?;
        if row[8..8 + HASH] != sha256(event) || event[16] != super::Kind::Changed as u8 {
            return Err(BAD);
        }
        writeln!(
            text,
            "failure.event={sequence};utc-ms={};operation={};reason={}",
            super::number64(event, 8),
            fault.operation.label(),
            fault.reason.label()
        )
        .unwrap();
        previous = sequence;
        last = Some(fault);
        count += 1;
    }
    writeln!(
        text,
        "failures={count};partial-tail={}",
        (bytes.len() - PREFIX) % RECORD != 0
    )
    .unwrap();
    Ok(Summary { text, last })
}

#[cfg(any(windows, test))]
pub(super) fn previous(directory: &std::path::Path) -> Option<Fault> {
    use std::{fs, io::Read, path::Path};
    fn read(path: &Path, max: u64) -> Option<Vec<u8>> {
        let metadata = fs::symlink_metadata(path).ok()?;
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > max {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return None;
            }
        }
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1).custom_flags(0x00200000);
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::OpenOptionsExt;
            // A replaced symlink or FIFO must not follow a target or block
            // this owner indefinitely before the session writer starts.
            options.custom_flags(0x20800);
        }
        let file = options.open(path).ok()?;
        let opened = file.metadata().ok()?;
        if !opened.is_file() || opened.len() > max {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if opened.file_attributes() & 0x400 != 0 {
                return None;
            }
        }
        let mut bytes = Vec::new();
        file.take(max + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= max).then_some(bytes)
    }
    fn first_journal(name: &str) -> bool {
        let Some(body) = name
            .strip_prefix("session-")
            .and_then(|s| s.strip_suffix(".pndiag"))
        else {
            return false;
        };
        let parts: Vec<_> = body.split('-').collect();
        parts.len() == 3
            && parts.iter().zip([32, 8, 2]).all(|(part, len)| {
                part.len() == len
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
    }
    let mut latest = None;
    for (count, entry) in fs::read_dir(directory).ok()?.enumerate() {
        if count >= 4096 {
            return None;
        }
        let Ok(name) = entry.ok()?.file_name().into_string() else {
            continue;
        };
        if first_journal(&name) && latest.as_ref().is_none_or(|old| old < &name) {
            latest = Some(name);
        }
    }
    let first = directory.join(latest?);
    let faults = read(&first.with_extension("pnfault"), LIMIT)?;
    let mut journals = vec![read(&first, super::MAX_RAW_BYTES)?];
    for index in 1..super::MAX_SEGMENTS {
        let path = first.with_file_name(format!(
            "{}-s{index:02x}.pndiag",
            first.file_stem()?.to_str()?
        ));
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => return None,
            Ok(_) => journals.push(read(&path, super::MAX_RAW_BYTES)?),
        }
    }
    let refs = journals.iter().map(Vec::as_slice).collect::<Vec<_>>();
    report(&faults, &refs).ok()?.last
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{Kind, Logger, Snapshot};
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, Instant},
    };

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "pianino-fault-restart-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn paths(&self) -> (PathBuf, PathBuf) {
            let path = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|path| path.extension().is_some_and(|ext| ext == "pnfault"))
                .unwrap();
            (path.with_extension("pndiag"), path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn fault() -> Fault {
        Fault {
            operation: Operation::Startup,
            reason: Reason::WorkerPanic,
        }
    }
    fn written(root: &Fixture) -> (Vec<u8>, Vec<u8>) {
        let mut logger = Logger::start(root.0.clone()).unwrap();
        assert!(logger.record_failure(fault()));
        assert!(logger.finish(Kind::Closed, Snapshot::default()));
        let (journal, sidecar) = root.paths();
        (fs::read(journal).unwrap(), fs::read(sidecar).unwrap())
    }
    fn wait(logger: &Logger) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !logger.status().ready {
            assert!(Instant::now() < deadline && !logger.status().failed);
            std::thread::yield_now();
        }
    }

    #[test]
    fn real_disk_failure_survives_restart_once_and_never_becomes_a_retry() {
        let root = Fixture::new();
        let (journal, sidecar) = written(&root);
        let summary = report(&sidecar, &[&journal]).unwrap();
        assert_eq!(summary.last, Some(fault()));
        assert!(
            summary
                .text
                .contains("operation=startup-document;reason=worker-panicked")
        );
        assert!(summary.text.contains("failures=1;partial-tail=false"));
        let mut restarted = Logger::start(root.0.clone()).unwrap();
        wait(&restarted);
        let recovered = restarted.take_recovered_failure().unwrap();
        assert_eq!(recovered, fault());
        assert!(
            recovered
                .restart_message()
                .contains("Автоматического повтора нет")
        );
        assert!(restarted.take_recovered_failure().is_none());
        assert!(restarted.finish(Kind::Closed, Snapshot::default()));
        // A later clean session remains the latest session. Older faults
        // remain exported but are not reannounced on every launch.
        let mut clean = Logger::start(root.0.clone()).unwrap();
        wait(&clean);
        assert!(clean.take_recovered_failure().is_none());
        assert!(clean.finish(Kind::Closed, Snapshot::default()));
        assert_eq!(report(&sidecar, &[&journal]).unwrap().last, Some(fault()));
    }

    #[test]
    fn sidecar_rejects_other_session_event_and_unknown_cause_even_with_valid_record_checksum() {
        let root = Fixture::new();
        let other = Fixture::new();
        let (journal, sidecar) = written(&root);
        // Two identical immediate sessions may share the millisecond clock
        // and every recorded byte. Give the other session a distinct real
        // snapshot instead of relying on scheduler delay to distinguish it.
        let other_state = Snapshot {
            volume: 1,
            ..Snapshot::default()
        };
        let mut other_logger = Logger::start(other.0.clone()).unwrap();
        other_logger.observe(other_state);
        assert!(other_logger.record_failure(fault()));
        assert!(other_logger.finish(Kind::Closed, other_state));
        let (other_journal_path, _) = other.paths();
        let other_journal = fs::read(other_journal_path).unwrap();
        assert_ne!(journal, other_journal);
        assert!(report(&sidecar, &[&other_journal]).is_err());
        // A real journal hash can already contain 0xff. Overwriting its
        // first byte with that constant made this negative control a no-op
        // for some otherwise valid sessions. Change bindings unconditionally;
        // keep explicitly unknown values for the closed cause enums.
        for (index, value) in [
            (PREFIX, sidecar[PREFIX] ^ 1),
            (PREFIX + 8, sidecar[PREFIX + 8] ^ 1),
            (PREFIX + 8 + HASH, 255),
            (PREFIX + 9 + HASH, 255),
        ] {
            let mut changed = sidecar.clone();
            assert_ne!(
                changed[index], value,
                "negative control must change its field"
            );
            changed[index] = value;
            let sum = sha256(&changed[PREFIX..PREFIX + BODY]);
            changed[PREFIX + BODY..].copy_from_slice(&sum);
            assert!(
                report(&changed, &[&journal]).is_err(),
                "accepted changed field {index}"
            );
        }
        let mut damaged = journal.clone();
        damaged[HEADER + HASH + V2_PAYLOAD + HASH + 17] ^= 1;
        assert!(report(&sidecar, &[&damaged]).is_err());
        let mut oversized = sidecar.clone();
        oversized.resize(LIMIT as usize + 1, 0);
        assert!(report(&oversized, &[&journal]).is_err());
    }

    #[test]
    fn partial_failure_tail_is_explicit_and_untyped_bytes_never_escape() {
        let root = Fixture::new();
        let (journal, sidecar) = written(&root);
        for cut in [PREFIX, PREFIX + 1, sidecar.len() - 1] {
            let summary = report(&sidecar[..cut], &[&journal]).unwrap();
            assert!(summary.last.is_none());
            assert!(
                summary
                    .text
                    .contains(&format!("partial-tail={}", cut != PREFIX))
            );
        }
        let mut appended = sidecar;
        appended.extend(b"PRIVATE-PATH-AND-EXCEPTION");
        let summary = report(&appended, &[&journal]).unwrap();
        assert_eq!(summary.last, Some(fault()));
        assert!(summary.text.contains("partial-tail=true"));
        assert!(!summary.text.contains("PRIVATE"));
    }

    #[test]
    fn clean_cancellation_or_unbound_saved_bytes_do_not_become_recovered_failure() {
        let root = Fixture::new();
        let logger = Logger::start(root.0.clone()).unwrap();
        assert!(logger.finish(Kind::Closed, Snapshot::default()));
        assert!(previous(&root.0).is_none());
        let path = fs::read_dir(&root.0)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.extension().is_some_and(|ext| ext == "pndiag"))
            .unwrap();
        fs::write(path.with_extension("pnfault"), b"untyped private exception").unwrap();
        assert!(previous(&root.0).is_none());
    }

    #[test]
    fn failures_remain_bound_across_actual_journal_rotation() {
        use crate::diagnostics::{Entry, Event, Finding, Routes, writer};
        let root = Fixture::new();
        let reasons = [
            None,
            Some(Reason::ReadOrDecode),
            None,
            Some(Reason::Preparation),
            Some(Reason::SourceVerification),
            Some(Reason::Publication),
            None,
        ];
        let entries = reasons
            .into_iter()
            .enumerate()
            .map(|(index, reason)| Entry {
                event: Event {
                    kind: if index == 0 {
                        Kind::Started
                    } else if index == 6 {
                        Kind::Closed
                    } else {
                        Kind::Changed
                    },
                    time_ms: 100 + index as u64,
                    state: Snapshot::default(),
                    lost: 0,
                },
                elapsed_ms: index as u64,
                routes: Routes::default(),
                finding: Finding::None,
                comment: None,
                failure: reason.map(|reason| Fault {
                    operation: Operation::Document,
                    reason,
                }),
            })
            .collect();
        writer::rotation_fixture(root.0.clone(), entries, 330, 512).unwrap();
        let (_, sidecar) = root.paths();
        let mut journals = fs::read_dir(&root.0)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "pndiag"))
            .collect::<Vec<_>>();
        journals.sort_by_key(|path| {
            path.file_stem()
                .unwrap()
                .to_str()
                .unwrap()
                .rsplit_once("-s")
                .map_or(0, |(_, index)| usize::from_str_radix(index, 16).unwrap())
        });
        assert_eq!(journals.len(), 4);
        let bytes = journals
            .iter()
            .map(|path| fs::read(path).unwrap())
            .collect::<Vec<_>>();
        let refs = bytes.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let summary = report(&fs::read(sidecar).unwrap(), &refs).unwrap();
        assert!(summary.text.contains("failures=4;partial-tail=false"));
        assert_eq!(summary.last.unwrap().reason, Reason::Publication);
        assert_eq!(previous(&root.0).unwrap().reason, Reason::Publication);
    }

    #[test]
    fn sound_failures_share_durable_writer_with_exact_operation_and_stage() {
        for (operation, reason, expected, message) in [
            (
                Operation::SoundOutputs,
                Reason::OutputEnumeration,
                "sound-output-list;reason=output-enumeration-failed",
                "список аудио- и MIDI-выходов",
            ),
            (
                Operation::SoundPreparation,
                Reason::Preparation,
                "sound-preparation;reason=preparation-failed",
                "подготовить выбранное звучание",
            ),
            (
                Operation::SoundExport,
                Reason::Preparation,
                "sound-wav-export;reason=preparation-failed",
                "подготовить WAV к сохранению",
            ),
            (
                Operation::SoundExport,
                Reason::Publication,
                "sound-wav-export;reason=result-publication-failed",
                "сохранить подготовленный WAV",
            ),
            (
                Operation::SoundOutputs,
                Reason::WorkerPanic,
                "sound-output-list;reason=worker-panicked",
                "Фоновая операция аварийно прервалась",
            ),
            (
                Operation::SoundPreparation,
                Reason::WorkerPanic,
                "sound-preparation;reason=worker-panicked",
                "Фоновая операция аварийно прервалась",
            ),
            (
                Operation::SoundExport,
                Reason::WorkerPanic,
                "sound-wav-export;reason=worker-panicked",
                "Фоновая операция аварийно прервалась",
            ),
        ] {
            let root = Fixture::new();
            let fault = Fault { operation, reason };
            assert_eq!(Fault::from_code(fault.code()), Some(fault));
            let mut logger = Logger::start(root.0.clone()).unwrap();
            assert!(logger.record_failure(fault));
            assert!(logger.finish(Kind::Closed, Snapshot::default()));
            let (journal, sidecar) = root.paths();
            let text = report(&fs::read(sidecar).unwrap(), &[&fs::read(journal).unwrap()])
                .unwrap()
                .text;
            assert!(text.contains(expected), "{text}");
            let recovered = previous(&root.0).unwrap();
            assert_eq!(recovered, fault);
            assert!(recovered.restart_message().contains(message));
        }
    }

    #[test]
    fn valid_but_unrelated_sound_stage_is_rejected_before_record_and_after_read() {
        let invalid = Fault {
            operation: Operation::SoundOutputs,
            reason: Reason::SourceVerification,
        };
        assert!(Fault::from_code(invalid.code()).is_none());
        let root = Fixture::new();
        let mut logger = Logger::start(root.0.clone()).unwrap();
        assert!(!logger.record_failure(invalid));
        assert!(logger.finish(Kind::Closed, Snapshot::default()));
        assert!(!fs::read_dir(&root.0).unwrap().any(|entry| {
            entry
                .unwrap()
                .path()
                .extension()
                .is_some_and(|ext| ext == "pnfault")
        }));
        let source = Fixture::new();
        let (journal, mut sidecar) = written(&source);
        sidecar[PREFIX + 8 + HASH] = invalid.operation as u8;
        sidecar[PREFIX + 9 + HASH] = invalid.reason as u8;
        let sum = sha256(&sidecar[PREFIX..PREFIX + BODY]);
        sidecar[PREFIX + BODY..].copy_from_slice(&sum);
        assert!(report(&sidecar, &[&journal]).is_err());
    }

    #[test]
    fn autosave_and_midi_failures_survive_restart_with_distinct_closed_causes() {
        for (operation, reason, label) in [
            (
                Operation::Autosave,
                Reason::Preparation,
                "preparation-failed",
            ),
            (
                Operation::Autosave,
                Reason::VersionWrite,
                "version-write-failed",
            ),
            (
                Operation::Autosave,
                Reason::SessionPublication,
                "session-publication-failed",
            ),
            (Operation::Autosave, Reason::WorkerPanic, "worker-panicked"),
            (
                Operation::MidiInput,
                Reason::InputStream,
                "midi-input-failed",
            ),
            (Operation::MidiInput, Reason::WorkerPanic, "worker-panicked"),
        ] {
            let root = Fixture::new();
            let fault = Fault { operation, reason };
            let mut logger = Logger::start(root.0.clone()).unwrap();
            assert!(logger.record_failure(fault));
            assert!(logger.finish(Kind::Closed, Snapshot::default()));
            let (journal, sidecar) = root.paths();
            let report =
                report(&fs::read(sidecar).unwrap(), &[&fs::read(journal).unwrap()]).unwrap();
            assert_eq!(report.last, Some(fault));
            assert!(report.text.contains(label));
            assert_eq!(previous(&root.0), Some(fault));
            assert!(fault.restart_message().contains(operation.title()));
            assert!(
                fault
                    .restart_message()
                    .contains("Автоматического повтора нет")
            );
        }
    }

    #[test]
    fn new_fault_reasons_cannot_be_relabelled_as_document_or_sound_failures() {
        for operation in [
            Operation::Document,
            Operation::Recovery,
            Operation::SoundOutputs,
            Operation::SoundPreparation,
            Operation::SoundExport,
        ] {
            for reason in [
                Reason::VersionWrite,
                Reason::SessionPublication,
                Reason::InputStream,
            ] {
                let fault = Fault { operation, reason };
                assert!(!fault.valid());
                assert_eq!(Fault::from_code(fault.code()), None);
            }
        }
        for (operation, reason) in [
            (Operation::Autosave, Reason::InputStream),
            (Operation::MidiInput, Reason::SessionPublication),
            (Operation::MidiInput, Reason::VersionWrite),
            (Operation::MidiInput, Reason::Preparation),
        ] {
            assert!(!Fault { operation, reason }.valid());
        }
    }

    #[test]
    fn calibration_and_catalog_faults_keep_their_stage_through_disk_and_restart() {
        for (operation, reason) in [
            (Operation::Calibration, Reason::OutputOpen),
            (Operation::Calibration, Reason::OutputStream),
            (Operation::Calibration, Reason::OwnerTimer),
            (Operation::Calibration, Reason::WorkerPanic),
            (Operation::CatalogSearch, Reason::ReadOrDecode),
            (Operation::CatalogSearch, Reason::WorkerPanic),
            (Operation::CatalogPreparation, Reason::Preparation),
            (Operation::CatalogPreparation, Reason::WorkerPanic),
            (Operation::CatalogWrite, Reason::Publication),
            (Operation::CatalogWrite, Reason::WorkerPanic),
            (Operation::CatalogAudition, Reason::OutputStream),
            (Operation::CatalogAudition, Reason::WorkerPanic),
            (Operation::SourcePreparation, Reason::Preparation),
            (Operation::SourcePreparation, Reason::WorkerPanic),
            (Operation::SourceAudition, Reason::OutputStream),
            (Operation::SourceAudition, Reason::WorkerPanic),
            (Operation::SoundAudition, Reason::OutputStream),
            (Operation::SoundAudition, Reason::WorkerPanic),
            (Operation::QueuePreparation, Reason::ReadOrDecode),
            (Operation::QueuePreparation, Reason::Preparation),
            (Operation::QueuePreparation, Reason::SourceVerification),
            (Operation::QueuePreparation, Reason::Publication),
            (Operation::QueuePreparation, Reason::WorkerPanic),
            (Operation::QueueAudition, Reason::OutputStream),
            (Operation::QueueAudition, Reason::WorkerPanic),
            (Operation::DocumentExport, Reason::Preparation),
            (Operation::DocumentExport, Reason::Publication),
            (Operation::DocumentExport, Reason::OwnerTimer),
            (Operation::DocumentExport, Reason::WorkerPanic),
        ] {
            let root = Fixture::new();
            let fault = Fault { operation, reason };
            assert_eq!(Fault::from_code(fault.code()), Some(fault));
            let mut logger = Logger::start(root.0.clone()).unwrap();
            assert!(logger.record_failure(fault));
            assert!(logger.finish(Kind::Closed, Snapshot::default()));
            let (journal, sidecar) = root.paths();
            let retained =
                report(&fs::read(sidecar).unwrap(), &[&fs::read(journal).unwrap()]).unwrap();
            assert_eq!(retained.last, Some(fault));
            assert!(retained.text.contains(operation.label()));
            assert!(retained.text.contains(reason.label()));
            let mut restarted = Logger::start(root.0.clone()).unwrap();
            wait(&restarted);
            assert_eq!(restarted.take_recovered_failure(), Some(fault));
            assert_eq!(restarted.take_recovered_failure(), None);
            assert!(fault.restart_message().contains(operation.title()));
            assert!(restarted.finish(Kind::Closed, Snapshot::default()));
        }
    }

    #[test]
    fn background_fault_stage_cannot_be_attributed_to_an_unrelated_operation() {
        for (operation, allowed) in [
            (
                Operation::Calibration,
                &[
                    Reason::OutputOpen,
                    Reason::OutputStream,
                    Reason::OwnerTimer,
                    Reason::WorkerPanic,
                ][..],
            ),
            (
                Operation::CatalogSearch,
                &[Reason::ReadOrDecode, Reason::WorkerPanic][..],
            ),
            (
                Operation::CatalogPreparation,
                &[Reason::Preparation, Reason::WorkerPanic][..],
            ),
            (
                Operation::CatalogWrite,
                &[Reason::Publication, Reason::WorkerPanic][..],
            ),
            (
                Operation::CatalogAudition,
                &[Reason::OutputStream, Reason::WorkerPanic][..],
            ),
            (
                Operation::SourcePreparation,
                &[Reason::Preparation, Reason::WorkerPanic][..],
            ),
            (
                Operation::SourceAudition,
                &[Reason::OutputStream, Reason::WorkerPanic][..],
            ),
            (
                Operation::SoundAudition,
                &[Reason::OutputStream, Reason::WorkerPanic][..],
            ),
            (
                Operation::QueuePreparation,
                &[
                    Reason::ReadOrDecode,
                    Reason::Preparation,
                    Reason::SourceVerification,
                    Reason::Publication,
                    Reason::WorkerPanic,
                ][..],
            ),
            (
                Operation::QueueAudition,
                &[Reason::OutputStream, Reason::WorkerPanic][..],
            ),
            (
                Operation::DocumentExport,
                &[
                    Reason::Preparation,
                    Reason::Publication,
                    Reason::OwnerTimer,
                    Reason::WorkerPanic,
                ][..],
            ),
        ] {
            for code in 0..=u8::MAX {
                let actual = Fault::from_code(u16::from(operation as u8) << 8 | u16::from(code));
                let expected = Reason::decode(code)
                    .filter(|reason| allowed.contains(reason))
                    .map(|reason| Fault { operation, reason });
                assert_eq!(actual, expected);
            }
        }
        for reason in [Reason::OutputOpen, Reason::OutputStream, Reason::OwnerTimer] {
            for operation in [
                Operation::Document,
                Operation::Catalog,
                Operation::SoundOutputs,
                Operation::SoundPreparation,
                Operation::SoundExport,
                Operation::Autosave,
                Operation::MidiInput,
            ] {
                assert_eq!(Fault::from_code(Fault { operation, reason }.code()), None);
            }
        }
    }
}
