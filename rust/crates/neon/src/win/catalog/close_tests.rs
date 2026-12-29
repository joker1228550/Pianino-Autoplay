//! Real queue refusal through the Windows route, without acquiring music or audio.
use super::*;

#[test]
fn catalog_close_write_failure_is_visible_in_catalog_and_material_without_retrying() {
    use crate::catalog_download::{Command, Config, Runner};
    use crate::catalog_queue::FILE_NAME;
    use std::{
        fs,
        time::{Duration, SystemTime},
    };

    let _guard = crate::win::NATIVE_HWND_TEST_GUARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    for material_open in [false, true] {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "pianino-catalog-close-visible-{}-{stamp}-{material_open}",
            std::process::id()
        ));
        let queue = root.join("Catalog");
        let source = root.join("Source");
        fs::create_dir_all(&queue).unwrap();
        fs::create_dir_all(&source).unwrap();
        let original = b"{\"Version\":1,\"Jobs\":[]}";
        fs::write(queue.join(FILE_NAME), original).unwrap();
        fs::write(source.join(FILE_NAME), original).unwrap();
        let runner = Runner::spawn(Config {
            queue_directory: queue.clone(),
            music_directory: None,
            ci: true,
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while runner.view().loading {
            assert!(Instant::now() < deadline, "catalog did not load");
            std::thread::sleep(Duration::from_millis(2));
        }
        runner.send(Command::Import(source)).unwrap();
        while !runner.view().error || runner.view().commands_pending {
            assert!(Instant::now() < deadline, "duplicate import did not refuse");
            std::thread::sleep(Duration::from_millis(2));
        }
        let reason = runner.view().message.clone();
        let mut panel = Panel::new(true, None);
        panel.change_tab(3);
        panel.material.open = material_open;
        panel.downloads = runner.view();
        let mut app = crate::win::modal_lifetime_test_support::app();
        let player_before = app.player.read();
        let source_before = app.book.project.bytes().to_vec();
        app.catalog = Some(panel);
        app.catalog_download = Some(runner);
        let owner = crate::win::modal_lifetime_test_support::Owner::new();
        if !material_open {
            eprintln!("PN_CATALOG_CLOSE_WARNING_BOUNDARY");
        }
        assert_eq!(downloads::route(owner.0, &mut app, 0x10, 0), Some(0));
        let warning = app.hud_error.as_ref().unwrap();
        assert!(warning.starts_with("Одно из действий очереди завершилось с ошибкой: "));
        assert!(warning.contains(&reason));
        let panel = app.catalog.as_ref().unwrap();
        assert_eq!(
            panel.note, *warning,
            "an open catalog must display the explicit close refusal"
        );
        assert!(panel.error);
        if material_open {
            assert_eq!(panel.material.note, *warning);
            assert!(panel.material.error);
        }
        assert_eq!(app.player.read(), player_before);
        assert_eq!(app.book.project.bytes(), source_before);
        assert_eq!(fs::read(queue.join(FILE_NAME)).unwrap(), original);
        assert_eq!(downloads::route(owner.0, &mut app, 0x10, 0), None);
        drop(app);
        drop(owner);
        fs::remove_dir_all(root).unwrap();
    }
    eprintln!(
        "PN_CATALOG_CLOSE_WARNING_VISIBLE catalog=1 material=1 queue=unchanged second_close=allowed"
    );
}
