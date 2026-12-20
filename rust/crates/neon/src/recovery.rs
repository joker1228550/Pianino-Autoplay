//! Local version history. Each file contains one bounded, checksummed header
//! followed by an unmodified Pianino project. Only the header is read when
//! browsing. Identifiers are relative to the store, never user-supplied paths.
use pianino_midi::project_file::{sha256, writing::MAX_BYTES};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "recovery/checkpoint.rs"]
#[cfg(any(windows, test))]
pub(crate) mod checkpoint;
#[path = "recovery/preview.rs"]
pub mod preview;
#[path = "recovery/view.rs"]
pub(crate) mod view;

const MAGIC: &[u8; 8] = b"PNRCOV01";
const TITLE_LIMIT: usize = 4096;
const PREFIX: usize = 8 + 8 + 8 + 4 + 1 + 32 + 2;
const BAD: &str = "Версия повреждена или была заменена. Выберите другую версию.";
const ACCESS: &str = "Не удалось открыть историю. Проверьте доступ к папке версий.";
const WRITE: &str = "Не удалось сохранить версию. Проверьте папку и свободное место.";
const MISSING: &str = "Версия недоступна. Обновите список версий.";
static WRITER: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Reason {
    Idle = 1,
    Switch = 2,
    Close = 3,
    Manual = 4,
    Restore = 5,
}
impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Автосохранение",
            Self::Switch => "Перед сменой",
            Self::Close => "Перед закрытием",
            Self::Manual => "Вручную",
            Self::Restore => "До восстановления",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub reason: Reason,
    pub timestamp_ms: u64,
    serial: u64,
    size: usize,
    pub(crate) digest: [u8; 32],
}

impl Entry {
    pub(crate) fn name(&self) -> String {
        format!("pn-{:016x}.pnversion", self.serial)
    }
    fn header(&self) -> Vec<u8> {
        let mut h = Vec::with_capacity(PREFIX + self.title.len() + 32);
        h.extend(MAGIC);
        h.extend(self.serial.to_le_bytes());
        h.extend(self.timestamp_ms.to_le_bytes());
        h.extend((self.size as u32).to_le_bytes());
        h.push(self.reason as u8);
        h.extend(self.digest);
        h.extend((self.title.len() as u16).to_le_bytes());
        h.extend(self.title.as_bytes());
        h.extend(sha256(&h));
        h
    }
    fn read(file: &mut File) -> Option<Self> {
        let mut h = vec![0; PREFIX];
        file.read_exact(&mut h).ok()?;
        if &h[..8] != MAGIC {
            return None;
        }
        let serial = u64::from_le_bytes(h[8..16].try_into().ok()?);
        let timestamp_ms = u64::from_le_bytes(h[16..24].try_into().ok()?);
        let size = u32::from_le_bytes(h[24..28].try_into().ok()?) as usize;
        let reason = match h[28] {
            1 => Reason::Idle,
            2 => Reason::Switch,
            3 => Reason::Close,
            4 => Reason::Manual,
            5 => Reason::Restore,
            _ => return None,
        };
        let digest = h[29..61].try_into().ok()?;
        let len = u16::from_le_bytes(h[61..].try_into().ok()?) as usize;
        if !(1..=MAX_BYTES).contains(&size) || !(1..=TITLE_LIMIT).contains(&len) {
            return None;
        }
        h.resize(PREFIX + len, 0);
        file.read_exact(&mut h[PREFIX..]).ok()?;
        let mut checksum = [0; 32];
        file.read_exact(&mut checksum).ok()?;
        if checksum != sha256(&h) {
            return None;
        }
        let title = std::str::from_utf8(&h[PREFIX..]).ok()?;
        if title.chars().any(char::is_control) {
            return None;
        }
        Some(Self {
            title: title.into(),
            reason,
            timestamp_ms,
            serial,
            size,
            digest,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn list(&self) -> Result<Vec<Entry>, String> {
        let files = match fs::read_dir(&self.dir) {
            Ok(files) => files,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(ACCESS.into()),
        };
        let mut entries = Vec::new();
        for item in files {
            let item = item.map_err(|_| ACCESS)?;
            let name = item.file_name();
            if name
                .to_str()
                .is_some_and(|n| n.starts_with("pn-") && n.ends_with(".pnversion"))
                && item.file_type().is_ok_and(|t| t.is_file())
                && let Ok(mut file) = File::open(item.path())
                && let Some(entry) = Entry::read(&mut file)
                && name == std::ffi::OsStr::new(&entry.name())
            {
                entries.push(entry);
            }
        }
        entries.sort_unstable_by_key(|e| std::cmp::Reverse(e.serial));
        Ok(entries)
    }

    fn open(&self, entry: &Entry) -> Result<File, String> {
        let path = self.dir.join(entry.name());
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return Err(MISSING.into());
        }
        let mut file = File::open(path).map_err(|_| MISSING)?;
        if Entry::read(&mut file).as_ref() != Some(entry)
            || file.metadata().map_err(|_| MISSING)?.len()
                != (PREFIX + entry.title.len() + 32 + entry.size) as u64
        {
            return Err(BAD.into());
        }
        Ok(file)
    }

    pub fn load(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        let mut file = self.open(entry)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(entry.size)
            .map_err(|_| "Недостаточно памяти для открытия версии")?;
        bytes.resize(entry.size, 0);
        file.read_exact(&mut bytes).map_err(|_| BAD)?;
        if sha256(&bytes) != entry.digest {
            return Err(BAD.into());
        }
        Ok(bytes)
    }

    // Do not trust a matching header alone. Compare in bounded chunks so
    // an unchanged large project does not require a second full allocation.
    fn matches(&self, entry: &Entry, data: &[u8]) -> bool {
        if entry.size != data.len() {
            return false;
        }
        let Ok(mut file) = self.open(entry) else {
            return false;
        };
        let mut buffer = [0; 16 * 1024];
        data.chunks(buffer.len()).all(|chunk| {
            let part = &mut buffer[..chunk.len()];
            file.read_exact(part).is_ok() && part == chunk
        })
    }

    pub fn put(&self, data: &[u8], reason: Reason, title: &str) -> Result<Entry, String> {
        if !(1..=MAX_BYTES).contains(&data.len()) {
            return Err("Недопустимый размер версии проекта".into());
        }
        let title = if title.trim().is_empty() {
            "Без названия"
        } else {
            title
        };
        if title.len() > TITLE_LIMIT || title.chars().any(char::is_control) {
            return Err("Проверьте название версии".into());
        }
        let digest = sha256(data);
        let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
        fs::create_dir_all(&self.dir).map_err(|_| WRITE)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| WRITE)?;
        let mut next = Entry {
            title: title.into(),
            reason,
            timestamp_ms: now.as_millis() as u64,
            serial: now.as_millis() as u64,
            size: data.len(),
            digest,
        };
        // Allocate in publication order, even for equal or receding clocks.
        // A competing process can claim a slot first. Recheck on collision.
        for _ in 0..64 {
            let entries = self.list()?;
            if let Some(last) = entries.first() {
                // A manual copy must never inherit automatic expiry. Nor may
                // the last state before a switch rely on a short-lived idle copy.
                if (reason == last.reason || reason == Reason::Idle)
                    && last.title == title
                    && last.digest == digest
                    && self.matches(last, data)
                {
                    return Ok(last.clone());
                }
                next.serial = next.serial.max(last.serial.checked_add(1).ok_or(WRITE)?);
            }
            match self.publish(&next, data, now.as_nanos()) {
                Ok(()) => {
                    self.prune(&entries, reason);
                    return Ok(next);
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                    next.serial = next.serial.checked_add(1).ok_or(WRITE)?;
                }
                Err(_) => return Err(WRITE.into()),
            }
        }
        Err(WRITE.into())
    }

    fn publish(&self, entry: &Entry, data: &[u8], stamp: u128) -> io::Result<()> {
        let path = self.dir.join(entry.name());
        let stage = path.with_extension(format!("{}-{stamp}.writing", std::process::id()));
        let mut options = File::options();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&stage)?;
        let write = (|| {
            file.write_all(&entry.header())?;
            file.write_all(data)?;
            file.sync_all()
        })();
        drop(file);
        let result = write.and_then(|()| fs::hard_link(&stage, path));
        let _ = fs::remove_file(stage);
        result
    }

    fn prune(&self, previous: &[Entry], reason: Reason) {
        // The new version occupies one place. Only retire an older file
        // after publication, and only if its identity still matches.
        let keep = match reason {
            Reason::Manual => return,
            Reason::Idle => 8,
            _ => 16,
        };
        let same_group = |e: &&Entry| {
            e.reason != Reason::Manual && (e.reason == Reason::Idle) == (reason == Reason::Idle)
        };
        for old in previous.iter().filter(same_group).skip(keep - 1) {
            if self.open(old).is_ok() {
                let _ = fs::remove_file(self.dir.join(old.name()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Reason::*;
    // Every test owns its own directory even if two builds run together.
    fn temp(case: &str) -> Store {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Store::new(std::env::temp_dir().join(format!("pn-{case}-{}-{stamp}", std::process::id())))
    }

    #[test]
    fn history_survives_relocation_and_keeps_a_large_unicode_project() {
        let s = temp("move");
        assert!(s.list().unwrap().is_empty() && !s.dir.exists());
        assert!(s.put(&[], Manual, "Пусто").is_err());
        assert!(s.put(b"a", Idle, &"Я".repeat(TITLE_LIMIT)).is_err());
        assert!(s.put(b"a", Idle, "Две\nстроки").is_err());
        let original = include_bytes!("../../../fixtures/p06-dusk.pianino");
        let name = "Тема 🎹 / е\u{301} «Вступление»";
        let a = s.put(original, Manual, name).unwrap();
        let large = "🎹".repeat(500_000);
        let b = s.put(large.as_bytes(), Switch, "未完成").unwrap();
        let moved = temp("Перенос");
        fs::rename(&s.dir, &moved.dir).unwrap();
        assert!(s.load(&a).is_err());
        assert_eq!(moved.list().unwrap(), [b.clone(), a.clone()]);
        assert_eq!(moved.load(&a).unwrap(), original);
        assert_eq!(moved.load(&b).unwrap(), large.as_bytes());
        assert_eq!(a.title, name);
        assert!(a.timestamp_ms > 0 && !a.reason.label().is_empty());
        fs::remove_dir_all(&moved.dir).unwrap();
    }

    #[test]
    fn invalid_files_do_not_hide_valid_ones_or_suppress_repairs() {
        let s = temp("damage");
        let good = s.put(b"old", Manual, "A").unwrap();
        let bad = s.put(b"new", Idle, "B").unwrap();
        let path = s.dir.join(bad.name());
        let mut bytes = fs::read(&path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&path, &bytes).unwrap();
        assert_eq!(s.list().unwrap()[0], bad);
        assert!(s.load(&bad).is_err());
        let repaired = s.put(b"new", Idle, "B").unwrap();
        assert_ne!(bad, repaired);
        assert_eq!(s.load(&repaired).unwrap(), b"new");
        bytes.truncate(bytes.len() - 1);
        fs::write(&path, &bytes).unwrap();
        assert!(s.load(&bad).is_err());
        bytes[28] = Manual as u8;
        fs::write(&path, &bytes).unwrap();
        assert_eq!(s.list().unwrap(), [repaired, good.clone()]);
        assert_eq!(s.load(&good).unwrap(), b"old");
        assert!(s.publish(&good, b"new", 0).is_err());
        assert_eq!(s.load(&good).unwrap(), b"old");
        let blocked = Store::new(path.clone());
        assert!(blocked.list().is_err());
        assert!(blocked.put(b"x", Idle, "x").is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_dir_all(&s.dir).unwrap();
    }

    #[test]
    fn rotation_respects_manual_and_transition_versions_and_unrelated_files() {
        let s = temp("keep");
        let a = s.put(b"p", Idle, "Тема").unwrap();
        assert_eq!(s.put(b"p", Idle, "Тема").unwrap(), a);
        let b = s.put(b"p", Close, "Тема").unwrap();
        assert_ne!(b, a);
        let c = s.put(b"p", Manual, "Тема").unwrap();
        assert_ne!(c, b);
        assert_eq!(s.put(b"p", Idle, "Тема").unwrap(), c);
        let d = s.put(b"p", Manual, "Второе имя").unwrap();
        assert_ne!(d, c);
        let stray = s.dir.join("pn-0000000000000000.pnversion");
        let stage = s.dir.join("pn-other.writing");
        let original = fs::read(s.dir.join(a.name())).unwrap();
        fs::write(&stray, &original).unwrap();
        fs::write(&stage, b"unfinished").unwrap();
        for i in 0..23 {
            s.put(&[i], [Close, Switch, Restore][i as usize % 3], "B")
                .unwrap();
        }
        for i in 0..17 {
            s.put(&[i], Idle, "A").unwrap();
        }
        let all = s.list().unwrap();
        assert_eq!(all.len(), 8 + 16 + 2);
        assert_eq!(&all[24..], &[d, c]);
        for (range, stop) in [(0..8, 16), (8..24, 22)] {
            for (i, entry) in all[range].iter().enumerate() {
                assert_eq!(s.load(entry).unwrap(), [stop - i as u8]);
            }
        }
        assert!(s.load(&a).is_err() && s.load(&b).is_err());
        assert_eq!(fs::read(stray).unwrap(), original);
        assert_eq!(fs::read(stage).unwrap(), b"unfinished");
        fs::remove_dir_all(&s.dir).unwrap();
    }

    #[test]
    fn competing_writers_do_not_replace_one_another() {
        let s = temp("race");
        std::thread::scope(|scope| {
            for n in 1..=12 {
                let store = &s;
                scope.spawn(move || {
                    let data = [n; 1024];
                    let e = store.put(&data, Manual, "Тема").unwrap();
                    assert_eq!(store.load(&e).unwrap(), data);
                });
            }
        });
        assert_eq!(s.list().unwrap().len(), 12);
        assert_eq!(fs::read_dir(&s.dir).unwrap().count(), 12);
        fs::remove_dir_all(&s.dir).unwrap();
    }
}
