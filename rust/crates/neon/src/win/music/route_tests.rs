//! Bind the actual external producer clicks to the current R2 paint, pointer
//! and UIA geometry, then exercise the ordinary durable collection route.
use super::*;
use std::{ffi::OsString, sync::atomic::Ordering};

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

struct Fixture {
    hwnd: Handle,
    root: PathBuf,
    previous: Option<OsString>,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pianino-catalog-library-route-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let previous = std::env::var_os("PIANINO_LIBRARY_DIR");
        // The exact native runner gives this ignored case its own process.
        unsafe { std::env::set_var("PIANINO_LIBRARY_DIR", root.join("library")) };
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("Catalog library route regression").as_ptr(),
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
            root,
            previous,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            match &self.previous {
                Some(value) => std::env::set_var("PIANINO_LIBRARY_DIR", value),
                None => std::env::remove_var("PIANINO_LIBRARY_DIR"),
            }
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn point(point: (i32, i32)) -> isize {
    (point.1 as isize) << 16 | point.0 as isize
}

fn scenario(name: &str, script: &str) {
    let prelude = script.split_once("returns to Studio").unwrap().0;
    let size: Vec<i32> = prelude
        .lines()
        .find_map(|line| line.trim().strip_prefix("Set-PianinoClientSize "))
        .unwrap()
        .split_whitespace()
        .map(|number| number.parse().unwrap())
        .collect();
    assert_eq!(size.len(), 2, "{name}: explicit producer client size");
    let clicks: Vec<(i32, i32)> = prelude
        .lines()
        .filter_map(|line| line.trim().strip_prefix("$window.ClickSync("))
        .map(|line| {
            let (x, y) = line.strip_suffix(')').unwrap().split_once(',').unwrap();
            (x.parse().unwrap(), y.parse().unwrap())
        })
        .collect();
    let titles: Vec<&str> = prelude
        .lines()
        .filter_map(|line| line.trim().strip_prefix("$window.TypeScore('"))
        .map(|line| line.split_once("')").unwrap().0)
        .collect();
    assert!(
        !titles.is_empty(),
        "{name}: producer must create collections"
    );
    assert_eq!(clicks.len(), titles.len() + 2);
    // No later fixed coordinate can silently escape the layout regression.
    assert_eq!(script.matches("$window.ClickSync(").count(), clicks.len());

    let fixture = Fixture::new();
    let hwnd = fixture.hwnd;
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.focused = true;
    app.book.open = false;
    let source = app.book.project.snapshot();
    let transport = app.player.read();
    let layout = |app: &App| canvas::Layout::new(size[0], size[1], 96).with_app(app);
    let l = layout(&app);
    assert_eq!(
        l.workspace_hit(&app, clicks[0].0, clicks[0].1),
        Some(workspace::Action::Library),
        "{name}: the producer must hit the actual Compositions button"
    );
    assert!(workspace::route(
        hwnd,
        &mut app,
        &l,
        0x201,
        1,
        point(clicks[0])
    ));
    let l = layout(&app);
    let panel = app.music.as_ref().expect("actual Library route opens");
    assert_eq!(l.music_hit(panel, clicks[1].0, clicks[1].1), Some(Sets));
    let controls = l.accessible_music(panel);
    let sets = controls
        .iter()
        .find(|(action, _, _)| *action == Sets)
        .unwrap();
    assert!(
        sets.1
            .contains(f64::from(clicks[1].0), f64::from(clicks[1].1))
    );
    // Both header rows and both sides use the same actual paint/UIA/pointer
    // geometry. A fixed producer point must reach that geometry above.
    for (action, bounds, _) in controls {
        let x = bounds.x + bounds.width / 2.;
        let y = bounds.y + bounds.height / 2.;
        assert_eq!(l.music_hit(panel, x as i32, y as i32), Some(action));
    }
    assert!(route(hwnd, &mut app, &l, 0x201, 1, point(clicks[1])));
    assert!(app.music.as_ref().unwrap().picker.is_some());

    for (index, title) in titles.iter().enumerate() {
        let l = layout(&app);
        let panel = app.music.as_ref().unwrap();
        let picker = panel.picker.as_ref().unwrap();
        let click = clicks[index + 2];
        assert_eq!(
            l.sets_hit(panel, picker, click.0, click.1),
            Some(SetAction::Create)
        );
        assert!(route(hwnd, &mut app, &l, 0x201, 1, point(click)));
        assert_eq!(
            app.music.as_ref().unwrap().picker.as_ref().unwrap().editing,
            Some(SetAction::Create)
        );
        for unit in title.encode_utf16() {
            assert!(route(hwnd, &mut app, &l, 0x102, unit.into(), 0));
        }
        assert!(route(hwnd, &mut app, &l, 0x100, 13, 0));
        let panel = app.music.as_ref().unwrap();
        assert!(panel.picker.as_ref().unwrap().editing.is_none());
        assert_eq!(panel.lib.sets().len(), index + 1);
        assert_eq!(panel.lib.sets()[index].title, *title);
        assert!(panel.lib.sets()[index].members.is_empty());
    }
    let l = layout(&app);
    let panel = app.music.as_ref().unwrap();
    let picker = panel.picker.as_ref().unwrap();
    for (action, bounds, _) in l.accessible_sets(panel, picker) {
        let x = bounds.x + bounds.width / 2.;
        let y = bounds.y + bounds.height / 2.;
        assert_eq!(l.sets_hit(panel, picker, x as i32, y as i32), Some(action));
    }
    let saved = fs::read(fixture.root.join("library/music.pnlib")).unwrap();
    assert!(route(hwnd, &mut app, &l, 0x100, 27, 0));
    assert!(app.music.as_ref().unwrap().picker.is_none());
    assert!(route(hwnd, &mut app, &l, 0x100, 27, 0));
    assert!(app.music.is_none());
    assert_eq!(
        fs::read(fixture.root.join("library/music.pnlib")).unwrap(),
        saved
    );
    let reopened = Library::open(fixture.root.join("library")).unwrap();
    assert_eq!(
        reopened
            .sets()
            .iter()
            .map(|set| set.title.as_str())
            .collect::<Vec<_>>(),
        titles
    );
    assert!(reopened.songs().is_empty());
    assert!(source.matches(&app.book.project));
    assert_eq!(app.player.read(), transport);
    assert!(app.audition.is_none());
}

#[test]
#[ignore = "isolated native catalog producer pointer routes and durable collection bytes"]
fn catalog_producers_create_collections_through_current_library_routes() {
    for (name, script) in [
        (
            "material",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../baseline/tools/catalog_material_window.ps1"
            )),
        ),
        (
            "download",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../baseline/tools/catalog_download_window.ps1"
            )),
        ),
        (
            "virtual",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../baseline/tools/catalog_virtual_window.ps1"
            )),
        ),
        (
            "virtual download",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../baseline/tools/catalog_virtual_download_window.ps1"
            )),
        ),
    ] {
        scenario(name, script);
    }
}
