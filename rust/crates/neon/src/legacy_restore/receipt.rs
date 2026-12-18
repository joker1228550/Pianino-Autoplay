//! A bounded local ledger of explicit restorations. It never supplies paths.
//! The immutable archive and deterministic project digest independently bind
//! every row; an interrupted post-index write is repaired from those digests.
use crate::catalog_destination::{files::ReadSet, mapping::digest};
use pianino_midi::project_file::sha256;
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const NAME: &str = "legacy-restored.v1";
const LIMIT: u64 = 3 * 1024 * 1024;
const HEADER: &str = "PIANINO-LEGACY-RESTORED-1";
const BAD: &str = "Журнал восстановления прежних ID повреждён или относится к другому архиву.";
const CHANGED: &str = "Журнал восстановления изменился. Обновите просмотр прежней корзины.";
const IO: &str = "Не удалось сохранить журнал восстановления прежних ID.";
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub native: u64,
    pub source: [u8; 32],
    pub project: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ledger {
    pub archive: [u8; 32],
    pub rows: BTreeMap<String, Binding>,
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Ledger {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if self.rows.len() > 10_000 {
            return Err(BAD.into());
        }
        let mut native = HashSet::new();
        let mut projects = HashSet::new();
        let mut body = format!(
            "{HEADER}\narchive.sha256={}\nentries={}\n",
            hex(&self.archive),
            self.rows.len()
        );
        for (legacy, row) in &self.rows {
            if !id(legacy)
                || row.native == 0
                || !native.insert(row.native)
                || !projects.insert(row.project)
            {
                return Err(BAD.into());
            }
            body.push_str(&format!(
                "song={legacy};native={};source.sha256={};project.sha256={}\n",
                row.native,
                hex(&row.source),
                hex(&row.project)
            ));
        }
        let hash = sha256(body.as_bytes());
        body.push_str(&format!("sha256={}\n", hex(&hash)));
        if body.len() as u64 > LIMIT {
            return Err(BAD.into());
        }
        Ok(body.into_bytes())
    }

    fn parse(bytes: &[u8], archive: [u8; 32]) -> Result<Self, String> {
        if bytes.len() as u64 > LIMIT {
            return Err(BAD.into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| BAD)?;
        let mut lines = text.lines();
        if lines.next() != Some(HEADER)
            || lines.next() != Some(format!("archive.sha256={}", hex(&archive)).as_str())
        {
            return Err(BAD.into());
        }
        let count: usize = lines
            .next()
            .and_then(|s| s.strip_prefix("entries="))
            .and_then(|s| s.parse().ok())
            .ok_or(BAD)?;
        if count > 10_000 {
            return Err(BAD.into());
        }
        let mut rows = BTreeMap::new();
        for _ in 0..count {
            let row = lines
                .next()
                .and_then(|s| s.strip_prefix("song="))
                .ok_or(BAD)?;
            let (legacy, row) = row.split_once(";native=").ok_or(BAD)?;
            let (native, row) = row.split_once(";source.sha256=").ok_or(BAD)?;
            let (source, project) = row.split_once(";project.sha256=").ok_or(BAD)?;
            let row = Binding {
                native: native.parse().map_err(|_| BAD)?,
                source: digest(source)?,
                project: digest(project)?,
            };
            if rows.insert(legacy.into(), row).is_some() {
                return Err(BAD.into());
            }
        }
        let result = Self { archive, rows };
        // Also binds the final checksum, field order, canonical integers,
        // exact line endings and absence of any extra rows.
        if result.encode()? != bytes {
            return Err(BAD.into());
        }
        Ok(result)
    }
}

pub(super) struct Store {
    path: PathBuf,
    previous: Option<Vec<u8>>,
    pub ledger: Ledger,
}

impl Store {
    pub fn read(directory: &Path, archive: [u8; 32], files: &mut ReadSet) -> Result<Self, String> {
        let path = directory.join(NAME);
        let previous = files.optional(&path, LIMIT).map_err(|_| BAD)?;
        let ledger = match &previous {
            Some(bytes) => Ledger::parse(bytes, archive)?,
            None => Ledger {
                archive,
                rows: BTreeMap::new(),
            },
        };
        Ok(Self {
            path,
            previous,
            ledger,
        })
    }

    fn verify(&self) -> Result<(), String> {
        if ReadSet::default()
            .optional(&self.path, LIMIT)
            .map_err(|_| CHANGED)?
            != self.previous
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub fn save(&self, next: &Ledger) -> Result<(), String> {
        if next.archive != self.ledger.archive {
            return Err(BAD.into());
        }
        let bytes = next.encode()?;
        if self.previous.as_ref() == Some(&bytes) {
            return self.verify();
        }
        let _owner = super::owner::Owner::acquire(self.path.parent().ok_or(IO)?)?;
        self.verify()?;
        let mut options = File::options();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // A killed writer may leave a partial stage. It is inert and belongs
        // to that attempt: never delete or reuse it. The OS lease, rather than
        // a persistent stage filename, serializes all cooperating writers.
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| IO)?
            .as_nanos();
        let mut created = None;
        for _ in 0..64 {
            let stage = self.path.with_file_name(format!(
                "legacy-restored.v1-{stamp:x}-{:x}-{:x}.writing",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match options.open(&stage) {
                Ok(file) => {
                    created = Some((stage, file));
                    break;
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(IO.into()),
            }
        }
        let (stage, mut file) = created.ok_or(IO)?;
        let result = (|| {
            file.write_all(&bytes)
                .and_then(|_| file.sync_all())
                .map_err(|_| IO)?;
            drop(file);
            self.verify()?;
            if self.previous.is_none() {
                fs::hard_link(&stage, &self.path).map_err(|_| IO)?;
            } else {
                if fs::metadata(&self.path)
                    .map_err(|_| IO)?
                    .permissions()
                    .readonly()
                {
                    return Err(IO.into());
                }
                fs::rename(&stage, &self.path).map_err(|_| IO)?;
            }
            Ok(())
        })();
        if result.is_err() || self.previous.is_none() {
            let _ = fs::remove_file(stage);
        }
        result
    }
}
