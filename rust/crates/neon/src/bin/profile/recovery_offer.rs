//! Explicit, detached preservation of legacy last-session documents and a
//! possible playlist resume choice. No studio.pns, executable command,
//! queue, search string, source path or unknown JSON is transferred.
use super::{destination, first_start, hex, native, probe, revision_check};
use crate::{State, bundle, checked_path, profile_manifest::disk, state, verify};
use pianino_midi::{Project, project_file::sha256};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

const BAD: &str = "Предложение восстановления повреждено или устарело.";
const HEADER: &str = "PIANINO-RECOVERY-OFFER-1";
const MARKER: &str = "recovery.manifest";
const LIMIT: u64 = 16 * 1024 * 1024;
const MANIFEST_LIMIT: u64 = 4096;
type Result<T> = std::result::Result<T, String>;
type Digest = [u8; 32];

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "legacy-recovery"),
        limit,
    )?)
}

fn optional(path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
    match state(path) {
        State::Missing => Ok(None),
        State::File(n) if n <= limit => read(path, limit).map(Some),
        _ => Err("Файл восстановления недоступен, перенаправлен или слишком велик.".into()),
    }
}

fn score(bytes: &[u8]) -> Result<(usize, u64)> {
    let project = Project::open(bytes).map_err(|_| BAD)?;
    if project.sheet().is_none() || project.bytes() != bytes || project.song().notes.is_empty() {
        return Err(BAD.into());
    }
    Ok((project.song().notes.len(), project.song().duration_us))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Document {
    Missing,
    Invalid(Digest),
    Valid {
        hash: Digest,
        size: u64,
        notes: usize,
        duration: u64,
    },
}

impl Document {
    fn capture(bytes: Option<Vec<u8>>, name: &str, files: &mut BTreeMap<String, Vec<u8>>) -> Self {
        let Some(bytes) = bytes else {
            return Self::Missing;
        };
        let hash = sha256(&bytes);
        let Ok((notes, duration)) = score(&bytes) else {
            return Self::Invalid(hash);
        };
        let size = bytes.len() as u64;
        files.insert(name.into(), bytes);
        Self::Valid {
            hash,
            size,
            notes,
            duration,
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Missing => "missing".into(),
            Self::Invalid(hash) => format!("invalid:{}", hex(hash)),
            Self::Valid {
                hash,
                size,
                notes,
                duration,
            } => {
                format!("valid:{}:{size}:{notes}:{duration}", hex(hash))
            }
        }
    }

    fn parse(text: &str) -> Result<Self> {
        let parts: Vec<_> = text.split(':').collect();
        match parts.as_slice() {
            ["missing"] => Ok(Self::Missing),
            ["invalid", hash] => Ok(Self::Invalid(revision_check::hash(hash)?)),
            ["valid", hash, size, notes, duration] => {
                let result = Self::Valid {
                    hash: revision_check::hash(hash)?,
                    size: positive(size, LIMIT)?,
                    notes: positive(notes, 10_000_000)? as usize,
                    duration: number(duration)?,
                };
                Ok(result)
            }
            _ => Err(BAD.into()),
        }
    }

    fn verify(&self, path: &Path, name: &str, inventory: &mut destination::Files) -> Result<()> {
        if let Self::Valid {
            hash,
            size,
            notes,
            duration,
        } = self
        {
            let data = read(&path.join(name), *size)?;
            if data.len() as u64 != *size
                || sha256(&data) != *hash
                || score(&data)? != (*notes, *duration)
            {
                return Err(BAD.into());
            }
            inventory.record(name, &data)?;
        }
        Ok(())
    }
}

fn number(value: &str) -> Result<u64> {
    let result: u64 = value.parse().map_err(|_| BAD)?;
    if result.to_string() != value {
        return Err(BAD.into());
    }
    Ok(result)
}

fn positive(value: &str, max: u64) -> Result<u64> {
    let result = number(value)?;
    if result == 0 || result > max {
        return Err(BAD.into());
    }
    Ok(result)
}

fn valid_id(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Session {
    Missing,
    Review,
    Choice {
        legacy: String,
        id: u64,
        hash: Digest,
        frame: u64,
        revision: u64,
    },
}

impl Session {
    fn text(&self) -> String {
        match self {
            Self::Missing => "missing".into(),
            Self::Review => "review".into(),
            Self::Choice {
                legacy,
                id,
                hash,
                frame,
                revision,
            } => {
                format!("choice:{legacy}:{id}:{}:{frame}:{revision}", hex(hash))
            }
        }
    }

    fn parse(value: &str) -> Result<Self> {
        let parts: Vec<_> = value.split(':').collect();
        match parts.as_slice() {
            ["missing"] => Ok(Self::Missing),
            ["review"] => Ok(Self::Review),
            ["choice", legacy, id, hash, frame, revision] if valid_id(legacy) => Ok(Self::Choice {
                legacy: (*legacy).into(),
                id: positive(id, u64::MAX)?,
                hash: revision_check::hash(hash)?,
                frame: number(frame)?,
                revision: number(revision)?,
            }),
            _ => Err(BAD.into()),
        }
    }
}

fn cue(position_ms: f64, duration_us: u64) -> Option<u64> {
    if !position_ms.is_finite()
        || !(0.0..=86_400_000.0).contains(&position_ms)
        || position_ms * 1000.0 > duration_us as f64
    {
        return None;
    }
    // Floor rather than round beyond the confirmed score duration.
    let frame = (position_ms * f64::from(pianino_preview::RATE) / 1000.0).floor() as u64;
    (u128::from(frame) * 1_000_000 <= u128::from(duration_us) * u128::from(pianino_preview::RATE))
        .then_some(frame)
}

#[derive(Debug, PartialEq, Eq)]
struct Offer {
    native: Digest,
    workspace: Option<Digest>,
    index: Option<Digest>,
    primary: Document,
    backup: Document,
    session: Session,
    opened: Document,
}

fn opt_hash(hash: Option<Digest>) -> String {
    hash.map_or_else(|| "-".into(), |hash| hex(&hash))
}

impl Offer {
    fn encode(&self) -> Vec<u8> {
        let mut text = format!(
            "{HEADER}\nnative.sha256={}\nworkspace.sha256={}\nindex.sha256={}\n",
            hex(&self.native),
            opt_hash(self.workspace),
            opt_hash(self.index)
        );
        for (name, doc) in [
            ("primary", &self.primary),
            ("backup", &self.backup),
            ("opened", &self.opened),
        ] {
            writeln!(text, "{name}={}", doc.text()).unwrap();
        }
        writeln!(text, "session={}", self.session.text()).unwrap();
        text.push_str("activation=none\nunknown-profile-data=deferred\n");
        text.into_bytes()
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        fn field<'a>(lines: &mut impl Iterator<Item = &'a str>, prefix: &str) -> Result<&'a str> {
            lines
                .next()
                .and_then(|v| v.strip_prefix(prefix))
                .ok_or_else(|| BAD.into())
        }
        fn optional_hash(value: &str) -> Result<Option<Digest>> {
            if value == "-" {
                Ok(None)
            } else {
                Ok(Some(revision_check::hash(value)?))
            }
        }
        if bytes.len() as u64 > MANIFEST_LIMIT {
            return Err(BAD.into());
        }
        let mut lines = std::str::from_utf8(bytes).map_err(|_| BAD)?.lines();
        if lines.next() != Some(HEADER) {
            return Err(BAD.into());
        }
        let offer = Self {
            native: revision_check::hash(field(&mut lines, "native.sha256=")?)?,
            workspace: optional_hash(field(&mut lines, "workspace.sha256=")?)?,
            index: optional_hash(field(&mut lines, "index.sha256=")?)?,
            primary: Document::parse(field(&mut lines, "primary=")?)?,
            backup: Document::parse(field(&mut lines, "backup=")?)?,
            opened: Document::parse(field(&mut lines, "opened=")?)?,
            session: Session::parse(field(&mut lines, "session=")?)?,
        };
        match (&offer.session, &offer.opened) {
            (
                Session::Choice {
                    hash,
                    frame,
                    revision,
                    ..
                },
                Document::Valid {
                    hash: actual,
                    duration,
                    ..
                },
            ) if hash == actual
                && *revision <= i64::MAX as u64
                && offer.workspace.is_some()
                && offer.index.is_some()
                && u128::from(*frame) * 1_000_000
                    <= u128::from(*duration) * u128::from(pianino_preview::RATE) => {}
            (Session::Missing | Session::Review, Document::Missing) => {}
            _ => return Err(BAD.into()),
        }
        if offer.encode() != bytes {
            return Err(BAD.into());
        }
        Ok(offer)
    }

    fn verify(&self, path: &Path, marker: bool) -> Result<()> {
        let root = destination::Directory::acquire(path)?;
        let mut inventory = destination::Files::default();
        for (name, doc) in [
            ("lastsession.autoplay", &self.primary),
            ("lastsession-backup.autoplay", &self.backup),
            ("opened.autoplay", &self.opened),
        ] {
            doc.verify(path, name, &mut inventory)?;
        }
        inventory.confirm_with(&root, None, marker.then_some(MARKER))?;
        Ok(())
    }
}

struct Captured {
    offer: Offer,
    files: BTreeMap<String, Vec<u8>>,
}

fn resolve(
    snapshot: &native::Initial,
    playlist: &Path,
    workspace: Option<&[u8]>,
    index: Option<&[u8]>,
    files: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(Session, Document)> {
    let missing = (Session::Missing, Document::Missing);
    let review = (Session::Review, Document::Missing);
    let Some(workspace) = workspace else {
        return Ok(missing);
    };
    let saved = match disk::session(workspace) {
        Ok(Some(saved)) => saved,
        Ok(None) => return Ok(missing),
        Err(_) => return Ok(review),
    };
    if saved.opened.is_empty() {
        return Ok(missing);
    }
    let Some(song) = snapshot.legacy_song(&saved.opened) else {
        return Ok(review);
    };
    let Some(index) = index else {
        return Ok(review);
    };
    let Ok(index) = disk::index(index) else {
        return Ok(review);
    };
    if !index
        .tracks
        .iter()
        .any(|entry| entry.track.id == saved.opened)
    {
        return Ok(review);
    }
    // The only legacy path derived here is the validated GUID filename.
    // Never use Source, LastSongSource, search, selection or a JSON path.
    let Some(bytes) = optional(&playlist.join(format!("{}.autoplay", saved.opened)), LIMIT)? else {
        return Ok(review);
    };
    if sha256(&bytes) != song.digest {
        return Ok(review);
    }
    let Ok((_, duration)) = score(&bytes) else {
        return Ok(review);
    };
    let Some(frame) = cue(saved.position_ms, duration) else {
        return Ok(review);
    };
    let choice = Session::Choice {
        legacy: saved.opened,
        id: song.id,
        hash: song.digest,
        frame,
        revision: saved.revision as u64,
    };
    let doc = Document::capture(Some(bytes), "opened.autoplay", files);
    Ok((choice, doc))
}

fn capture(
    native_path: &Path,
    expected: &str,
    settings: &Path,
    playlist: &Path,
) -> Result<Captured> {
    checked_path(settings)?;
    checked_path(playlist)?;
    let native_guard = destination::Directory::acquire(native_path)?;
    let settings_guard = destination::Directory::acquire(settings)?;
    let playlist_guard = destination::Directory::acquire(playlist)?;
    let snapshot = native::Initial::load(native_path, expected)?;
    let mut files = BTreeMap::new();
    let primary = Document::capture(
        optional(&settings.join("lastsession.autoplay"), LIMIT)?,
        "lastsession.autoplay",
        &mut files,
    );
    let backup = Document::capture(
        optional(&settings.join("lastsession.autoplay.bak"), LIMIT)?,
        "lastsession-backup.autoplay",
        &mut files,
    );
    let workspace = optional(&playlist.join("workspace.json"), 4 * 1024 * 1024)?;
    let index = optional(&playlist.join("library.json"), 8 * 1024 * 1024)?;
    let (session, opened) = resolve(
        &snapshot,
        playlist,
        workspace.as_deref(),
        index.as_deref(),
        &mut files,
    )?;
    let offer = Offer {
        native: revision_check::hash(expected)?,
        workspace: workspace.as_deref().map(sha256),
        index: index.as_deref().map(sha256),
        primary,
        backup,
        session,
        opened,
    };
    Offer::parse(&offer.encode())?;
    settings_guard.check()?;
    playlist_guard.check()?;
    native_guard.check()?;
    Ok(Captured { offer, files })
}

pub(super) fn plan(native: &Path, hash: &str, settings: &Path, playlist: &Path) -> Result<()> {
    let result = capture(native, hash, settings, playlist)?;
    let bytes = result.offer.encode();
    println!("{}", std::str::from_utf8(&bytes).map_err(|_| BAD)?);
    println!("Восстановление SHA-256: {}", hex(&sha256(&bytes)));
    println!("Только предложение. Файлы и сеанс не изменены.");
    Ok(())
}

pub(super) fn stage(
    native: &Path,
    hash: &str,
    settings: &Path,
    playlist: &Path,
    output: &Path,
    expected: &str,
) -> Result<()> {
    first_start::isolated(output)?;
    for source in [native, settings, playlist] {
        first_start::outside_lab(source, output)?;
    }
    if state(output) != State::Missing {
        return Err("Нужен новый отдельный каталог восстановления.".into());
    }
    let result = capture(native, hash, settings, playlist)?;
    let bytes = result.offer.encode();
    if sha256(&bytes) != revision_check::hash(expected)? {
        return Err("Предложение устарело; повторите план.".into());
    }
    if result.files.is_empty() {
        return Err("Нет подтверждённых документов для сохранения.".into());
    }
    let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let root = destination::Directory::acquire(output)?;
    super::publication::boundary(MARKER, "root-created")?;
    for (name, data) in &result.files {
        parent.check()?;
        root.check()?;
        bundle::create(&output.join(name), data)?;
    }
    result.offer.verify(output, false)?;
    let after = capture(native, hash, settings, playlist)?;
    if after.offer != result.offer || after.files != result.files {
        return Err("Источник изменился; копия восстановления не готова.".into());
    }
    parent.check()?;
    root.check()?;
    super::publication::ready(&root, output, MARKER, &bytes)?;
    check(output, expected)?;
    println!(
        "Создан отдельный архив восстановления. Автоматического открытия или проигрывания нет."
    );
    Ok(())
}

pub(super) fn check(output: &Path, expected: &str) -> Result<()> {
    checked_path(output)?;
    let bytes = read(&output.join(MARKER), MANIFEST_LIMIT)?;
    if sha256(&bytes) != revision_check::hash(expected)? {
        return Err(BAD.into());
    }
    let offer = Offer::parse(&bytes)?;
    offer.verify(output, true)?;
    if read(&output.join(MARKER), MANIFEST_LIMIT)? != bytes {
        return Err(BAD.into());
    }
    println!("Архив восстановления проверен. Сеанс не активирован.");
    Ok(())
}

#[path = "recovery_apply.rs"]
mod recovery_apply;
pub(super) use recovery_apply::{apply, draft_history_command, publish_profile};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cues_are_bounded_and_never_inferred_from_invalid_positions() {
        assert_eq!(cue(125.0, 1_000_000), Some(5512));
        assert_eq!(cue(0.0, 1_000_000), Some(0));
        assert_eq!(cue(1000.0, 1_000_000), Some(44_100));
        for pos in [-1.0, f64::NAN, f64::INFINITY, 1000.1] {
            assert_eq!(cue(pos, 1_000_000), None);
        }
    }

    #[test]
    fn pinned_workspace_session_returns_only_opened_identity_and_position() {
        let valid = br#"{"Version":1,"Collections":[],"Queue":["not-a-command"],"Session":{"Revision":7,"SelectedId":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","OpenedId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","Search":"private text","Sort":2,"TopIndex":9,"PositionMs":125.5}}"#;
        let saved = disk::session(valid).unwrap().unwrap();
        assert_eq!(saved.opened, "a".repeat(32));
        assert_eq!(saved.revision, 7);
        assert_eq!(saved.position_ms, 125.5);
        let text = std::str::from_utf8(valid).unwrap();
        for bad in [
            text.replace("125.5", "1e-999"),
            text.replace("125.5", "-1"),
            text.replace("125.5", "86400001"),
            text.replace("private text", &"x".repeat(513)),
            text.replace(&"a".repeat(32), "../outside"),
            text.replace("\"Sort\":2", "\"Sort\":4"),
        ] {
            assert!(disk::session(bad.as_bytes()).is_err());
        }
        assert!(
            disk::session(br#"{"Version":1,"Collections":[]}"#)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn offer_does_not_accept_hidden_actions_or_unbound_choices() {
        let mut offer = Offer {
            native: [1; 32],
            workspace: Some([2; 32]),
            index: Some([3; 32]),
            primary: Document::Invalid([4; 32]),
            backup: Document::Missing,
            session: Session::Review,
            opened: Document::Missing,
        };
        let raw = offer.encode();
        assert_eq!(Offer::parse(&raw).unwrap(), offer);
        let text = String::from_utf8(raw).unwrap();
        assert!(
            Offer::parse(
                text.replace("activation=none", "activation=play")
                    .as_bytes()
            )
            .is_err()
        );
        offer.session = Session::Choice {
            legacy: "a".repeat(32),
            id: 1,
            hash: [5; 32],
            frame: 100,
            revision: 1,
        };
        assert!(Offer::parse(&offer.encode()).is_err());
        offer.opened = Document::Valid {
            hash: [5; 32],
            size: 123,
            notes: 4,
            duration: 1_000_000,
        };
        assert_eq!(Offer::parse(&offer.encode()).unwrap(), offer);
        offer.workspace = None;
        assert!(Offer::parse(&offer.encode()).is_err());
    }
}
