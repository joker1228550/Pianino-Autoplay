//! Adaptive local exercises have no right to update the fixed-level ranking.
//! Keep their summaries in a separate, bounded and checksummed history.
use pianino_midi::project_file::sha256;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
    time::{Instant, SystemTime, UNIX_EPOCH},
};

#[path = "record_format.rs"]
pub(crate) mod format;
#[path = "records.rs"]
mod records;
pub(crate) use records::ResultRow;
#[path = "attempts/catalog.rs"]
pub(crate) mod catalog;
#[path = "attempt_plan.rs"]
pub(crate) mod plan;

const MAGIC: &[u8; 8] = b"PNLEARN1";
const LIMIT: usize = 500;
const MAX: usize = 8 << 20;
const BAD: &str = "История повреждена";
const IO: &str = "История не сохранена";
const CSV: &str = "Ошибка экспорта CSV";
const BUSY: &str = "Очередь истории занята";
const HEADER: &str = concat!(
    "ID;Время Unix мс;Композиция;Режим;Статус;Скорость %;Предел;Уровень;",
    "План SHA256;Начало кадр;Конец кадр;Поправка мкс;Подсказки;",
    "Назначено;Идеально;Отлично;Хорошо;Пропуски;Лишние;Очки;Лучшая серия;",
    "Точность %;Ранг;Итог"
);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: u128,
    fields: Vec<String>,
}

#[cfg(windows)]
pub(crate) fn skill_date(now: u128) -> Result<String, &'static str> {
    records::timestamp(now)
}

pub(crate) fn clock() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn encode(rows: &[Row]) -> Result<Vec<u8>, &'static str> {
    if rows.len() > LIMIT {
        return Err(BAD);
    }
    let mut data = MAGIC.to_vec();
    for row in rows {
        if row.fields.len() + 1 != HEADER.split(';').count() {
            return Err(BAD);
        }
        data.extend(row.id.to_le_bytes());
        for field in &row.fields {
            let n = u16::try_from(field.len()).map_err(|_| BAD)?;
            data.extend(n.to_le_bytes());
            data.extend(field.as_bytes());
        }
        if data.len() + 32 > MAX {
            return Err(BAD);
        }
    }
    data.extend(sha256(&data));
    Ok(data)
}

fn decode(bytes: &[u8]) -> Option<Vec<Row>> {
    fn take<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
        let (v, rest) = data.split_first_chunk()?;
        *data = rest;
        Some(*v)
    }
    let (payload, hash) = bytes.split_last_chunk::<32>()?;
    if bytes.len() > MAX || sha256(payload) != *hash {
        return None;
    }
    let mut data = payload.strip_prefix(MAGIC)?;
    let mut rows = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    while !data.is_empty() {
        let id = u128::from_le_bytes(take(&mut data)?);
        if rows.len() == LIMIT || !ids.insert(id) {
            return None;
        }
        let mut fields = Vec::new();
        for _ in HEADER.split(';').skip(1) {
            let n = usize::from(u16::from_le_bytes(take(&mut data)?));
            let (text, rest) = data.split_at_checked(n)?;
            fields.push(std::str::from_utf8(text).ok()?.to_owned());
            data = rest;
        }
        rows.push(Row { id, fields });
    }
    Some(rows)
}

struct Snapshot {
    rows: Vec<Row>,
    digest: [u8; 32],
}

fn load(path: &Path) -> Result<Option<Vec<Row>>, &'static str> {
    Ok(snapshot(path)?.map(|s| s.rows))
}

fn snapshot(path: &Path) -> Result<Option<Snapshot>, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= MAX as u64 => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        _ => return Err(BAD),
    }
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|f| f.take(MAX as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| IO)?;
    // decode validates the checksum and all row boundaries. Keep the
    // verified payload digest from these exact bytes for the confirmation.
    let rows = decode(&bytes).ok_or(BAD)?;
    let (_, digest) = bytes.split_last_chunk::<32>().ok_or(BAD)?;
    Ok(Some(Snapshot {
        rows,
        digest: *digest,
    }))
}

fn insert(rows: &mut Vec<Row>, row: Row) -> Result<bool, &'static str> {
    if let Some(found) = rows.iter().find(|r| r.id == row.id) {
        return if *found == row { Ok(false) } else { Err(BAD) };
    }
    if rows.len() == LIMIT {
        rows.remove(0);
    }
    rows.push(row);
    Ok(true)
}

fn write(file: &mut File, bytes: &[u8]) -> Result<(), &'static str> {
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| IO)
}

#[cfg(windows)]
fn lease(dir: &Path) -> Result<File, &'static str> {
    lease_path(&dir.join("practice.lock"))
}

#[cfg(windows)]
fn lease_path(path: &Path) -> Result<File, &'static str> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(path)
        .map_err(|_| BUSY)
}

fn save(dir: &Path, row: Row) -> Result<(), &'static str> {
    fs::create_dir_all(dir).map_err(|_| IO)?;
    let path = dir.join("practice.pnh");
    let backup = dir.join("practice.bak");
    // A killed Windows process releases its lease. Never adopt or overwrite
    // an incomplete snapshot left by a previous process.
    #[cfg(windows)]
    let _lease = lease(dir)?;
    #[cfg(windows)]
    let stage = dir.join(format!("practice-{}.writing", clock()));
    #[cfg(not(windows))]
    let stage = dir.join("practice.writing");
    let mut file = File::create_new(&stage).map_err(|_| IO)?;
    let commit = || {
        let main = load(&path);
        let mut rows = match &main {
            Ok(Some(rows)) => rows.clone(),
            Ok(None) => load(&backup)?.unwrap_or_default(),
            Err(_) => load(&backup)?.ok_or(BAD)?,
        };
        if !insert(&mut rows, row)? {
            return Ok(false);
        }
        write(&mut file, &encode(&rows)?)?;
        drop(file);
        if let Ok(Some(previous)) = main {
            let temp = stage.with_extension("backup-writing");
            let mut copy = File::create_new(&temp).map_err(|_| IO)?;
            let written = write(&mut copy, &encode(&previous)?);
            drop(copy);
            if written.is_err() || fs::rename(&temp, &backup).is_err() {
                let _ = fs::remove_file(temp);
                return Err(IO);
            }
        }
        fs::rename(&stage, &path).map(|()| true).map_err(|_| IO)
    };
    let result = commit();
    if result != Ok(true) {
        let _ = fs::remove_file(stage);
    }
    result.map(|_| ())
}

fn quote(value: &str) -> String {
    let first = value.trim_start_matches(|c: char| {
        c.is_whitespace() || c.is_control() || matches!(c, '\u{feff}' | '\u{200b}')
    });
    let prefix = if first.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

fn csv(rows: &[Row]) -> String {
    let mut out = format!("\u{feff}{HEADER}\r\n");
    for row in rows.iter().rev() {
        out.push_str(&format!("id-{:032x}", row.id));
        for value in &row.fields {
            out.push(';');
            out.push_str(&quote(value));
        }
        out.push_str("\r\n");
    }
    out
}

fn export(dir: &Path) -> Result<(), &'static str> {
    let rows = match load(&dir.join("practice.pnh")) {
        Ok(Some(rows)) => rows,
        _ => load(&dir.join("practice.bak"))?.ok_or("Нет истории")?,
    };
    publish_csv(dir, "practice", &csv(&rows))
}

fn publish_csv(dir: &Path, prefix: &str, text: &str) -> Result<(), &'static str> {
    let path = dir.join(format!("{prefix}-{}.csv", clock()));
    let stage = path.with_extension("csv.writing");
    let mut file = File::create_new(&stage).map_err(|_| CSV)?;
    let written = write(&mut file, text.as_bytes());
    drop(file);
    let result = written.and_then(|_| fs::hard_link(&stage, path).map_err(|_| CSV));
    let _ = fs::remove_file(stage);
    result
}

// A confirmation is valid only for the two exact snapshots the user saw.
// Empty signed-off snapshots keep the ordinary recovery path from bringing
// back a previous series. A partial clear never destroys the primary first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Preview {
    current: Option<[u8; 32]>,
    backup: Option<[u8; 32]>,
}

fn preview(dir: &Path) -> Result<Preview, &'static str> {
    let meta = fs::symlink_metadata(dir).map_err(|_| "Нет истории")?;
    if !meta.is_dir() || meta.is_symlink() {
        return Err(BAD);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(BAD);
        }
    }
    let mut any = false;
    let mut read = |name: &str| -> Result<_, &'static str> {
        let Some(data) = snapshot(&dir.join(name))? else {
            return Ok(None);
        };
        any |= !data.rows.is_empty();
        Ok(Some(data.digest))
    };
    let current = read("practice.pnh")?;
    let backup = read("practice.bak")?;
    if !any {
        return Err("Нет истории");
    }
    Ok(Preview { current, backup })
}

fn clear(dir: &Path, confirmed: Preview) -> Result<(), &'static str> {
    #[cfg(windows)]
    let _lease = lease(dir)?;
    #[cfg(windows)]
    let stage = dir.join(format!("practice-{}.writing", clock()));
    #[cfg(not(windows))]
    let stage = dir.join("practice.writing");
    let mut file = File::create_new(&stage).map_err(|_| BUSY)?;
    let result = (|| {
        let bytes = encode(&[])?;
        write(&mut file, &bytes)?;
        drop(file);
        if preview(dir)? != confirmed {
            return Err("История изменилась");
        }
        if confirmed.backup.is_some() && confirmed.current.is_some() {
            let temp = stage.with_extension("clear-backup");
            let mut backup = File::create_new(&temp).map_err(|_| IO)?;
            let written = write(&mut backup, &bytes);
            drop(backup);
            if written.is_err() || fs::rename(&temp, dir.join("practice.bak")).is_err() {
                let _ = fs::remove_file(temp);
                return Err(IO);
            }
        }
        let name = if confirmed.current.is_some() {
            "practice.pnh"
        } else {
            "practice.bak"
        };
        fs::rename(&stage, dir.join(name)).map_err(|_| IO)
    })();
    if result.is_err() {
        let _ = fs::remove_file(stage);
    }
    result
}

#[derive(PartialEq, Eq)]
pub(crate) enum Update {
    Saved,
    Ranked(bool),
    Exported,
    RankedCsv,
    Confirm(u64, Result<Preview, &'static str>, Instant),
    Cleared,
}

enum Job {
    Fixed(ResultRow, u128),
    Append(Row, Vec<u8>),
    Export,
    ExportRanked,
    Preview(u64),
    Clear(Preview),
}

pub(crate) struct Journal {
    tx: SyncSender<Job>,
    rx: Receiver<Result<Update, &'static str>>,
    worker: JoinHandle<()>,
    pending: usize,
    last_id: u128,
    preview_id: u64,
}

impl Journal {
    pub fn busy(&self) -> bool {
        // Completed replies still belong to the UI until poll accepts them.
        self.pending != 0
    }

    pub fn open(dir: PathBuf, notify: impl Fn() + Send + 'static) -> Option<Self> {
        if !dir.is_absolute() {
            return None;
        }
        let (tx, jobs) = mpsc::sync_channel(8);
        let (done, rx) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("practice-history".into())
            .spawn(move || {
                for job in jobs {
                    let result = match job {
                        Job::Append(mut row, plan) => {
                            row.fields.insert(7, hex(&sha256(&plan)));
                            save(&dir, row).map(|()| Update::Saved)
                        }
                        Job::Fixed(result, now) => records::save(&dir, result, now),
                        Job::Export => export(&dir).map(|()| Update::Exported),
                        Job::ExportRanked => records::export(&dir).map(|()| Update::RankedCsv),
                        Job::Preview(id) => {
                            let data = preview(&dir);
                            Ok(Update::Confirm(id, data, Instant::now()))
                        }
                        Job::Clear(token) => clear(&dir, token).map(|()| Update::Cleared),
                    };
                    // The wake is only a hint. Publish the reply first, even on
                    // validation errors. The owner still checks the request ID.
                    let preview_ready = matches!(result, Ok(Update::Confirm(..)));
                    if done.send(result).is_err() {
                        break;
                    }
                    if preview_ready {
                        notify();
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            rx,
            worker,
            pending: 0,
            last_id: 0,
            preview_id: 0,
        })
    }

    fn queue(&mut self, job: Job) -> Result<(), &'static str> {
        self.tx.try_send(job).map_err(|_| BUSY)?;
        self.pending += 1;
        Ok(())
    }

    pub fn fixed(&mut self, result: ResultRow) -> Result<(), &'static str> {
        let now = clock().max(self.last_id + 1);
        self.last_id = now;
        self.queue(Job::Fixed(result, now))
    }

    pub fn append(&mut self, mut fields: Vec<String>, plan: Vec<u8>) -> Result<(), &'static str> {
        let now = clock();
        let id = now.max(self.last_id + 1);
        self.last_id = id;
        fields.insert(0, (now / 1_000_000).to_string());
        self.queue(Job::Append(Row { id, fields }, plan))
    }

    pub fn export(&mut self) -> Result<(), &'static str> {
        self.queue(Job::Export)
    }

    pub fn export_ranked(&mut self) -> Result<(), &'static str> {
        self.queue(Job::ExportRanked)
    }

    pub fn request_clear(&mut self, token: Option<Preview>) -> Result<(), &'static str> {
        let id = self.preview_id.wrapping_add(1);
        self.queue(token.map_or(Job::Preview(id), Job::Clear))?;
        self.preview_id = id;
        Ok(())
    }

    pub fn poll(&mut self) -> (bool, Option<Result<Update, &'static str>>) {
        let mut status = None;
        while self.pending > 0 {
            match self.rx.try_recv() {
                Ok(result) => {
                    self.pending -= 1;
                    if matches!(&result, Ok(Update::Confirm(id, ..)) if *id != self.preview_id) {
                        continue;
                    }
                    if result != Ok(Update::Saved) {
                        status = Some(result);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = 0;
                    status = Some(Err(IO));
                }
            }
        }
        (self.pending > 0, status)
    }

    pub fn close(self) {
        drop(self.tx);
        let _ = self.worker.join();
    }
}

fn hex(digest: &[u8; 32]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(64);
    for byte in digest {
        write!(s, "{byte:02x}").unwrap();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(id: u128) -> Row {
        Row {
            id,
            fields: vec!["Пьеса".into(); HEADER.split(';').count() - 1],
        }
    }

    #[test]
    fn quoted_utf8_embedded_delimiters_and_formula_prefix() {
        let mut row = fixture(1);
        row.fields[1] = " \t=1;\"пьеса\"\r\nпродолжение".into();
        let bytes = encode(std::slice::from_ref(&row)).unwrap();
        let decoded = decode(&bytes).unwrap();
        assert_eq!(decoded, [row]);
        let text = csv(&decoded);
        assert!(text.starts_with("\u{feff}ID;"));
        assert!(text.contains("\"' \t=1;\"\"пьеса\"\"\r\nпродолжение\""));
        for v in ["=1", "\t-1", "@SUM()", "\u{feff}+2", "－1"] {
            assert!(quote(v).starts_with("\"'"));
        }
    }

    #[test]
    fn bound_order_duplicates_conflicts_and_partial_input() {
        let mut rows = Vec::new();
        for i in 0..=LIMIT {
            assert!(insert(&mut rows, fixture(i as u128)).unwrap());
        }
        assert_eq!(rows.len(), LIMIT);
        assert_eq!(rows[0].id, 1);
        assert!(!insert(&mut rows, fixture(1)).unwrap());
        let mut changed = fixture(1);
        changed.fields[0].clear();
        assert!(insert(&mut rows, changed).is_err());
        let bytes = encode(&rows).unwrap();
        assert_eq!(decode(&bytes).unwrap(), rows);
        assert!(decode(&bytes[1..]).is_none());
        assert!(decode(&encode(&[fixture(1), fixture(1)]).unwrap()).is_none());
        assert!(csv(&rows).contains("\r\nid-000000000000000000000000000001f4;"));
    }

    #[test]
    fn restart_backup_and_two_corrupt_files() {
        let dir = std::env::temp_dir().join(format!("practice-{}", clock()));
        let path = dir.join("practice.pnh");
        save(&dir, fixture(1)).unwrap();
        save(&dir, fixture(2)).unwrap();
        fs::write(&path, b"broken").unwrap();
        save(&dir, fixture(3)).unwrap();
        assert_eq!(load(&path).unwrap().unwrap(), [fixture(1), fixture(3)]);
        fs::write(&path, b"broken").unwrap();
        fs::write(dir.join("practice.bak"), b"bad").unwrap();
        assert!(save(&dir, fixture(4)).is_err());
        assert_eq!(fs::read(path).unwrap(), b"broken");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn v2_append_preserves_legacy_row_bytes_backup_and_csv_fields() {
        let dir = std::env::temp_dir().join(format!("practice-v2-{}", clock()));
        fs::create_dir(&dir).unwrap();
        let old = Row {
            id: 1_709_164_800_000_000_000,
            fields: [
                "1709164800000",
                "Attempt review",
                "Пьеса",
                "Завершено",
                "100",
                "Лёгкий",
                "Лёгкий",
                "c572c54b57c09519e86625c9e0fbd3d0a941cf054d70bc9a5dc8d3e8a772da34",
                "0",
                "238140",
                "0",
                "1",
                "8",
                "6",
                "0",
                "0",
                "2",
                "0",
                "600",
                "6",
                "75.00",
                "C",
                "original summary",
            ]
            .map(str::to_owned)
            .to_vec(),
        };
        let original = encode(std::slice::from_ref(&old)).unwrap();
        let path = dir.join("practice.pnh");
        fs::write(&path, &original).unwrap();
        let binding = plan::Binding {
            source: [1; 32],
            project: [2; 32],
            input: plan::input_identity(0, &crate::keys::Mapping::Studio.record_keys(), None),
            calibration: None,
            range: 0..238_140,
            fragment: false,
            hints: true,
        };
        let plan = binding.encode(100, 1, 1, Some((0.0, 0)), &[false, true]);
        let identity = hex(&sha256(&plan));
        let mut fields = old.fields.clone();
        fields.remove(7);
        fields.remove(0);
        let mut journal = Journal::open(dir.clone(), || {}).unwrap();
        journal.append(fields, plan).unwrap();
        journal.export().unwrap();
        journal.close();
        let current = fs::read(&path).unwrap();
        assert_eq!(
            &current[..original.len() - 32],
            &original[..original.len() - 32]
        );
        assert_eq!(fs::read(dir.join("practice.bak")).unwrap(), original);
        let rows = decode(&current).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], old);
        assert!(rows[1].id > old.id);
        assert_eq!(rows[1].fields[7], identity);
        assert_ne!(rows[1].fields[7], rows[0].fields[7]);
        let csv_path = fs::read_dir(&dir)
            .unwrap()
            .map(Result::unwrap)
            .find(|entry| entry.path().extension().is_some_and(|ext| ext == "csv"))
            .unwrap()
            .path();
        let exported = fs::read_to_string(csv_path).unwrap();
        assert_eq!(exported, csv(&rows));
        assert!(
            exported.ends_with(
                csv(std::slice::from_ref(&old))
                    .split_once("\r\n")
                    .unwrap()
                    .1
            )
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn abandoned_stage_and_busy_writer_cannot_replace_a_valid_history() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("writer-{}", clock()));
        save(&dir, fixture(1)).unwrap();
        let stage = dir.join("practice-0.writing");
        fs::write(&stage, b"incomplete").unwrap();
        let lease = fs::OpenOptions::new()
            .write(true)
            .share_mode(0)
            .open(dir.join("practice.lock"))
            .unwrap();
        assert_eq!(save(&dir, fixture(2)), Err(BUSY));
        drop(lease);
        save(&dir, fixture(2)).unwrap();
        let history = load(&dir.join("practice.pnh")).unwrap().unwrap();
        assert_eq!(history, [fixture(1), fixture(2)]);
        assert_eq!(fs::read(stage).unwrap(), b"incomplete");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn preview_is_readable_when_notified_even_after_a_validation_error() {
        let dir = std::env::temp_dir().join(format!("preview-wake-{}", clock()));
        let (wake, signal) = mpsc::channel();
        let mut journal = Journal::open(dir.clone(), move || wake.send(()).unwrap()).unwrap();
        let timeout = std::time::Duration::from_secs(5);
        journal.request_clear(None).unwrap();
        signal.recv_timeout(timeout).unwrap();
        let (pending, reply) = journal.poll();
        assert!(!pending && matches!(reply, Some(Ok(Update::Confirm(1, Err(_), _)))));
        save(&dir, fixture(1)).unwrap();
        journal.request_clear(None).unwrap();
        signal.recv_timeout(timeout).unwrap();
        let (pending, reply) = journal.poll();
        assert!(!pending && matches!(reply, Some(Ok(Update::Confirm(2, Ok(_), _)))));
        assert!(matches!(journal.poll(), (false, None)));
        journal.close();
        assert!(signal.try_recv().is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn superseded_preview_does_not_approve_or_reject_the_next_request() {
        let (tx, jobs) = mpsc::sync_channel(2);
        let (done, rx) = mpsc::channel();
        let mut journal = Journal {
            tx,
            rx,
            worker: thread::spawn(|| {}),
            pending: 0,
            last_id: 0,
            preview_id: 0,
        };
        assert!(!journal.busy());
        journal.request_clear(None).unwrap();
        journal.request_clear(None).unwrap();
        assert!(journal.busy());
        let Job::Preview(first) = jobs.recv().unwrap() else {
            panic!();
        };
        let Job::Preview(second) = jobs.recv().unwrap() else {
            panic!();
        };
        assert_ne!(first, second);
        done.send(Ok(Update::Confirm(first, Err(BAD), Instant::now())))
            .unwrap();
        assert!(journal.busy());
        let (pending, reply) = journal.poll();
        assert!(pending && reply.is_none());
        assert!(journal.busy());
        done.send(Ok(Update::Confirm(second, Err(IO), Instant::now())))
            .unwrap();
        assert!(journal.busy());
        let (pending, reply) = journal.poll();
        assert!(!pending && matches!(reply, Some(Ok(Update::Confirm(_, Err(IO), _)))));
        assert!(!journal.busy());
        journal.close();
    }

    #[test]
    fn clear_is_bound_to_both_snapshots_and_never_erases_a_newer_attempt() {
        let dir = std::env::temp_dir().join(format!("clear-{}", clock()));
        let main = dir.join("practice.pnh");
        let backup = dir.join("practice.bak");
        save(&dir, fixture(1)).unwrap();
        let stale = preview(&dir).unwrap();
        let payload = fs::read(&main).unwrap();
        assert_eq!(stale.current, Some(sha256(&payload[..payload.len() - 32])));
        save(&dir, fixture(2)).unwrap();
        assert!(clear(&dir, stale).is_err());
        let token = preview(&dir).unwrap();
        fs::write(&backup, encode(&[fixture(7)]).unwrap()).unwrap();
        assert!(clear(&dir, token).is_err());
        assert_eq!(load(&main).unwrap().unwrap(), [fixture(1), fixture(2)]);
        let token = preview(&dir).unwrap();
        fs::write(&backup, b"bad").unwrap();
        assert!(clear(&dir, token).is_err());
        assert!(preview(&dir).is_err());
        assert_eq!(fs::read(&backup).unwrap(), b"bad");
        fs::write(&backup, encode(&[fixture(1)]).unwrap()).unwrap();
        let other = dir.join("neon-performance-results3187.json");
        fs::write(&other, b"untouched").unwrap();
        clear(&dir, preview(&dir).unwrap()).unwrap();
        assert_eq!(load(&main).unwrap(), Some(vec![]));
        assert_eq!(load(&backup).unwrap(), Some(vec![]));
        assert!(preview(&dir).is_err());
        fs::write(&main, b"bad").unwrap();
        save(&dir, fixture(3)).unwrap();
        assert_eq!(load(&main).unwrap().unwrap(), [fixture(3)]);
        assert_eq!(fs::read(other).unwrap(), b"untouched");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clear_handles_a_single_file_without_inventing_a_second_one() {
        let dir = std::env::temp_dir().join(format!("clear-one-{}", clock()));
        fs::create_dir(&dir).unwrap();
        for name in ["practice.bak", "practice.pnh"] {
            let path = dir.join(name);
            fs::write(&path, encode(&[fixture(1)]).unwrap()).unwrap();
            let token = preview(&dir).unwrap();
            clear(&dir, token).unwrap();
            assert!(clear(&dir, token).is_err());
            assert_eq!(load(&path).unwrap(), Some(vec![]));
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn queue_writes_before_export_and_drains_on_shutdown() {
        let dir = std::env::temp_dir().join(format!("history-{}", clock()));
        let mut journal = Journal::open(dir.clone(), || {}).unwrap();
        let fields = vec!["Пьеса".into(); HEADER.split(';').count() - 3];
        journal.append(fields, vec![1, 2]).unwrap();
        journal.export().unwrap();
        journal.close();
        let path = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .find(|p| p.extension().is_some_and(|ext| ext == "csv"))
            .unwrap();
        let content = fs::read_to_string(path).unwrap();
        assert!(content.contains(&hex(&sha256(&[1, 2]))));
        assert_eq!(content.lines().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
