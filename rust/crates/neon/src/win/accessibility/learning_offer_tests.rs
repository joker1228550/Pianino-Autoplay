//! P03/P04 use the earned offer, real native preview and deferred Apply.
//! No physical output is opened; the existing synthetic earned-take fixture
//! supplies the original notes and measured completion events.
use super::*;
use crate::training::setup::Choice;
use crate::win::workspace::{Action, LearningControl as C, LearningTab as Tab, learning};
use pianino_preview::practice::{Level, ReviewEvent, Score, TakeIdentity};

const OFFER: &str = "learning.assist.next-level";

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut std::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
    fn GetDlgItem(hwnd: Handle, id: i32) -> Handle;
    fn IsWindow(hwnd: Handle) -> i32;
}

struct Owner {
    hwnd: Handle,
    root: PathBuf,
    previous: Option<std::ffi::OsString>,
}
impl Owner {
    fn new() -> Self {
        assert!(unsafe { CoInitializeEx(null_mut(), 2) } >= 0);
        let root = std::env::temp_dir().join(format!(
            "pianino-learning-offer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let previous = std::env::var_os("LOCALAPPDATA");
        // Each ignored native case runs alone in its own CI process.
        unsafe { std::env::set_var("LOCALAPPDATA", &root) };
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Learning earned level").as_ptr(),
                0x00cf0000,
                0,
                0,
                1000,
                700,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        let mut app = calibrate::lifetime_tests::fixture_app();
        let (project, training, player, chart) = crate::training::setup::finished_offer_fixture();
        app.book = crate::notes::Book::read(&root.join("earned.mid"), project.bytes()).unwrap();
        app.book.project = project;
        app.duration = training.length;
        app.practice = Some(training);
        app.player = player;
        app.chart = chart;
        app.keyboard = keys::Mapping::Studio;
        app.state = Phase::Finished;
        app.frame = app.duration;
        app.focused = true;
        app.assist_preferences = crate::assist_preferences::State::new(false);
        app.workspace.learning = true;
        app.workspace.learning_tab = Tab::Review;
        learning::review::prepare(&mut app);
        assert!(learning::offer(&app).is_some());
        APP.with(|slot| assert!(slot.borrow_mut().replace(app).is_none()));
        with_app(|app| {
            caption(hwnd, app);
            attach(hwnd, initial_frame(hwnd, app));
        });
        Self {
            hwnd,
            root,
            previous,
        }
    }
    fn profile(&self) -> PathBuf {
        self.root
            .join("PianinoStudio/NeonPreview/assist-settings.v1")
    }
    fn caption(&self) -> String {
        let mut text = [0u16; 128];
        // Read the actual HWND text used by the external Portable observer.
        // Reformatting app.state here would miss the failed publication.
        let copied =
            unsafe { SendMessageW(self.hwnd, 0x000d, text.len(), text.as_mut_ptr() as isize) };
        assert!(copied > 0 && copied < text.len() as isize);
        String::from_utf16(&text[..copied as usize]).unwrap()
    }
    fn publish(&self) {
        with_app(|app| publish(self.hwnd, initial_frame(self.hwnd, app)));
    }
    fn run(&self, ticket: Ticket, operation: actions::Operation) -> i32 {
        with_app(|app| {
            execute_request(
                self.hwnd,
                app,
                Request {
                    ticket,
                    operation,
                    announced: false,
                },
            )
        })
    }
    fn invoke(&self, id: &str) -> Ticket {
        let current = ticket(id);
        assert_eq!(
            self.run(current.clone(), actions::Operation::Invoke),
            ffi::OK
        );
        self.publish();
        current
    }
    fn focus_offer(&self) {
        assert_eq!(self.run(ticket(OFFER), actions::Operation::Focus), ffi::OK);
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        assist_settings::close_all();
        modal_owner::drain();
        assist_settings::drain();
        closing(self.hwnd);
        shutdown();
        APP.with(|slot| slot.borrow_mut().take());
        unsafe {
            DestroyWindow(self.hwnd);
            CoUninitialize();
            if let Some(value) = &self.previous {
                std::env::set_var("LOCALAPPDATA", value);
            } else {
                std::env::remove_var("LOCALAPPDATA");
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn with_app<T>(f: impl FnOnce(&mut App) -> T) -> T {
    APP.with(|slot| f(slot.borrow_mut().as_mut().unwrap()))
}
fn ticket(id: &str) -> Ticket {
    RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .bridge
            .lock()
            .ticket(id)
            .unwrap_or_else(|| panic!("missing current learning control {id}"))
    })
}
fn node(id: &str) -> Option<Node> {
    RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .bridge
            .lock()
            .scene()
            .nodes
            .iter()
            .find(|node| node.id == id)
            .cloned()
    })
}
fn dialog() -> Handle {
    let hwnd = unsafe { FindWindowW(wide("Pianino.Neon.Assist.Settings").as_ptr(), null()) };
    assert_ne!(hwnd, 0);
    for (key, expected) in [(1, 1), (2, 5), (3, Level::Medium as isize), (4, 100)] {
        assert_eq!(unsafe { SendMessageW(hwnd, 0x81e4, key, 0) }, expected);
    }
    let human = unsafe { SendMessageW(hwnd, 0x81e4, 5, 0) };
    let accompaniment = unsafe { SendMessageW(hwnd, 0x81e4, 6, 0) };
    assert_eq!((human, accompaniment), (72, 24));
    for id in [1001, 1002, 1003] {
        assert_eq!(unsafe { ffi::IsWindowEnabled(GetDlgItem(hwnd, id)) }, 0);
    }
    hwnd
}
fn choose(hwnd: Handle, apply: bool) {
    let id = if apply { 1006 } else { 1007 };
    let button = unsafe { GetDlgItem(hwnd, id) };
    assert_ne!(button, 0);
    unsafe { SendMessageW(button, 0xf5, 0, 0) };
    // A synchronous BUTTON callback only requests close.
    assert_ne!(unsafe { IsWindow(hwnd) }, 0);
    assert!(!modal_owner::close_guard());
}
fn drain(owner: &Owner, hwnd: Handle) {
    modal_owner::drain();
    assert_eq!(unsafe { IsWindow(hwnd) }, 0);
    assert_ne!(unsafe { ffi::IsWindowEnabled(owner.hwnd) }, 0);
    assist_settings::drain();
    owner.publish();
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    source: Vec<u8>,
    allocation: usize,
    take: TakeIdentity,
    score: Score,
    events: Vec<ReviewEvent>,
    record: Vec<u8>,
    assigned: Vec<bool>,
    choice: Choice,
    desk: (usize, usize, usize, usize, u8),
    range: Option<std::ops::Range<u64>>,
    tab: Tab,
    focus: Option<Action>,
    phase: Phase,
    transport: (Phase, u64),
    frame: u64,
    keys: Vec<u8>,
    keyboard: keys::Mapping,
    preferences: Vec<u8>,
    preferences_generation: u64,
}
fn snapshot() -> Snapshot {
    with_app(|app| {
        let t = app.practice.as_ref().unwrap();
        let d = t.desk.as_ref().unwrap();
        Snapshot {
            source: app.book.project.bytes().to_vec(),
            allocation: app.book.project.bytes().as_ptr() as usize,
            take: t.session.take_identity(),
            score: t.session.score(),
            events: t.session.events().to_vec(),
            record: t.review_candidate.as_ref().unwrap().encode().unwrap(),
            assigned: t.session.assigned().to_vec(),
            choice: Choice::current(t),
            desk: (d.selected, d.review_cursor, d.first, d.span, d.speed),
            range: d.review_range(&app.book.project, &t.session),
            tab: app.workspace.learning_tab,
            focus: app.workspace.focus,
            phase: app.state,
            transport: app.player.read(),
            frame: app.frame,
            keys: app.keys.bytes(),
            keyboard: app.keyboard,
            preferences: app.assist_preferences.settings().encode().unwrap(),
            preferences_generation: app.assist_preferences.generation(),
        }
    })
}

#[test]
#[ignore = "isolated native STA, completed learning take and private Assist profile"]
fn native_learning_next_level_preview_cancel_preserves_review_and_focus() {
    let owner = Owner::new();
    assert_eq!(owner.caption(), "Pianino Studio | M1 | Finished");
    owner.invoke("learning.review.note.next");
    owner.focus_offer();
    let before = snapshot();
    assert_eq!(before.desk.1, 1);
    let offer = node(OFFER).unwrap();
    assert!(offer.enabled && offer.focused && offer.invoke);
    assert_eq!(offer.name, "Показать «Средний»");
    assert!(offer.help.contains("Отмена сохраняет текущий разбор"));
    with_app(|app| {
        for (w, h) in [(1920, 1080), (1366, 768), (1024, 768), (880, 520)] {
            let controls = canvas::Layout::new(w, h, 96)
                .with_app(app)
                .accessible_workspace(app);
            let (_, bounds, _) = controls
                .iter()
                .find(|(action, _, _)| *action == Action::Learning(C::Offer))
                .unwrap();
            assert!(bounds.width >= 150. && bounds.height >= 30.);
            for (action, other, _) in &controls {
                if *action != Action::Learning(C::Offer) {
                    assert!(
                        bounds.x + bounds.width <= other.x
                            || other.x + other.width <= bounds.x
                            || bounds.y + bounds.height <= other.y
                            || other.y + other.height <= bounds.y
                    );
                }
            }
        }
    });
    for _ in 0..2 {
        owner.invoke(OFFER);
        let modal = dialog();
        assert_eq!(snapshot(), before);
        assert!(!owner.profile().exists());
        choose(modal, false);
        assert_eq!(snapshot(), before);
        drain(&owner, modal);
        assert_eq!(snapshot(), before);
        assert_eq!(owner.caption(), "Pianino Studio | M1 | Finished");
        assert!(node(OFFER).unwrap().focused);
        assert!(!owner.profile().exists());
    }
}

#[test]
#[ignore = "isolated native STA, completed learning take and private Assist profile"]
fn native_learning_next_level_apply_waits_for_outer_close_and_explicit_start() {
    let owner = Owner::new();
    assert_eq!(owner.caption(), "Pianino Studio | M1 | Finished");
    owner.focus_offer();
    let before = snapshot();
    let retained = owner.invoke(OFFER);
    let modal = dialog();
    choose(modal, true);
    assist_settings::drain();
    assert_eq!(snapshot(), before);
    assert_eq!(owner.caption(), "Pianino Studio | M1 | Finished");
    assert!(!owner.profile().exists());
    drain(&owner, modal);
    assert_eq!(owner.caption(), "Pianino Studio | M1 | Ready");
    with_app(|app| {
        let t = app.practice.as_ref().unwrap();
        assert_eq!(t.session.ceiling(), Level::Medium);
        assert_eq!(t.session.speed(), 100);
        assert!(!t.session.fixed_song());
        assert_ne!(t.session.take_identity(), before.take);
        assert_eq!(t.session.score(), Score::default());
        assert!(t.session.events().is_empty());
        assert!(!t.active);
        assert!(
            t.desk
                .as_ref()
                .is_some_and(|d| !d.finished && d.page == crate::desk::Page::Setup)
        );
        assert_eq!(app.state, Phase::Ready);
        assert_eq!(app.player.read(), (Phase::Ready, 0));
        assert_eq!(app.workspace.learning_tab, Tab::Exercises);
        assert_eq!(app.workspace.focus, Some(Action::Learning(C::Start)));
        assert_eq!(app.book.project.bytes(), before.source);
        assert_eq!(
            app.book.project.bytes().as_ptr() as usize,
            before.allocation
        );
        assert_eq!(app.keys.bytes(), before.keys);
        assert_eq!(app.assist_preferences.settings().choice, Choice::current(t));
        assert_eq!(
            crate::assist_preferences::State::new(false)
                .settings()
                .choice,
            Choice::current(t)
        );
        assert!(app.hud_error.is_none(), "{:?}", app.hud_error);
    });
    assert!(owner.profile().exists());
    assert!(node("learning.exercise.start").unwrap().focused);
    assert!(node(OFFER).is_none());
    assert_eq!(
        owner.run(retained, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
}

#[test]
#[ignore = "isolated native STA, stale learning context and private Assist profile"]
fn native_learning_next_level_rejects_changed_source_context_and_retained_request() {
    for change in 0..3 {
        let owner = Owner::new();
        owner.focus_offer();
        let retained = owner.invoke(OFFER);
        let modal = dialog();
        with_app(|app| match change {
            0 => app.book.project = pianino_midi::Project::new(app.book.project.bytes()).unwrap(),
            1 => {
                app.workspace.learning_tab = Tab::Exercises;
                app.workspace.focus = Some(Action::Learning(C::Choose));
            }
            _ => app.keyboard = keys::Mapping::Virtual,
        });
        let changed = snapshot();
        choose(modal, true);
        drain(&owner, modal);
        assert_eq!(snapshot(), changed);
        with_app(|app| assert!(app.hud_error.as_ref().unwrap().contains("изменились")));
        assert!(!owner.profile().exists());
        assert_eq!(
            owner.run(retained, actions::Operation::Invoke),
            ffi::UNAVAILABLE
        );
        assert!(!assist_settings::opened());
    }
}

#[test]
#[ignore = "isolated native STA, earned level visibility and review owner"]
fn native_learning_next_level_is_absent_until_earned_and_outside_its_learning_context() {
    let owner = Owner::new();
    for tab in [Tab::Profile, Tab::History, Tab::Exercises, Tab::Review] {
        owner.invoke(C::Tab(tab).id());
        assert_eq!(
            node(OFFER).is_some(),
            matches!(tab, Tab::Exercises | Tab::Review)
        );
    }
    for phase in [
        Phase::Ready,
        Phase::Stopped,
        Phase::Error,
        Phase::Paused,
        Phase::Playing,
    ] {
        with_app(|app| app.state = phase);
        owner.publish();
        assert!(node(OFFER).is_none());
        with_app(|app| assert!(!workspace::enabled(app, Action::Learning(C::Offer))));
    }
    with_app(|app| app.state = Phase::Finished);
    owner.publish();
    let retained = ticket(OFFER);
    owner.invoke("learning.review.exercise");
    owner.invoke("learning.exercise.start");
    assert!(node(OFFER).is_none());
    assert_eq!(
        owner.run(retained, actions::Operation::Invoke),
        ffi::UNAVAILABLE
    );
    with_app(|app| {
        assert!(
            app.practice
                .as_ref()
                .unwrap()
                .desk
                .as_ref()
                .unwrap()
                .backup
                .is_some()
        );
        assert!(learning::offer(app).is_none());
    });
}
