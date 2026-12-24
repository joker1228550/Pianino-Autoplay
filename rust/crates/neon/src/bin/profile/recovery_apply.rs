//! Apply a confirmed recovery offer to a newly allocated LocalAppData root.
//! The existing studio, source snapshot and recovery archive remain read-only.
use super::*;
use crate::{
    library::Library,
    notes::{Book, writing::Input},
    recovery::{Reason, Store as History},
    session::{Choice, Store as Studio},
};

const INITIAL: &str = "initial-native.manifest";
const APPLIED: &str = "applied-recovery.manifest";
const PROFILE: &str = "PianinoStudio/NeonPreview";
const APPLIED_LIMIT: u64 = 16 * 1024;

#[path = "draft_history.rs"]
mod draft_history;
pub(in crate::plan) use draft_history::command as draft_history_command;
pub(in crate::plan) use draft_history::publish_profile;

struct Manual {
    title: String,
    bytes: Vec<u8>,
}

struct Application {
    native_digest: Digest,
    offer_digest: Option<Digest>,
    session: Session,
    initial: native::Initial,
    choice: Option<Choice>,
    manuals: Vec<Manual>,
    opened: Option<Vec<u8>>,
}

fn manual(
    archive: &Path,
    name: &str,
    title: &'static str,
    doc: &Document,
) -> Result<Option<Manual>> {
    let Document::Valid { hash, size, .. } = doc else {
        return Ok(None);
    };
    let source = read(&archive.join(name), *size)?;
    if source.len() as u64 != *size || sha256(&source) != *hash {
        return Err(BAD.into());
    }
    // The version UI restores native .pianino containers, not raw .autoplay.
    // Preserve the complete embedded legacy document, not just MIDI notes.
    let book = Book::read(Path::new(name), &source)?;
    let bytes = book.recovery_bytes()?;
    let Input::Score(restored) = Book::recover_copy(Path::new("recovered.pianino"), &bytes)? else {
        return Err(BAD.into());
    };
    if restored.project.bytes() != source || restored.recovery_bytes()? != bytes {
        return Err(BAD.into());
    }
    Ok(Some(Manual {
        title: title.into(),
        bytes,
    }))
}

impl Application {
    fn load(native_path: &Path, hash: &str, archive: &Path, expected: &str) -> Result<Self> {
        first_start::outside_lab(native_path, archive)?;
        let initial = native::Initial::load(native_path, hash)?;
        let manifest = read(&archive.join(MARKER), MANIFEST_LIMIT)?;
        if sha256(&manifest) != revision_check::hash(expected)? {
            return Err(BAD.into());
        }
        let offer = Offer::parse(&manifest)?;
        offer.verify(archive, true)?;
        if offer.native != revision_check::hash(hash)? {
            return Err("Предложение относится к другой нативной ревизии.".into());
        }
        let (choice, opened) = match &offer.session {
            Session::Choice {
                legacy,
                id,
                hash,
                frame,
                ..
            } => {
                let song = initial.legacy_song(legacy).ok_or(BAD)?;
                let Document::Valid { size, .. } = &offer.opened else {
                    return Err(BAD.into());
                };
                let data = read(&archive.join("opened.autoplay"), *size)?;
                if song.id != *id || song.digest != *hash || sha256(&data) != *hash {
                    return Err(BAD.into());
                }
                let lib = Library::open(native_path.join("Music"))?;
                let choice = Choice {
                    id: *id,
                    digest: *hash,
                    frame: *frame,
                };
                verify_choice(choice, &lib, &data)?;
                (Some(choice), Some(data))
            }
            Session::Missing | Session::Review => (None, None),
        };
        let mut manuals = Vec::new();
        for (name, title, doc) in [
            (
                "lastsession.autoplay",
                "Последний документ прежней версии",
                &offer.primary,
            ),
            (
                "lastsession-backup.autoplay",
                "Резервная копия прежней версии",
                &offer.backup,
            ),
        ] {
            if let Some(entry) = manual(archive, name, title, doc)? {
                manuals.push(entry);
            }
        }
        if choice.is_none() && manuals.is_empty() {
            return Err("Нет подтверждённых данных для применения.".into());
        }
        if read(&archive.join(MARKER), MANIFEST_LIMIT)? != manifest {
            return Err(BAD.into());
        }
        Ok(Self {
            native_digest: offer.native,
            offer_digest: Some(sha256(&manifest)),
            session: offer.session,
            initial,
            choice,
            manuals,
            opened,
        })
    }

    fn without_offer(native_path: &Path, hash: &str) -> Result<Self> {
        Ok(Self {
            native_digest: revision_check::hash(hash)?,
            offer_digest: None,
            session: Session::Missing,
            initial: native::Initial::load(native_path, hash)?,
            choice: None,
            manuals: Vec::new(),
            opened: None,
        })
    }

    fn receipt(&self) -> Vec<u8> {
        let mut result = format!(
            "PIANINO-APPLIED-RECOVERY-1\nnative.sha256={}\noffer.sha256={}\nsession={}\n",
            hex(&self.native_digest),
            opt_hash(self.offer_digest),
            self.session.text()
        );
        for entry in &self.manuals {
            writeln!(result, "manual.sha256={}", hex(&sha256(&entry.bytes))).unwrap();
        }
        result.push_str("startup=empty-studio\nactivation=none\nscope=initial-copy-only\n");
        result.into_bytes()
    }

    fn verify(&self, output: &Path, receipt: Option<&[u8]>) -> Result<()> {
        let root = destination::Directory::acquire(output)?;
        let wrapper = destination::Directory::acquire(&output.join("PianinoStudio"))?;
        let profile = output.join(PROFILE);
        let music = profile.join("Music");
        let initial = read(&output.join(INITIAL), MANIFEST_LIMIT)?;
        if initial != self.initial.manifest() {
            return Err(BAD.into());
        }
        let mut root_files = destination::Files::default();
        root_files.record(INITIAL, &initial)?;
        if let Some(receipt) = receipt {
            let marker = read(&output.join(APPLIED), APPLIED_LIMIT)?;
            if marker != receipt {
                return Err(BAD.into());
            }
            root_files.record(APPLIED, &marker)?;
        }
        root_files.confirm_with(&root, Some("PianinoStudio"), None)?;
        destination::Files::default().confirm_with(&wrapper, Some("NeonPreview"), None)?;
        let store = Studio::open(music.clone())?;
        if store.opened() != self.choice || store.draft().is_some() {
            return Err(BAD.into());
        }
        let session_bytes = match self.choice {
            Some(choice) => {
                let lib = Library::open(music.clone())?;
                verify_choice(choice, &lib, self.opened.as_deref().ok_or(BAD)?)?;
                Some(read(&music.join("studio.pns"), 4096)?)
            }
            None => {
                if state(&music.join("studio.pns")) != State::Missing {
                    return Err(BAD.into());
                }
                None
            }
        };
        if !self.manuals.is_empty() {
            let versions = profile.join("Versions");
            let guard = destination::Directory::acquire(&versions)?;
            let history = History::new(versions.clone());
            let entries = history.list()?;
            if entries.len() != self.manuals.len() {
                return Err(BAD.into());
            }
            let mut inventory = destination::Files::default();
            for expected in &self.manuals {
                let entry = entries
                    .iter()
                    .find(|entry| entry.title == expected.title && entry.reason == Reason::Manual)
                    .ok_or(BAD)?;
                let raw = read(
                    &versions.join(entry.name()),
                    pianino_midi::project_file::writing::MAX_BYTES as u64 + 8192,
                )?;
                if history.load(entry)? != expected.bytes {
                    return Err(BAD.into());
                }
                inventory.record(&entry.name(), &raw)?;
            }
            inventory.confirm_with(&guard, None, None)?;
        }
        self.initial
            .check_working(&profile, session_bytes.as_deref(), !self.manuals.is_empty())?;
        root_files.confirm_with(&root, Some("PianinoStudio"), None)?;
        wrapper.check()?;
        Ok(())
    }
}

fn verify_choice(choice: Choice, lib: &Library, archived: &[u8]) -> Result<()> {
    lib.verify_current()?;
    let ready = choice.prepare(lib, |path| {
        let data = read(path, LIMIT)?;
        if data != archived {
            return Err(BAD.into());
        }
        Ok((Book::read(path, &data)?, sha256(&data)))
    })?;
    if ready.frame != choice.frame || ready.song.id != choice.id {
        return Err(BAD.into());
    }
    Ok(())
}

/// The same publication path is used by the session-only and combined
/// history commands. A failed operation cannot publish the readiness marker.
/// An existing root (including an interrupted preparation) is never reused.
fn publish(
    app: &Application,
    native_path: &Path,
    output: &Path,
    receipt: &[u8],
    recheck: impl Fn() -> Result<()>,
    check_only: bool,
) -> Result<()> {
    if receipt.len() as u64 > APPLIED_LIMIT {
        return Err(BAD.into());
    }
    if !check_only {
        if state(output) != State::Missing {
            return Err("Для применения нужен новый отдельный каталог.".into());
        }
        let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
        fs::create_dir(output).map_err(|_| BAD)?;
        let root = destination::Directory::acquire(output)?;
        super::super::publication::boundary(APPLIED, "root-created")?;
        let wrapper_path = output.join("PianinoStudio");
        fs::create_dir(&wrapper_path).map_err(|_| BAD)?;
        let wrapper = destination::Directory::acquire(&wrapper_path)?;
        let profile = output.join(PROFILE);
        fs::create_dir(&profile).map_err(|_| BAD)?;
        let target = destination::Directory::acquire(&profile)?;
        app.initial.copy_into(native_path, &profile)?;
        bundle::create(&output.join(INITIAL), app.initial.manifest())?;
        let music = profile.join("Music");
        let music_guard = destination::Directory::acquire(&music)?;
        if let Some(choice) = app.choice {
            let lib = Library::open(music.clone())?;
            verify_choice(choice, &lib, app.opened.as_deref().ok_or(BAD)?)?;
            let store = Studio::open(music.clone())?;
            if store.opened().is_some() || store.draft().is_some() {
                return Err(BAD.into());
            }
            // This is a brand-new, guarded, inactive tree, not a live
            // session mutation. Publish the exact existing PNSTUD01 format
            // with create_new; no live-writer lease enters the sealed copy.
            music_guard.check()?;
            bundle::create(
                &music.join("studio.pns"),
                &choice.detached_session_bytes()?,
            )?;
        }
        if !app.manuals.is_empty() {
            let versions = profile.join("Versions");
            fs::create_dir(&versions).map_err(|_| BAD)?;
            let guard = destination::Directory::acquire(&versions)?;
            let history = History::new(versions);
            for manual in &app.manuals {
                guard.check()?;
                history.put(&manual.bytes, Reason::Manual, &manual.title)?;
            }
            guard.check()?;
        }
        parent.check()?;
        root.check()?;
        wrapper.check()?;
        target.check()?;
        music_guard.check()?;
        app.verify(output, None)?;
        recheck()?;
        parent.check()?;
        root.check()?;
        wrapper.check()?;
        target.check()?;
        music_guard.check()?;
        super::super::publication::ready(&root, output, APPLIED, receipt)?;
    }
    app.verify(output, Some(receipt))?;
    recheck()?;
    Ok(())
}

pub(in crate::plan) fn apply(
    native_path: &Path,
    hash: &str,
    archive: &Path,
    expected: &str,
    output: &Path,
    check_only: bool,
) -> Result<()> {
    first_start::isolated(output)?;
    for source in [native_path, archive] {
        first_start::outside_lab(source, output)?;
    }
    let native_guard = destination::Directory::acquire(native_path)?;
    let archive_guard = destination::Directory::acquire(archive)?;
    let app = Application::load(native_path, hash, archive, expected)?;
    let receipt = app.receipt();
    publish(
        &app,
        native_path,
        output,
        &receipt,
        || {
            native::check(native_path, hash)?;
            check(archive, expected)?;
            native_guard.check()?;
            archive_guard.check()?;
            Ok(())
        },
        check_only,
    )?;
    println!("Применение SHA-256: {}", hex(&sha256(&receipt)));
    println!("Копия готова только для явного открытия сеанса. Автозапуска нет.");
    Ok(())
}
