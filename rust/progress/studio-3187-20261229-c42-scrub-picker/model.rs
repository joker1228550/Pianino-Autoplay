//! Host-side contract model. The unmodified production playback.rs is loaded
//! by path below. Only its native calls, layout and surrounding App are modeled.
#![allow(dead_code, non_snake_case)]

mod win {
    use std::cell::Cell;

    type Handle = usize;
    thread_local! {
        static CAPTURE: Cell<Handle> = const { Cell::new(0) };
        static RELEASES: Cell<usize> = const { Cell::new(0) };
    }
    unsafe fn SetCapture(hwnd: Handle) -> Handle {
        CAPTURE.replace(hwnd)
    }
    unsafe fn ReleaseCapture() -> i32 {
        CAPTURE.set(0);
        RELEASES.set(RELEASES.get() + 1);
        1
    }
    #[unsafe(export_name = "GetCapture")]
    extern "system" fn modeled_GetCapture() -> Handle {
        CAPTURE.get()
    }
    fn invalidate(_: Handle) {}
    fn refresh(_: Handle, _: &mut App) {}

    enum Phase {
        Ready,
    }
    #[derive(Default)]
    struct Player {
        frame: u64,
        seeks: usize,
    }
    struct Repeat {
        run_id: u64,
        enabled: bool,
        completed: u64,
        armed: bool,
        start: u64,
        end: u64,
    }
    impl Player {
        fn set_repeat(&mut self, _: bool) -> Result<(), &'static str> {
            Ok(())
        }
        fn can_seek(&self) -> bool {
            true
        }
        fn seek(&mut self, frame: u64) -> Result<(), &'static str> {
            self.frame = frame;
            self.seeks += 1;
            Ok(())
        }
        fn read(&self) -> (Phase, u64) {
            (Phase::Ready, self.frame)
        }
        fn repeat_snapshot(&self) -> Repeat {
            Repeat {
                run_id: 0,
                enabled: false,
                completed: 0,
                armed: false,
                start: 0,
                end: 100,
            }
        }
    }
    struct Loading;
    impl Loading {
        fn active(&self) -> bool {
            false
        }
    }
    struct App {
        ci: bool,
        visible: bool,
        audition: Option<(usize, Player)>,
        loading: Loading,
        duration: u64,
        player: Player,
        hud_error: Option<String>,
        scrub_frame: Option<u64>,
        pressed: Option<usize>,
        focus: Option<usize>,
    }
    impl App {
        fn staged(&self) -> bool {
            false
        }
    }
    mod music {
        pub(super) mod quick {
            pub(in super::super) fn visible(app: &super::super::App) -> bool {
                app.visible
            }
        }
    }
    mod playback_settings {
        pub(super) struct Settings {
            pub(super) loop_enabled: bool,
        }
        pub(super) fn defaults(_: bool) -> Result<Settings, &'static str> {
            Ok(Settings { loop_enabled: false })
        }
    }
    mod canvas {
        pub(super) struct Layout;
        impl Layout {
            pub(super) fn scrub_at(&self, x: i32, y: i32, duration: u64, drag: bool) -> Option<u64> {
                (duration != 0 && (drag || y == 100))
                    .then_some((x.max(0) as u64).min(duration.saturating_sub(1)))
            }
        }
    }

    #[path = "__PLAYBACK_SOURCE__"]
    mod playback;

    fn app() -> App {
        CAPTURE.set(0);
        RELEASES.set(0);
        App {
            ci: true,
            visible: true,
            audition: None,
            loading: Loading,
            duration: 100,
            player: Player { frame: 20, seeks: 0 },
            hud_error: None,
            scrub_frame: None,
            pressed: None,
            focus: None,
        }
    }
    fn send(app: &mut App, msg: u32, x: isize) -> bool {
        playback::scrub(1, app, &canvas::Layout, msg, (100 << 16) | x)
    }
    fn start(app: &mut App) {
        assert!(send(app, 0x201, 25));
        assert_eq!((CAPTURE.get(), app.scrub_frame), (1, Some(25)));
    }

    pub(super) fn run() -> bool {
        let owner = std::cell::RefCell::new(app());
        start(&mut owner.borrow_mut());
        // The accepted native dialog is entered with the same RefMut held
        // by window_proc. Match its exact try_borrow_mut refusal boundary.
        let mut skipped = 0;
        {
            #[allow(unused_mut)]
            let mut outer = owner.borrow_mut();
            #[cfg(cancel_before_picker)]
            playback::cancel_scrub(1, &mut outer);
            let _ = &outer;
            for msg in [0x215, 0x08] {
                if msg == 0x215 { unsafe { ReleaseCapture() }; }
                if let Ok(mut app) = owner.try_borrow_mut() {
                    send(&mut app, msg, 0);
                } else { skipped += 1; }
            }
        }
        let pending = owner.borrow().scrub_frame.is_some();
        let capture = CAPTURE.get();
        let before = owner.borrow().player.frame;
        send(&mut owner.borrow_mut(), 0x202, 75);
        let after = owner.borrow().player.frame;
        println!("{{\"skipped_callbacks\":{skipped},\"pending\":{pending},\"capture\":{capture},\"before\":{before},\"after\":{after}}}");
        !pending && after == before
    }
}

fn main() {
    if !win::run() {
        std::process::exit(1);
    }
}
