use super::*;
use crate::{
    library::Library,
    session::{
        Choice, Pin,
        view::{Action as ResumeAction, Origin, Pane},
    },
};
use pianino_midi::project_file::sha256;
use std::{fs, sync::atomic::AtomicUsize};

struct Fixture {
    root: PathBuf,
    directory: PathBuf,
    history: History,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let root = std::env::temp_dir().join(format!(
            "pianino-versions-return-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("owned-original.mid");
        let bytes = include_bytes!("../../../../../fixtures/neon-etude.mid");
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
        let store = Store::new(root.join("Versions"));
        let image = Book::read(&source, bytes)
            .unwrap()
            .recovery_bytes()
            .unwrap();
        for index in 0..8 {
            store
                .put(&image, Reason::Manual, &format!("Версия {index}"))
                .unwrap();
        }
        let rows = store.list().unwrap();
        let pin = Pin {
            digest: rows[0].digest,
            link: Some((choice.id, choice.digest)),
        };
        let mut session = crate::session::Store::open(directory.clone()).unwrap();
        session.save(Some(choice), Some(pin)).unwrap();
        let mut panel = Panel::new(rows, None);
        panel.select(1);
        panel.scroll_to(4, 3);
        panel.notice("Сохранённая версия", false);
        panel.focus = Action::Resume;
        let history = History {
            store: Some(store),
            session: Some(Ok(session)),
            panel: Some(panel),
            resume: None,
            warning: Some("Прежнее сообщение".into()),
            worker: None,
            idle: None,
            timer: false,
            saved: 0,
            guard: checkpoint::Guard::default(),
            hold: None,
        };
        Self {
            root,
            directory,
            history,
        }
    }
    fn pane(&self) -> Pane {
        Pane::load(
            Origin::Versions,
            self.directory.clone(),
            self.history.store(),
            None,
        )
        .unwrap()
        .0
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn versions_nested_resume_back_restores_the_same_browser_owner_and_viewport() {
    let mut fixture = Fixture::new();
    let panel = fixture.history.panel.as_mut().unwrap();
    let owner = panel.rows.as_ptr();
    let selected = panel.rows[panel.selected].clone();
    assert_eq!(panel.key(13, 3, false, true), Some(Action::Resume));
    let session_before = fs::read(fixture.directory.join("studio.pns")).unwrap();
    let source_before = fs::read(fixture.root.join("owned-original.mid")).unwrap();
    let pane = fixture.pane();
    let leave = pane.access(ResumeAction::Leave);
    fixture.history.enter_resume(pane).unwrap();
    assert!(fixture.history.resume.is_some());
    assert!(fixture.history.return_resume(leave));
    assert!(fixture.history.resume.is_none());
    let panel = fixture.history.panel.as_ref().unwrap();
    assert_eq!(panel.rows.as_ptr(), owner);
    assert_eq!(panel.rows[panel.selected], selected);
    assert_eq!(
        (panel.selected, panel.first(3), panel.focus),
        (1, 4, Action::Resume)
    );
    assert_eq!(panel.message, "Сохранённая версия");
    assert_eq!(
        fixture.history.warning.as_deref(),
        Some("Прежнее сообщение")
    );
    assert_eq!(
        fs::read(fixture.directory.join("studio.pns")).unwrap(),
        session_before
    );
    assert_eq!(
        fs::read(fixture.root.join("owned-original.mid")).unwrap(),
        source_before
    );
    assert!(
        !fixture.history.return_resume(leave),
        "closed visits do not accept Back twice"
    );
}

#[test]
fn versions_nested_resume_rejects_stale_back_reopened_owner_and_name_draft() {
    let mut fixture = Fixture::new();
    let first = fixture.pane();
    let stale = first.access(ResumeAction::Leave);
    fixture.history.enter_resume(first).unwrap();
    let refreshed = fixture.pane();
    let live = refreshed.access(ResumeAction::Leave);
    fixture.history.enter_resume(refreshed).unwrap();
    assert!(!fixture.history.return_resume(stale));
    assert!(fixture.history.resume.as_ref().unwrap().accepts(live));
    assert!(fixture.history.return_resume(live));
    let reopened = fixture.pane();
    let reopened_back = reopened.access(ResumeAction::Leave);
    fixture.history.enter_resume(reopened).unwrap();
    assert!(!fixture.history.return_resume(live));
    fixture.history.reset();
    assert!(!fixture.history.return_resume(reopened_back));
    let next = fixture.pane();
    let panel = fixture.history.panel.as_mut().unwrap();
    panel.begin_name();
    assert!(panel.set_name("Не потерять имя"));
    assert!(!panel.enabled(Action::Resume, true));
    assert!(fixture.history.enter_resume(next).is_err());
    assert_eq!(
        fixture.history.panel.as_ref().unwrap().name.as_deref(),
        Some("Не потерять имя")
    );
    assert!(fixture.history.resume.is_none());
}
