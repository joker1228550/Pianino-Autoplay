//! L02 named modes use the actual document, review and P09 owners. The CI
//! player is silent; no physical output, input observer or game window opens.
use super::*;
use music::context::{self, Item};
use pianino_neon::acapella::profile::{Mode as ProfileMode, Profile, Store as Profiles};
use std::{
    ffi::OsString,
    fs,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const SCORE: &[u8] =
    b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x0c\0\x90\x3c\x64\x60\x80\x3c\0\0\xff\x2f\0";

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

struct Fixture {
    hwnd: Handle,
    root: PathBuf,
    song: crate::library::Song,
    index: Vec<u8>,
    profile: Vec<u8>,
    previous_library: Option<OsString>,
    previous_pause: Option<OsString>,
}
impl Fixture {
    fn new(saved_mode: ProfileMode) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pianino-library-game-mode-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let source = root.join("named-mode.mid");
        fs::write(&source, SCORE).unwrap();
        let library_root = root.join("library");
        let mut library = crate::library::Library::open(library_root.clone()).unwrap();
        library
            .add(vec![(source, pianino_midi::project_file::sha256(SCORE))])
            .unwrap();
        let song = library.songs()[0].clone();
        let profile_root = library_root.join("P09");
        fs::create_dir(&profile_root).unwrap();
        let profile = Profile {
            mode: saved_mode,
            ..Profile::default()
        };
        Profiles::new(&profile_root).save(&profile, None).unwrap();
        let previous_library = std::env::var_os("PIANINO_LIBRARY_DIR");
        let previous_pause = std::env::var_os("PIANINO_PAUSE_LOCAL_LOAD");
        // These native cases are ignored in the shared test process and run
        // by exact name in an isolated process, like the existing UI routes.
        unsafe {
            std::env::set_var("PIANINO_LIBRARY_DIR", &library_root);
            std::env::remove_var("PIANINO_PAUSE_LOCAL_LOAD");
        }
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Library game mode route").as_ptr(),
                0,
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
            index: fs::read(library_root.join("music.pnlib")).unwrap(),
            profile: fs::read(profile_root.join("acapella.v1")).unwrap(),
            root,
            song,
            previous_library,
            previous_pause,
        }
    }

    fn profile_path(&self) -> PathBuf {
        self.root.join("library/P09/acapella.v1")
    }

    fn source_unchanged(&self) {
        assert_eq!(fs::read(&self.song.path).unwrap(), SCORE);
        assert_eq!(
            fs::read(self.root.join("library/music.pnlib")).unwrap(),
            self.index
        );
    }

    fn unchanged(&self) {
        self.source_unchanged();
        assert_eq!(fs::read(self.profile_path()).unwrap(), self.profile);
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            for (name, value) in [
                ("PIANINO_LIBRARY_DIR", &self.previous_library),
                ("PIANINO_PAUSE_LOCAL_LOAD", &self.previous_pause),
            ] {
                if let Some(value) = value {
                    std::env::set_var(name, value);
                } else {
                    std::env::remove_var(name);
                }
            }
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn app() -> App {
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.book.open = false;
    app.focused = true;
    app
}

fn choose(fixture: &Fixture, app: &mut App, item: Item) {
    if app.music.is_none() {
        music::open(fixture.hwnd, app);
    }
    let layout = canvas::Layout::new(880, 520, 96).with_app(app);
    let panel = app.music.as_mut().expect("ordinary library route opens");
    assert!(context::open(panel, &layout, None, None));
    if matches!(item, Item::Automatic | Item::Manual) {
        context::invoke(fixture.hwnd, app, Item::Game);
        assert!(context::enabled(app, item));
        assert!(!app.loading.active() && !app.game.open);
        fixture.unchanged();
    }
    context::invoke(fixture.hwnd, app, item);
    assert!(app.loading.active(), "{:?}", app.hud_error);
}

fn finish_load(fixture: &Fixture, app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.loading.active() {
        assert!(Instant::now() < deadline, "document worker did not finish");
        assert_eq!(
            document::loading_route(fixture.hwnd, app, 0x113, 58, 0),
            Some(0)
        );
        playlist::after_message(fixture.hwnd, app);
        thread::yield_now();
    }
}

fn finish_review(fixture: &Fixture, app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.game.loading() {
        assert!(Instant::now() < deadline, "review worker did not finish");
        tick(fixture.hwnd, app);
        thread::yield_now();
    }
}

fn idle_draft(app: &App, expected: ProfileMode) {
    let panel = app.game.acapella.as_ref().expect("P09 preparation opens");
    assert_eq!(panel.profile.mode, expected);
    assert_eq!(panel.metric(129), 0, "Settings remains the initial page");
    assert_eq!(panel.metric(140), 0, "no endpoint inventory or scan starts");
    assert_eq!(panel.metric(141), 0, "no game performance starts");
    assert_eq!(panel.metric(153), 0, "no target window is selected");
    assert!(!app.player.read().0.busy());
    assert!(app.pressed.is_none() && app.manual.is_none() && app.practice.is_none());
}

#[test]
#[ignore = "exact native runner isolates the library environment and HWND"]
fn native_library_named_modes_open_exact_preparation_without_start_or_profile_write() {
    for (item, saved, expected) in [
        (Item::Automatic, ProfileMode::Chords, ProfileMode::Automatic),
        (Item::Manual, ProfileMode::Automatic, ProfileMode::Chords),
        (
            Item::Manual,
            ProfileMode::Continuous,
            ProfileMode::Continuous,
        ),
    ] {
        let fixture = Fixture::new(saved);
        let mut app = app();
        choose(&fixture, &mut app, item);
        finish_load(&fixture, &mut app);
        assert!(app.music.is_none());
        assert_eq!(app.music_link, Some((fixture.song.id, fixture.song.digest)));
        assert_eq!(app.book.project.bytes(), SCORE);
        finish_review(&fixture, &mut app);
        idle_draft(&app, expected);
        assert_eq!(
            app.game.acapella.as_ref().unwrap().profile_changed(),
            saved != expected,
            "the named mode changes only the unsaved profile draft"
        );
        assert_eq!(workspace::mode(&app), workspace::Mode::Automatic);
        fixture.unchanged();
        // G02 Back asks how to resolve a changed draft. Its default Keep
        // must retain the named mode without writing it or changing Studio.
        command(fixture.hwnd, &mut app, acapella::BACK);
        if saved != expected {
            let panel = app
                .game
                .acapella
                .as_ref()
                .expect("changed draft is retained");
            assert!(panel.exit_pending());
            assert_eq!(panel.focused(), Some(acapella::EXIT_KEEP));
            assert_eq!(panel.profile.mode, expected);
            fixture.unchanged();
            assert_eq!(workspace::mode(&app), workspace::Mode::Automatic);
            command(fixture.hwnd, &mut app, 13);
            assert!(!app.game.acapella.as_ref().unwrap().exit_pending());
            idle_draft(&app, expected);
            fixture.unchanged();
            assert_eq!(workspace::mode(&app), workspace::Mode::Automatic);
            command(fixture.hwnd, &mut app, acapella::BACK);
            assert!(app.game.acapella.as_ref().unwrap().exit_pending());
            // Only an explicit Discard abandons the changed mode. A saved
            // Continuous mode selected through Manual needs no such prompt.
            command(fixture.hwnd, &mut app, acapella::EXIT_DISCARD);
        }
        assert!(app.game.acapella.is_none());
        assert_eq!(workspace::mode(&app), workspace::Mode::Automatic);
        assert!(!app.player.read().0.busy());
        fixture.unchanged();
        command(fixture.hwnd, &mut app, 27);
        assert!(!app.game.open);
    }
}

#[test]
#[ignore = "exact native runner isolates the library environment and HWND"]
fn native_library_manual_choice_commits_only_on_explicit_save_and_returns_idle() {
    let fixture = Fixture::new(ProfileMode::Automatic);
    let mut app = app();
    choose(&fixture, &mut app, Item::Manual);
    finish_load(&fixture, &mut app);
    finish_review(&fixture, &mut app);
    idle_draft(&app, ProfileMode::Chords);
    fixture.unchanged();
    assert_eq!(workspace::mode(&app), workspace::Mode::Automatic);
    command(fixture.hwnd, &mut app, acapella::SAVE_PROFILE);
    let panel = app.game.acapella.as_ref().unwrap();
    assert!(!panel.error, "{}", panel.status);
    assert!(!panel.profile_changed());
    assert_eq!(workspace::mode(&app), workspace::Mode::Manual);
    assert_eq!(panel.metric(141), 0);
    assert_eq!(panel.metric(153), 0);
    assert_eq!(
        Profiles::new(&fixture.root.join("library/P09"))
            .load()
            .unwrap()
            .unwrap()
            .mode,
        ProfileMode::Chords
    );
    command(fixture.hwnd, &mut app, acapella::BACK);
    assert!(app.game.acapella.is_none() && !app.game.open);
    assert!(app.manual.is_some());
    assert!(!app.player.read().0.busy() && app.pressed.is_none());
    assert_eq!(app.book.project.bytes(), SCORE);
    fixture.source_unchanged();
    assert!(workspace::leave_for_navigation(fixture.hwnd, &mut app));
}

#[test]
#[ignore = "exact native runner isolates the library environment and HWND"]
fn native_library_mode_cancel_and_review_close_cannot_replay_into_a_later_open() {
    let fixture = Fixture::new(ProfileMode::Automatic);
    let mut app = app();
    let original = app.book.project.snapshot();
    unsafe { std::env::set_var("PIANINO_PAUSE_LOCAL_LOAD", "named-mode.mid") };
    choose(&fixture, &mut app, Item::Manual);
    let deadline = Instant::now() + Duration::from_secs(10);
    while document::loading_route(fixture.hwnd, &mut app, 0x8152, 691, 1) != Some(1) {
        assert!(
            Instant::now() < deadline,
            "reader did not reach real decode"
        );
        thread::yield_now();
    }
    assert_eq!(
        document::loading_route(fixture.hwnd, &mut app, 0x100, 27, 0),
        Some(0)
    );
    finish_load(&fixture, &mut app);
    assert!(original.matches(&app.book.project));
    assert!(app.music.is_some() && !app.game.open && app.game.acapella.is_none());
    fixture.unchanged();
    unsafe { std::env::remove_var("PIANINO_PAUSE_LOCAL_LOAD") };

    // An ordinary retry owns no game intent from the cancelled Manual load.
    choose(&fixture, &mut app, Item::Open);
    finish_load(&fixture, &mut app);
    assert!(!app.game.open && app.game.acapella.is_none());
    assert_eq!(app.book.project.bytes(), SCORE);
    choose(&fixture, &mut app, Item::Manual);
    finish_load(&fixture, &mut app);
    assert_eq!(app.game.next_acapella, Some(workspace::Mode::Manual));
    assert!(app.game.loading());
    command(fixture.hwnd, &mut app, 27);
    assert!(!app.game.open && app.game.next_acapella.is_none());
    finish_review(&fixture, &mut app);
    assert!(app.game.acapella.is_none());

    // F9 now opens its ordinary review only, even after the old result joins.
    open(fixture.hwnd, &mut app);
    finish_review(&fixture, &mut app);
    assert!(app.game.open && app.game.draft.is_some());
    assert!(app.game.acapella.is_none() && app.game.next_acapella.is_none());
    assert!(!app.player.read().0.busy());
    fixture.unchanged();
    command(fixture.hwnd, &mut app, 27);
}
