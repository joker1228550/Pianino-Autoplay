//! A studio session is independent from the queue. Only identities and a
//! source position are persisted here. There are no paths or playback flags.
//! A captured Continue row and "restore latest" have different identities.
//! This model only prepares a document. The caller owns the actual transition.
use crate::{
    library::{Id, Library, Song},
    notes::Book,
    queue::transaction::{Scope, sync_directory},
};
use pianino_midi::project_file::sha256;
use pianino_preview::RATE;
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

#[path = "session/attempt_review.rs"]
pub(crate) mod attempt_review;
#[path = "session/attempts.rs"]
pub(crate) mod attempts;
#[path = "session/view.rs"]
pub(crate) mod view;

#[cfg(test)]
#[path = "session/tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: Id,
    pub digest: [u8; 32],
    pub frame: u64,
}

pub struct Ready {
    pub song: Song,
    pub book: Book,
    pub frame: u64,
}

#[derive(Clone, Copy)]
pub enum Request {
    Latest,
    Displayed(Choice),
}

impl Request {
    pub fn resolve(self, latest: Option<Choice>) -> Option<Choice> {
        match self {
            Self::Displayed(shown) => Some(shown),
            Self::Latest => latest,
        }
    }
}

impl Choice {
    /// Encode only an explicitly confirmed choice for a newly constructed,
    /// inactive recovery tree. Its outer publication owns the readiness
    /// receipt; live session updates must still go through Store::save.
    #[allow(dead_code)]
    pub(crate) fn detached_session_bytes(self) -> Result<Vec<u8>, String> {
        Ok(State {
            opened: Some(self),
            draft: None,
        }
        .encode()?)
    }

    // The standalone recovery CLI retains this String-returning entry point;
    // the Studio reader uses prepare_with to retain typed cancellation.
    #[allow(dead_code)]
    pub fn prepare(
        self,
        library: &Library,
        read: impl FnOnce(&Path) -> Result<(Book, [u8; 32]), String>,
    ) -> Result<Ready, String> {
        self.prepare_with(library, read)
    }

    /// Keep a caller's explicit cancellation distinct from an ordinary
    /// source or saved-position failure, without classifying message text.
    pub(crate) fn prepare_with<E: From<&'static str>>(
        self,
        library: &Library,
        read: impl FnOnce(&Path) -> Result<(Book, [u8; 32]), E>,
    ) -> Result<Ready, E> {
        // A relocation is allowed. Re-read the path belonging to the original
        // ID, and verify the digest of the exact bytes used by the reader.
        let song = library
            .songs()
            .iter()
            .find(|s| s.id == self.id && s.digest == self.digest)
            .ok_or("Сохранённая запись недоступна или изменилась.")?;
        let (book, digest) = read(&song.path)?;
        if digest != self.digest {
            return Err("Содержимое композиции изменилось после сохранения сеанса.".into());
        }
        let duration = book.project.song().duration_us;
        if u128::from(self.frame) * 1_000_000 > u128::from(duration) * u128::from(RATE) {
            return Err("Сохранённая позиция находится за концом композиции.".into());
        }
        Ok(Ready {
            song: song.clone(),
            book,
            frame: self.frame,
        })
    }
}

/// Digest of a protected project in the version store, and the optional
/// library association of its source (which may have a different digest).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    pub digest: [u8; 32],
    pub link: Option<(Id, [u8; 32])>,
}

const MAGIC: &[u8; 8] = b"PNSTUD01";
const OPENED: u8 = 1;
const DRAFT: u8 = 2;
const LINK: u8 = 4;
const MAX_BYTES: usize = MAGIC.len() + 1 + (8 + 32 + 8) + 32 + (8 + 32) + 32;
const BAD: &str = "Данные сеанса повреждены или имеют неизвестную версию.";
const IO: &str = "Проверьте доступ к папке сеанса и свободное место.";
const CONFLICT: &str = "Сеанс изменился в другом окне. Откройте его заново.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct State {
    opened: Option<Choice>,
    draft: Option<Pin>,
}

impl State {
    // Only nonempty states are published. An empty profile has no session file.
    fn encode(self) -> Result<Vec<u8>, &'static str> {
        if self == Self::default()
            || self.opened.is_some_and(|s| s.id == 0)
            || self
                .draft
                .and_then(|p| p.link)
                .is_some_and(|(id, _)| id == 0)
        {
            return Err(BAD);
        }
        let mut bytes = MAGIC.to_vec();
        let mut flags = 0;
        bytes.push(0);
        if let Some(song) = self.opened {
            flags |= OPENED;
            bytes.extend(song.id.to_le_bytes());
            bytes.extend(song.digest);
            bytes.extend(song.frame.to_le_bytes());
        }
        if let Some(pin) = self.draft {
            flags |= DRAFT;
            bytes.extend(pin.digest);
            if let Some((id, digest)) = pin.link {
                flags |= LINK;
                bytes.extend(id.to_le_bytes());
                bytes.extend(digest);
            }
        }
        bytes[MAGIC.len()] = flags;
        bytes.extend(sha256(&bytes));
        Ok(bytes)
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        fn take<const N: usize>(raw: &mut &[u8]) -> Option<[u8; N]> {
            let (field, tail) = raw.split_first_chunk()?;
            *raw = tail;
            Some(*field)
        }
        fn id(raw: &mut &[u8]) -> Option<u64> {
            let id = u64::from_le_bytes(take(raw)?);
            (id != 0).then_some(id)
        }
        let (payload, digest) = bytes.split_last_chunk::<32>()?;
        if bytes.len() > MAX_BYTES || sha256(payload) != *digest {
            return None;
        }
        let (&flags, mut raw) = payload.strip_prefix(MAGIC)?.split_first()?;
        if flags == 0
            || flags & !(OPENED | DRAFT | LINK) != 0
            || flags & LINK != 0 && flags & DRAFT == 0
        {
            return None;
        }
        let mut state = Self::default();
        if flags & OPENED != 0 {
            state.opened = Some(Choice {
                id: id(&mut raw)?,
                digest: take(&mut raw)?,
                frame: u64::from_le_bytes(take(&mut raw)?),
            });
        }
        if flags & DRAFT != 0 {
            state.draft = Some(Pin {
                digest: take(&mut raw)?,
                link: if flags & LINK != 0 {
                    Some((id(&mut raw)?, take(&mut raw)?))
                } else {
                    None
                },
            });
        }
        raw.is_empty().then_some(state)
    }
}

fn read(path: &Path) -> Result<State, &'static str> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= MAX_BYTES as u64 => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if m.file_attributes() & 0x400 != 0 {
                    return Err(BAD);
                }
            }
        }
        Ok(_) => return Err(BAD),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(State::default()),
        Err(_) => return Err(IO),
    }
    let mut bytes = Vec::with_capacity(MAX_BYTES);
    File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| IO)?;
    State::decode(&bytes).ok_or(BAD)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    path: PathBuf,
    state: State,
}

impl Store {
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        let path = dir.join("studio.pns");
        let state = read(&path)?;
        Ok(Self { path, state })
    }

    #[allow(dead_code)]
    pub fn interrupted_notice(&self) -> Option<&'static str> {
        Scope::Studio(MAX_BYTES).notice(&self.path.with_extension("pns.writing"))
    }

    pub fn opened(&self) -> Option<Choice> {
        self.state.opened
    }

    pub fn draft(&self) -> Option<Pin> {
        self.state.draft
    }

    /// An idle snapshot belongs to the session revision captured when its
    /// writer started. A later refresh or document switch must win, even when
    /// the bytes on disk now agree with the newly adopted in-memory revision.
    /// This changes only the recovery choice, never the saved playback cue.
    pub fn save_checkpoint(&mut self, expected: &Self, draft: Pin) -> Result<(), String> {
        if self != expected {
            return Err(CONFLICT.into());
        }
        self.save(None, Some(draft))
    }

    /// Cancel only the pending recovery choice that this owner published or
    /// explicitly restored. A refreshed or foreign revision always wins.
    /// Historical version payloads and the saved playback cue stay intact.
    pub fn retire_checkpoint(&mut self, expected: &Self, draft: Pin) -> Result<bool, String> {
        if self != expected || self.state.draft != Some(draft) {
            return Ok(false);
        }
        self.replace(State {
            opened: self.state.opened,
            draft: None,
        })?;
        Ok(true)
    }

    /// None means keep the previous value. For instance, closing another
    /// document must not discard the draft protected at the last switch.
    pub fn save(&mut self, opened: Option<Choice>, draft: Option<Pin>) -> Result<(), String> {
        let next = State {
            opened: opened.or(self.state.opened),
            draft: draft.or(self.state.draft),
        };
        self.replace(next)
    }

    fn replace(&mut self, next: State) -> Result<(), String> {
        let verify = || {
            if read(&self.path)? == self.state {
                Ok(())
            } else {
                Err(CONFLICT)
            }
        };
        if next == self.state {
            return verify().map_err(Into::into);
        }
        // An explicitly cancelled, standalone pending edit may leave no
        // session fields. Retire the owned pointer under the same stage
        // exclusion and revision check instead of publishing an empty record.
        let empty = next == State::default();
        let bytes = if empty { Vec::new() } else { next.encode()? };
        verify()?;
        let parent = self.path.parent().ok_or(IO)?;
        fs::create_dir_all(parent).map_err(|_| IO)?;
        let scope = Scope::Studio(MAX_BYTES);
        let map = |error| scope.error(error);
        let _lease = scope.acquire(parent).map_err(map)?;
        verify()?;
        let stage = self.path.with_extension("pns.writing");
        scope.preserve(parent, &stage).map_err(map)?;
        let pending = scope.pending(&stage).map_err(map)?;
        let new = self.state == State::default();
        let result = (|| {
            pending.write(&bytes).map_err(map)?;
            verify()?;
            pending.verify(&bytes).map_err(map)?;
            if !new
                && fs::metadata(&self.path)
                    .map_err(|_| IO)?
                    .permissions()
                    .readonly()
            {
                return Err(IO);
            }
            if empty {
                fs::remove_file(&self.path).map_err(|_| IO)?;
                // Retirement is already authoritative.
                let _ = sync_directory(parent);
                Ok(())
            } else {
                pending.publish(&self.path, new).map_err(map)
            }
        })();
        pending.retire_matching(&bytes);
        result?;
        self.state = next;
        Ok(())
    }
}
