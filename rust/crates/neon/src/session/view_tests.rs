use super::*;
use crate::{notes::Book, recovery::Reason};
use pianino_midi::project_file::sha256;
use std::{
    collections::BTreeMap,
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture {
    root: PathBuf,
    directory: PathBuf,
    versions: recovery::Store,
    source: PathBuf,
    choice: Choice,
    entry: Entry,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let root = std::env::temp_dir().join(format!(
            "pianino-resume-view-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("owned-original.mid");
        let bytes = include_bytes!("../../../../fixtures/neon-etude.mid");
        fs::write(&source, bytes).unwrap();
        let directory = root.join("Music");
        let mut library = Library::open(directory.clone()).unwrap();
        library.add(vec![(source.clone(), sha256(bytes))]).unwrap();
        let row = &library.songs()[0];
        let choice = Choice {
            id: row.id,
            digest: row.digest,
            frame: 55_125,
        };
        let versions = recovery::Store::new(root.join("Versions"));
        let book = Book::read(&source, bytes).unwrap();
        let entry = versions
            .put(
                &book.recovery_bytes().unwrap(),
                Reason::Manual,
                "Защитная копия",
            )
            .unwrap();
        Store::open(directory.clone())
            .unwrap()
            .save(
                Some(choice),
                Some(Pin {
                    digest: entry.digest,
                    link: Some((choice.id, choice.digest)),
                }),
            )
            .unwrap();
        Self {
            root,
            directory,
            versions,
            source,
            choice,
            entry,
        }
    }
    fn load(&self, origin: Origin, blocked: Option<String>) -> Pane {
        Pane::load(origin, self.directory.clone(), Ok(&self.versions), blocked)
            .unwrap()
            .0
    }
    fn inventory(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, path: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for item in fs::read_dir(path).unwrap() {
                let path = item.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    out.insert(
                        path.strip_prefix(root).unwrap().to_owned(),
                        fs::read(path).unwrap(),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.root, &self.root, &mut out);
        out
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn versions_resume_visit_verifies_saved_source_pin_without_writes() {
    let fixture = Fixture::new();
    let before = fixture.inventory();
    let visit = fixture.load(Origin::Versions, None);
    assert_eq!(visit.back_label(), "К версиям  Esc");
    assert_eq!(visit.song, Some(fixture.choice));
    assert_eq!(visit.pin.unwrap().digest, fixture.entry.digest);
    assert!(visit.enabled(Action::Continue) && visit.enabled(Action::Draft));
    assert!(visit.accepts(visit.access(Action::Leave)));
    drop(visit);
    assert_eq!(
        fixture.inventory(),
        before,
        "viewing and Back never save or restore bytes"
    );
}

#[test]
fn refresh_retires_old_continue_and_back_without_adopting_an_unseen_position() {
    let fixture = Fixture::new();
    let shown = fixture.load(Origin::Versions, None);
    let old_continue = shown.access(Action::Continue);
    let old_back = shown.access(Action::Leave);
    let newer = Choice {
        frame: fixture.choice.frame + 44_100,
        ..fixture.choice
    };
    Store::open(fixture.directory.clone())
        .unwrap()
        .save(Some(newer), None)
        .unwrap();
    let before_read = fixture.inventory();
    assert_eq!(shown.song, Some(fixture.choice));
    assert!(shown.matches_session(old_continue, &fixture.directory, fixture.choice));
    assert!(!shown.matches_session(old_continue, &fixture.directory, newer));
    assert!(!shown.matches_session(old_continue, &fixture.root, fixture.choice));
    let refreshed = fixture.load(Origin::Versions, None);
    assert_eq!(refreshed.song, Some(newer));
    assert!(!refreshed.accepts(old_continue));
    assert!(!refreshed.accepts(old_back));
    let reopened = fixture.load(Origin::Versions, None);
    assert!(!reopened.accepts(refreshed.access(Action::Leave)));
    let library = fixture.load(Origin::Library, None);
    assert_eq!(library.back_label(), "К списку");
    assert!(!library.accepts(reopened.access(Action::Continue)));
    assert_eq!(fixture.inventory(), before_read);
}

#[test]
fn captured_resume_choice_uses_real_source_bytes_and_rejects_replaced_material() {
    let fixture = Fixture::new();
    let shown = fixture.load(Origin::Versions, None);
    let library = Library::open(fixture.directory.clone()).unwrap();
    let read = |path: &Path| {
        let bytes = fs::read(path).map_err(|error| error.to_string())?;
        Ok((Book::read(path, &bytes)?, sha256(&bytes)))
    };
    let choice = shown.song.unwrap();
    let ready = choice.prepare(&library, read).unwrap();
    assert_eq!(ready.frame, 55_125);
    assert_eq!(ready.song.digest, fixture.choice.digest);
    assert_eq!(
        ready.book.project.bytes(),
        fs::read(&fixture.source).unwrap()
    );
    fs::write(
        &fixture.source,
        b"source replaced after the displayed choice",
    )
    .unwrap();
    assert!(choice.prepare(&library, read).is_err());
    assert_eq!(shown.song, Some(choice));
    assert_eq!(
        Store::open(fixture.directory.clone()).unwrap().opened(),
        Some(choice)
    );
}

#[test]
fn unavailable_pinned_payload_never_retains_a_restore_action_or_preview() {
    let fixture = Fixture::new();
    let version = fixture.root.join("Versions").join(fixture.entry.name());
    let mut bytes = fs::read(&version).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&version, bytes).unwrap();
    let before = fixture.inventory();
    let shown = fixture.load(Origin::Versions, None);
    assert!(shown.pin.is_some());
    assert!(shown.entry.is_none() && shown.preview.is_none());
    assert!(shown.error && !shown.message.is_empty());
    assert!(!shown.enabled(Action::Draft));
    assert!(shown.enabled(Action::Continue));
    assert_eq!(fixture.inventory(), before);
}

#[test]
fn conflicting_draft_refusal_keeps_both_choices_and_allows_only_refresh_or_back() {
    let fixture = Fixture::new();
    let before = fixture.inventory();
    let why = "Остались правки. Сохраните проект или отмените изменения.";
    let mut shown = fixture.load(Origin::Versions, Some(why.into()));
    assert_eq!(shown.song, Some(fixture.choice));
    assert_eq!(shown.entry.as_ref(), Some(&fixture.entry));
    assert!(!shown.enabled(Action::Continue) && !shown.enabled(Action::Draft));
    assert_eq!(shown.focus, Action::Refresh);
    shown.move_focus(false);
    assert_eq!(shown.focus, Action::Leave);
    shown.move_focus(false);
    assert_eq!(shown.focus, Action::Refresh);
    assert_eq!(shown.message, why);
    assert_eq!(fixture.inventory(), before);
}
