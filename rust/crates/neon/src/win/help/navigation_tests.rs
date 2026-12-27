//! Real HWND first-step buttons and deferred owner requests. The one-note
//! source and idle Player are technical fixtures; no device is opened.
use super::*;
use std::time::{Duration, Instant};

const SCORE: &[u8] =
    b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0";

struct Owner {
    hwnd: Handle,
    root: PathBuf,
    previous: Option<std::ffi::OsString>,
}
impl Owner {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "pianino-help-navigation-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let previous = std::env::var_os("PIANINO_HELP_PROFILE");
        unsafe { std::env::set_var("PIANINO_HELP_PROFILE", root.join("help-settings.v1")) };
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Help navigation owner").as_ptr(),
                0x00cf0000,
                0,
                0,
                880,
                520,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        Self {
            hwnd,
            root,
            previous,
        }
    }
    fn app(&self) -> App {
        let mut app = calibrate::lifetime_tests::fixture_app();
        app.book = crate::notes::Book::read(&self.root.join("one-note.mid"), SCORE).unwrap();
        app.book.open = false;
        app.focused = true;
        app
    }
    fn open(&self, app: &App) -> Handle {
        open(self.hwnd, app, true).unwrap();
        let hwnd = PANEL.with(|slot| slot.borrow().as_ref().unwrap().hwnd);
        let deadline = Instant::now() + Duration::from_secs(5);
        while PANEL.with(|slot| slot.borrow().as_ref().unwrap().pending.is_some()) {
            assert!(Instant::now() < deadline);
            poll(hwnd);
            std::thread::yield_now();
        }
        assert_eq!(unsafe { IsWindowEnabled(self.hwnd) }, 0);
        hwnd
    }
    fn consume(&self, app: &mut App, serial: usize) {
        assert!(route(self.hwnd, app, ACTION, serial, 0));
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        close_all();
        unsafe {
            DestroyWindow(self.hwnd);
            if let Some(previous) = &self.previous {
                std::env::set_var("PIANINO_HELP_PROFILE", previous);
            } else {
                std::env::remove_var("PIANINO_HELP_PROFILE");
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn request() -> Option<usize> {
    let pending = INTENT.take();
    let serial = pending.as_ref().map(|request| request.serial);
    INTENT.set(pending);
    serial
}
fn click(hwnd: Handle, id: usize) {
    unsafe { SendMessageW(child(hwnd, id), 0xf5, 0, 0) };
}
fn idle(app: &App) {
    assert_eq!(app.player.read().0, Phase::Ready);
    assert_eq!(app.player.read().1, 0);
    assert!(!app.game.phase.busy());
    assert!(!notice_bridge::performing(app));
    assert!(!app.calibration.active() && !app.midi.input_active());
    assert!(app.pressed.is_none());
}

#[link(name = "user32")]
unsafe extern "system" {
    #[link_name = "ClientToScreen"]
    fn client_origin(hwnd: Handle, point: *mut [i32; 2]) -> i32;
}

#[test]
#[ignore = "isolated native H01 font and minimum-size geometry"]
fn native_help_minimum_at_125_percent_keeps_all_controls_disjoint_and_readable() {
    let owner = Owner::new();
    let mut app = owner.app();
    app.appearance.applied.text_scale = pianino_neon::appearance::TextScale::Larger;
    let hwnd = owner.open(&app);
    for notice in [
        "Выбор подсказок сохраняется только по вашей команде.",
        "Папка профиля недоступна. Сохраните или отмените изменения клавиш и вернитесь из текущей панели в Студию перед переходом.",
    ] {
        PANEL.with(|slot| {
            let mut slot = slot.borrow_mut();
            let panel = slot.as_mut().unwrap();
            panel.notice = notice.into();
            panel.update(false);
        });
        let mut limits = MinMax {
            reserved: Size::default(),
            maximum: Size::default(),
            position: Size::default(),
            minimum: Size::default(),
            limit: Size::default(),
        };
        unsafe { SendMessageW(hwnd, 0x24, 0, (&mut limits as *mut MinMax) as isize) };
        assert!(limits.minimum.x > 0 && limits.minimum.y > 0);
        unsafe { SetWindowPos(hwnd, 0, 0, 0, limits.minimum.x, limits.minimum.y, 0x16) };
        // Direct undersizing must also recover, because SetWindowPos is not
        // obliged to honor the interactive WM_GETMINMAXINFO limit.
        unsafe { SetWindowPos(hwnd, 0, 0, 0, limits.minimum.x, 300, 0x16) };
        let mut client = Rect::default();
        let mut origin = [0i32; 2];
        assert_ne!(unsafe { GetClientRect(hwnd, &mut client) }, 0);
        assert_ne!(unsafe { client_origin(hwnd, &mut origin) }, 0);
        let mut boxes: Vec<Rect> = Vec::new();
        let (font, dpi) = PANEL.with(|slot| {
            let slot = slot.borrow();
            let p = slot.as_ref().unwrap();
            (p.font, p.dpi)
        });
        for (id, _, label, _) in controls() {
            let mut rect = Rect::default();
            assert_ne!(unsafe { GetWindowRect(child(hwnd, id), &mut rect) }, 0);
            rect.l -= origin[0];
            rect.r -= origin[0];
            rect.t -= origin[1];
            rect.b -= origin[1];
            assert!(rect.l >= 0 && rect.t >= 0 && rect.r <= client.r && rect.b <= client.b);
            assert!(rect.l < rect.r && rect.t < rect.b);
            assert!(
                boxes
                    .iter()
                    .all(|other| rect.l.max(other.l) >= rect.r.min(other.r)
                        || rect.t.max(other.t) >= rect.b.min(other.b)),
                "overlapping native child {id}"
            );
            if id == CONTENT {
                assert!(rect.b - rect.t >= 96 * dpi as i32 / 96);
            } else if id != STATUS {
                assert!(rect.r - rect.l >= label_width(hwnd, font, label) + 8);
            }
            boxes.push(rect);
        }
    }
    click(hwnd, CLOSE);
    idle(&app);
}

#[test]
#[ignore = "isolated native H01 buttons own real HWNDs"]
fn native_help_first_steps_open_existing_destinations_without_start() {
    let owner = Owner::new();
    for id in [LISTENING, PERFORMANCE, LEARNING] {
        let mut app = owner.app();
        let source = app.book.project.snapshot();
        let hwnd = owner.open(&app);
        assert_ne!(unsafe { IsWindowEnabled(child(hwnd, id)) }, 0);
        click(hwnd, id);
        assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        assert_ne!(unsafe { IsWindowEnabled(owner.hwnd) }, 0);
        assert!(!app.workspace.learning && !app.game.open);
        idle(&app);
        let serial = request().unwrap();
        owner.consume(&mut app, serial);
        assert!(request().is_none());
        assert!(source.matches(&app.book.project));
        assert!(app.hud_error.is_none(), "{:?}", app.hud_error);
        idle(&app);
        match id {
            LISTENING => assert!(workspace::primary(&app) && !app.workspace.learning),
            LEARNING => {
                assert!(workspace::learning_visible(&app));
                assert_eq!(app.workspace.learning_tab, workspace::LearningTab::Profile);
                assert_eq!(app.workspace.focus, Some(workspace::Action::Assess));
            }
            PERFORMANCE => {
                assert!(app.game.open);
                let deadline = Instant::now() + Duration::from_secs(5);
                while app.game.loading() {
                    assert!(Instant::now() < deadline);
                    game::tick(owner.hwnd, &mut app);
                    std::thread::yield_now();
                }
                assert!(app.game.acapella.is_some(), "{}", app.game.status);
                idle(&app);
                game::discard_setup(owner.hwnd, &mut app);
            }
            _ => unreachable!(),
        }
        owner.consume(&mut app, serial); // Consumed command cannot replay.
        idle(&app);
    }
    assert!(!owner.root.join("help-settings.v1").exists());
}

#[test]
#[ignore = "isolated native H01 buttons own real HWNDs"]
fn native_help_cancel_reopen_and_old_messages_cannot_retarget_navigation() {
    let owner = Owner::new();
    let mut app = owner.app();
    let source = app.book.project.snapshot();
    let hwnd = owner.open(&app);
    click(hwnd, CLOSE);
    assert!(request().is_none());
    assert!(!app.workspace.learning && !app.game.open);
    let hwnd = owner.open(&app);
    click(hwnd, LEARNING);
    let old = request().unwrap();
    let hwnd = owner.open(&app);
    owner.consume(&mut app, old);
    assert!(request().is_none() && !app.workspace.learning);
    click(hwnd, LISTENING);
    let new = request().unwrap();
    assert_ne!(old, new);
    owner.consume(&mut app, old);
    assert_eq!(request(), Some(new));
    owner.consume(&mut app, new);
    assert!(request().is_none() && !app.workspace.learning && !app.game.open);
    assert!(source.matches(&app.book.project));
    idle(&app);
}

#[test]
#[ignore = "isolated native H01 buttons own real HWNDs"]
fn native_help_changed_source_and_dirty_bindings_refuse_first_step_commands() {
    let owner = Owner::new();
    let mut app = owner.app();
    let id = app.book.project.ids()[0];
    let mut edit = app.book.project.edit(id);
    edit.velocity = Some(12);
    app.book.project.set(&[(id, edit)]).unwrap();
    app.book.changed();
    assert!(app.book.dirty());
    let draft = app.book.project.snapshot();
    for id in [LEARNING, LISTENING] {
        let hwnd = owner.open(&app);
        assert_eq!(unsafe { IsWindowEnabled(child(hwnd, PERFORMANCE)) }, 0);
        click(hwnd, id);
        owner.consume(&mut app, request().unwrap());
        assert!(app.book.dirty() && draft.matches(&app.book.project));
        idle(&app);
    }
    // A covering source/text editor remains its current owner. Neither a
    // first-step button nor a forged disabled command can dismiss its draft.
    app.book.open = true;
    let hwnd = owner.open(&app);
    for id in [LISTENING, PERFORMANCE, LEARNING] {
        assert_eq!(unsafe { IsWindowEnabled(child(hwnd, id)) }, 0);
        unsafe { SendMessageW(hwnd, 0x111, id, 0) };
        assert!(request().is_none());
    }
    click(hwnd, CLOSE);
    assert!(app.book.open && app.book.dirty() && draft.matches(&app.book.project));
    app.book.open = false;
    let hwnd = owner.open(&app);
    click(hwnd, LEARNING);
    let serial = request().unwrap();
    // Even identical bytes reopened under a new Book have a new source owner.
    app.book = crate::notes::Book::read(&owner.root.join("one-note.mid"), SCORE).unwrap();
    app.book.open = false;
    owner.consume(&mut app, serial);
    assert!(!app.workspace.learning && !app.game.open);
    assert!(app.hud_error.as_deref().unwrap().contains("изменились"));
    shortcuts::editor(owner.hwnd, &mut app);
    app.preferences.as_mut().unwrap().draft.0[0] = 0;
    let hwnd = owner.open(&app);
    for id in [LISTENING, PERFORMANCE, LEARNING] {
        assert_eq!(unsafe { IsWindowEnabled(child(hwnd, id)) }, 0);
        unsafe { SendMessageW(hwnd, 0x111, id, 0) };
        assert!(request().is_none());
        assert_ne!(unsafe { IsWindow(hwnd) }, 0);
    }
    assert!(PANEL.with(|slot| {
        slot.borrow()
            .as_ref()
            .unwrap()
            .body()
            .contains("изменения клавиш")
    }));
    click(hwnd, CLOSE);
    assert_eq!(app.preferences.as_ref().unwrap().draft.0[0], 0);
    assert_ne!(app.keys.0[0], 0);
    idle(&app);
}

#[test]
#[ignore = "isolated native H01 buttons own real HWNDs"]
fn native_help_loading_and_empty_source_keep_required_first_steps_explicit() {
    let owner = Owner::new();
    let mut app = owner.app();
    app.book = crate::notes::Book::empty_home(&owner.root.join("empty.pianino")).unwrap();
    let hwnd = owner.open(&app);
    assert_eq!(unsafe { IsWindowEnabled(child(hwnd, PERFORMANCE)) }, 0);
    assert_ne!(unsafe { IsWindowEnabled(child(hwnd, LISTENING)) }, 0);
    assert_ne!(unsafe { IsWindowEnabled(child(hwnd, LEARNING)) }, 0);
    let (send, receive) = std::sync::mpsc::channel();
    PANEL.with(|slot| {
        let mut slot = slot.borrow_mut();
        let panel = slot.as_mut().unwrap();
        panel.pending = Some(Pending {
            kind: 3,
            work: std::thread::spawn(move || {
                receive.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(Completed::Instruction("Owned test document".into()))
            }),
        });
        panel.update(false);
    });
    unsafe { SendMessageW(hwnd, 0x111, LEARNING, 0) };
    assert!(request().is_none());
    assert_ne!(unsafe { IsWindow(hwnd) }, 0);
    click(hwnd, CLOSE);
    send.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while unsafe { IsWindow(hwnd) } != 0 {
        assert!(Instant::now() < deadline);
        poll(hwnd);
        std::thread::yield_now();
    }
    assert!(request().is_none() && !app.workspace.learning);
    let hwnd = owner.open(&app);
    click(hwnd, LISTENING);
    owner.consume(&mut app, request().unwrap());
    assert!(app.book.is_home() && !app.loading.active());
    assert_eq!(app.focus, Some(0));
    idle(&app);
}
