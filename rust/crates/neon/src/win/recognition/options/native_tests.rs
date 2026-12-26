//! Native Apply and Cancel against the owning recognition state. The fixture
//! has only the queue-path control and an immutable result observation; no
//! queue directory, model, helper, sound or recognition task is created.
use super::*;
use crate::win::recognition as queue;

#[link(name = "user32")]
unsafe extern "system" {
    fn SetFocus(hwnd: Handle) -> Handle;
    fn PeekMessageW(message: *mut Msg, hwnd: Handle, first: u32, last: u32, remove: u32) -> i32;
}

struct QueueWindow {
    hwnd: Handle,
    root: PathBuf,
}

impl QueueWindow {
    fn new(initial: Options) -> Self {
        let module = unsafe { GetModuleHandleW(null()) };
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Options apply owner").as_ptr(),
                0x00cf0000,
                0,
                0,
                400,
                300,
                0,
                0,
                module,
                0,
            )
        };
        assert_ne!(hwnd, 0);
        let root = std::env::temp_dir().join("pianino-options-ui-no-queue");
        assert_ne!(
            unsafe {
                CreateWindowExW(
                    0,
                    wide("EDIT").as_ptr(),
                    wide(&root.to_string_lossy()).as_ptr(),
                    BASE | EDIT,
                    0,
                    0,
                    260,
                    28,
                    hwnd,
                    queue::ROOT,
                    module,
                    0,
                )
            },
            0
        );
        let job = Job {
            id: "a".repeat(32),
            attempt: Some(1),
            phase: protocol::Phase::Ready,
        };
        queue::PANEL.with(|slot| {
            assert!(slot.borrow().is_none());
            slot.replace(Some(queue::Panel {
                hwnd,
                owner: 0,
                serial: 0,
                closing: false,
                ci: true,
                exe: PathBuf::new(),
                root: Some(root.clone()),
                engine: Some(Engine::BasicPitch),
                rows: Vec::new(),
                fresh: true,
                pending: None,
                worker: None,
                progress: None,
                font: 0,
                needs_refresh: false,
                proposal: None,
                verified: Some((
                    job,
                    VerifiedResult {
                        digest: "1".repeat(64),
                        outcome: Some("2".repeat(64)),
                        studio: protocol::StudioResult::Original,
                        settings: Some(("observed-settings-fixture".into(), initial)),
                    },
                )),
                checked_cache: None,
                last_poll: Instant::now(),
                options: initial,
                listening: None,
                audition_epoch: 0,
                model_history: pianino_neon::model_package::ModelHistory::default(),
                model_store: None,
                model_snapshot: None,
            }));
        });
        Self { hwnd, root }
    }

    fn editor(&self) -> Handle {
        let draft = queue::PANEL.with(|slot| slot.borrow().as_ref().unwrap().options);
        open(self.hwnd, Some(self.root.clone()), draft, None).unwrap();
        let hwnd = EDITOR.with(|slot| slot.borrow().as_ref().unwrap().hwnd);
        unsafe { SetFocus(item(hwnd, THREADS)) };
        hwnd
    }

    fn assert_settings(&self, future: Options, captured: Options) {
        queue::PANEL.with(|slot| {
            let slot = slot.borrow();
            let panel = slot.as_ref().unwrap();
            assert_eq!(panel.hwnd, self.hwnd);
            assert_eq!(panel.options, future);
            assert_eq!(
                panel
                    .verified
                    .as_ref()
                    .unwrap()
                    .1
                    .settings
                    .as_ref()
                    .unwrap()
                    .1,
                captured
            );
            assert!(panel.pending.is_none());
            assert!(panel.worker.is_none());
            let Options::BasicPitch(future) = panel.options else {
                panic!("unexpected future engine");
            };
            let Options::BasicPitch(captured) = panel
                .verified
                .as_ref()
                .unwrap()
                .1
                .settings
                .as_ref()
                .unwrap()
                .1
            else {
                panic!("unexpected captured engine");
            };
            eprintln!(
                "PN_OPTIONS_SETTINGS_READBACK future={} captured={}",
                future.threads, captured.threads
            );
        });
    }
}

impl Drop for QueueWindow {
    fn drop(&mut self) {
        close();
        queue::PANEL.with(|slot| slot.take());
        unsafe { DestroyWindow(self.hwnd) };
    }
}

fn threads(value: u8) -> Options {
    Options::BasicPitch(BasicPitch {
        threads: value,
        ..BasicPitch::default()
    })
}

fn ended() {
    assert!(!queue::translate(&mut Msg::default()));
    assert!(EDITOR.with(|slot| slot.borrow().is_none()));
}

#[test]
#[ignore = "isolated actual Windows keyboard/lifetime fixture"]
fn native_apply_and_keyboard_preserve_cancelled_and_captured_settings() {
    std::thread::spawn(|| {
        let initial = threads(1);
        let window = QueueWindow::new(initial);
        let hwnd = window.editor();
        let font = EDITOR.with(|slot| {
            let held = slot.borrow();
            let font = held.as_ref().unwrap().font;
            let suggested = Rect::default();
            unsafe {
                SendMessageW(
                    hwnd,
                    0x2e0,
                    96 | (96 << 16),
                    (&suggested as *const Rect) as isize,
                )
            };
            assert!(LAYOUT_PENDING.get());
            assert_eq!(held.as_ref().unwrap().font, font);
            font
        });
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut wake = Msg::default();
        while unsafe { PeekMessageW(&mut wake, 0, modal_owner::WAKE, modal_owner::WAKE, 1) } == 0 {
            assert!(
                Instant::now() < deadline,
                "deferred DPI did not wake the common queue pump"
            );
            std::thread::yield_now();
        }
        assert_eq!(wake.hwnd, 0);
        assert!(!queue::translate(&mut wake));
        assert!(!LAYOUT_PENDING.get());
        let current_font = EDITOR.with(|slot| slot.borrow().as_ref().unwrap().font);
        assert_ne!(current_font, font);
        assert_eq!(
            unsafe { SendMessageW(item(hwnd, THREADS), 0x31, 0, 0) } as Handle,
            current_font
        );
        eprintln!("PN_OPTIONS_QUEUED_DPI_OBSERVED");
        put(hwnd, THREADS, "2");
        eprintln!("PN_OPTIONS_APPLY_CANCEL_BOUNDARY");
        unsafe { SendMessageW(item(hwnd, APPLY), 0xf5, 0, 0) };
        ended();
        window.assert_settings(threads(2), initial);

        let hwnd = window.editor();
        put(hwnd, THREADS, "3");
        unsafe { SendMessageW(item(hwnd, CANCEL), 0xf5, 0, 0) };
        ended();
        window.assert_settings(threads(2), initial);

        for (key, scan, value, expected) in [(27, 1, "4", 2), (13, 28, "5", 5)] {
            let hwnd = window.editor();
            put(hwnd, THREADS, value);
            let mut message = Msg {
                hwnd: item(hwnd, THREADS),
                msg: 0x100,
                wp: key,
                lp: 1 | (scan << 16),
                ..Msg::default()
            };
            assert!(queue::translate(&mut message));
            ended();
            window.assert_settings(threads(expected), initial);
        }
    })
    .join()
    .unwrap();
}
