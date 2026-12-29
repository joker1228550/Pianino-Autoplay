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
            player: Player::default(),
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
        let mut focus = app();
        start(&mut focus);
        assert!(!send(&mut focus, 0x08, 0));
        let focus_capture = CAPTURE.get();
        assert!(!send(&mut focus, 0x202, 75));
        let up_capture = CAPTURE.get();
        let focus_ok = focus_capture == 0 && up_capture == 0
            && focus.scrub_frame.is_none() && focus.player.seeks == 0;

        let mut normal = app();
        start(&mut normal);
        assert!(send(&mut normal, 0x202, 75));
        let normal_ok = CAPTURE.get() == 0 && normal.scrub_frame.is_none()
            && normal.player.frame == 75 && normal.player.seeks == 1;

        let mut transfer = app();
        start(&mut transfer);
        unsafe { SetCapture(2) };
        assert!(!send(&mut transfer, 0x215, 0));
        assert!(!send(&mut transfer, 0x08, 0));
        assert!(!send(&mut transfer, 0x202, 75));
        let transfer_ok = CAPTURE.get() == 2 && RELEASES.get() == 0
            && transfer.scrub_frame.is_none() && transfer.player.seeks == 0;

        // The real App RefCell may reject a synchronous capture-change
        // callback while another route holds it. Later focus loss must clear
        // the stale drag without releasing the new window's capture.
        let mut stale = app();
        start(&mut stale);
        unsafe { SetCapture(2) };
        assert!(!send(&mut stale, 0x08, 0));
        let stale_ok = CAPTURE.get() == 2 && RELEASES.get() == 0
            && stale.scrub_frame.is_none() && stale.player.seeks == 0;

        println!(concat!(
            "{{\"focus_capture\":{},\"late_up_capture\":{},",
            "\"focus_cancel\":{},\"normal_commit\":{},",
            "\"capture_transfer\":{},\"stale_transfer\":{}}}"
        ), focus_capture, up_capture, focus_ok, normal_ok, transfer_ok, stale_ok);
        focus_ok && normal_ok && transfer_ok && stale_ok
    }
}

fn main() {
    if !win::run() {
        std::process::exit(1);
    }
}
