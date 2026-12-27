use super::*;
use std::{
    fs,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

fn held(panel: &mut Panel, panic: bool) -> mpsc::Sender<()> {
    let (started, ready) = mpsc::channel();
    let (release, finish) = mpsc::channel();
    panel.job = Some(
        Job::spawn(move |_| {
            started.send(()).unwrap();
            finish.recv().unwrap();
            if panic {
                panic!("late export failure");
            }
            Err(Failure::Fault("late export publication failure".into()))
        })
        .unwrap(),
    );
    ready.recv().unwrap();
    release
}
#[test]
fn cancelled_worker_keeps_ownership_and_consumes_late_fault_or_panic_once() {
    for panic in [false, true] {
        let mut panel = Panel::new(1);
        let release = held(&mut panel, panic);
        panel.reason = Reason::Publication;
        panel.stop(false);
        assert!(panel.busy());
        assert!(!panel.enabled(Control::Save));
        assert!(!panel.enabled(Control::Preview));
        assert!(panel.job.as_mut().unwrap().poll().is_none());
        release.send(()).unwrap();
        let result = panel.job.take().unwrap().cancel_and_join().unwrap();
        panel.receive(result, false);
        assert!(!panel.busy());
        assert!(panel.error);
        assert_eq!(panel.faults.len(), 1);
        assert_eq!(
            panel.faults[0],
            Fault {
                operation: Operation::DocumentExport,
                reason: if panic {
                    Reason::WorkerPanic
                } else {
                    Reason::Publication
                }
            }
        );
    }
}
#[test]
fn ordinary_close_intent_survives_cancel_and_success_is_not_relabelled() {
    let mut panel = Panel::new(3);
    let release = held(&mut panel, false);
    panel.stop(true);
    panel.stop(false);
    assert!(panel.window_close && panel.closing && panel.busy());
    release.send(()).unwrap();
    let result = panel.job.take().unwrap().cancel_and_join().unwrap();
    panel.receive(result, false);
    assert!(panel.window_close && panel.error);
    let mut saved = Panel::new(4);
    saved.stop(false);
    saved.receive(
        Ok(Done::Saved(Published {
            path: PathBuf::from("explicit-copy.pianino"),
            backup: None,
        })),
        false,
    );
    assert!(!saved.error);
    assert!(saved.status.starts_with("Сохранено:"));
    assert!(saved.faults.is_empty());
}
#[test]
fn timer_failure_and_a_late_publication_remain_separate_observable_facts() {
    let mut panel = Panel::new(1);
    panel.record(Reason::OwnerTimer);
    panel.fail("owner timer failed");
    panel.receive(
        Ok(Done::Saved(Published {
            path: PathBuf::from("retained.pianino"),
            backup: None,
        })),
        false,
    );
    assert!(panel.error);
    assert!(panel.status.contains("Сохранено:"));
    assert!(panel.status.contains("owner timer failed"));
    assert_eq!(panel.faults.len(), 1);
}

struct Owner(Handle);
impl Owner {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("D02 export ownership").as_ptr(),
                0x00cf0000,
                0,
                0,
                900,
                600,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        Self(hwnd)
    }
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}
impl Drop for Owner {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let path = std::env::temp_dir().join(format!(
            "pianino-native-export-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn wait(hwnd: Handle, app: &mut App) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while busy(app) {
        poll_completed(hwnd, app);
        assert!(Instant::now() < deadline, "export did not join");
        std::thread::yield_now();
    }
}
fn choose(app: &mut App, path: PathBuf) {
    let panel = app.workspace.export.as_mut().unwrap();
    panel.path = Some(path);
    panel.replacement = false;
    panel.invalidate_preview();
}
fn prepared(hwnd: Handle, app: &mut App, path: PathBuf) {
    open(app);
    choose(app, path);
    activate(hwnd, app, Control::Preview);
    wait(hwnd, app);
    assert!(app.workspace.export.as_ref().unwrap().prepared.is_some());
}

fn replacement_preview(hwnd: Handle, app: &mut App, path: PathBuf) {
    open(app);
    choose(app, path);
    activate(hwnd, app, Control::Replacement);
    activate(hwnd, app, Control::Preview);
    wait(hwnd, app);
    assert!(
        app.workspace
            .export
            .as_ref()
            .unwrap()
            .prepared
            .as_ref()
            .is_some_and(Prepared::will_replace)
    );
}

#[test]
fn replacement_receipt_and_backup_survive_cancel_close_and_prior_timer_fault() {
    for prior_fault in [false, true] {
        let mut panel = Panel::new(10);
        panel.stop(true);
        if prior_fault {
            panel.record(Reason::OwnerTimer);
            panel.fail("owner timer failed");
        }
        panel.receive(
            Ok(Done::Saved(Published {
                path: PathBuf::from("reviewed.pianino"),
                backup: Some(PathBuf::from("retained/previous.pianino")),
            })),
            false,
        );
        assert!(panel.window_close && panel.closing);
        assert!(panel.status.starts_with("Заменено:"));
        assert!(panel.status.contains("previous.pianino"));
        assert_eq!(panel.error, prior_fault);
        if prior_fault {
            assert!(panel.status.contains("owner timer failed"));
        }
    }
}

#[test]
#[ignore = "isolated native HWND and actual ReplaceFileW publication"]
fn native_replacement_requires_mode_review_and_separate_confirmation_then_keeps_backup() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let path = dir.0.join("existing.pianino");
    fs::write(&path, b"previous user file").unwrap();
    let expected = app.book.recovery_bytes().unwrap();
    open(&mut app);
    choose(&mut app, path.clone());
    activate(owner.0, &mut app, Control::Preview);
    wait(owner.0, &mut app);
    assert!(app.workspace.export.as_ref().unwrap().error);
    assert!(!enabled(&app, Control::Save));
    assert!(!enabled(&app, Control::ConfirmReplace));
    replacement_preview(owner.0, &mut app, path.clone());
    activate(owner.0, &mut app, Control::Save);
    assert_eq!(fs::read(&path).unwrap(), b"previous user file");
    let layout = canvas::Layout::new(850, 500, 96).with_app(&app);
    let (_, initial, _) = layout
        .accessible_workspace(&app)
        .into_iter()
        .find(|(action, _, _)| *action == Action::ExportControl(Control::Replace))
        .unwrap();
    activate(owner.0, &mut app, Control::Replace);
    assert!(app.workspace.export.as_ref().unwrap().confirming);
    assert_eq!(
        app.workspace.focus,
        Some(Action::ExportControl(Control::Cancel))
    );
    let layout = canvas::Layout::new(850, 500, 96).with_app(&app);
    assert_ne!(
        layout.workspace_hit(
            &app,
            (initial.x + initial.width / 2.) as i32,
            (initial.y + initial.height / 2.) as i32
        ),
        Some(Action::ExportControl(Control::ConfirmReplace))
    );
    activate(owner.0, &mut app, Control::ConfirmReplace);
    wait(owner.0, &mut app);
    assert_eq!(fs::read(&path).unwrap(), expected);
    let backup = fs::read_dir(&dir.0)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.is_dir())
        .unwrap()
        .join("previous.pianino");
    assert_eq!(fs::read(&backup).unwrap(), b"previous user file");
    let panel = app.workspace.export.as_ref().unwrap();
    assert!(!panel.error && panel.status.starts_with("Заменено:"));
    assert!(panel.status.contains(&backup.display().to_string()));
}

#[test]
#[ignore = "isolated native HWND replacement consent authority"]
fn native_replacement_cancel_loss_ack_and_source_change_revoke_confirmation() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let path = dir.0.join("existing.txt");
    fs::write(&path, b"keep text").unwrap();
    open(&mut app);
    activate(owner.0, &mut app, Control::Format(Format::Text));
    replacement_preview(owner.0, &mut app, path.clone());
    assert!(!enabled(&app, Control::Replace));
    activate(owner.0, &mut app, Control::Acknowledge);
    activate(owner.0, &mut app, Control::Replace);
    activate(owner.0, &mut app, Control::Cancel);
    let panel = app.workspace.export.as_ref().unwrap();
    assert!(!panel.confirming && panel.prepared.is_none());
    assert!(!enabled(&app, Control::ConfirmReplace));
    replacement_preview(owner.0, &mut app, path.clone());
    activate(owner.0, &mut app, Control::Acknowledge);
    activate(owner.0, &mut app, Control::Replace);
    activate(owner.0, &mut app, Control::Acknowledge);
    assert!(!enabled(&app, Control::ConfirmReplace));
    activate(owner.0, &mut app, Control::Acknowledge);
    activate(owner.0, &mut app, Control::Replace);
    app.book.begin();
    app.book.adjust(0x56);
    activate(owner.0, &mut app, Control::ConfirmReplace);
    wait(owner.0, &mut app);
    assert!(app.workspace.export.as_ref().unwrap().error);
    assert_eq!(fs::read(&path).unwrap(), b"keep text");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
#[ignore = "isolated native HWND changed replacement destination"]
fn native_replacement_refuses_changed_or_removed_destination_after_confirmation() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    for removed in [false, true] {
        let path = dir.0.join(if removed {
            "removed.pianino"
        } else {
            "changed.pianino"
        });
        fs::write(&path, b"old file").unwrap();
        replacement_preview(owner.0, &mut app, path.clone());
        activate(owner.0, &mut app, Control::Replace);
        if removed {
            fs::remove_file(&path).unwrap();
        } else {
            fs::write(&path, b"external write after consent").unwrap();
        }
        activate(owner.0, &mut app, Control::ConfirmReplace);
        wait(owner.0, &mut app);
        assert!(app.workspace.export.as_ref().unwrap().error);
        if removed {
            assert!(!path.exists());
        } else {
            assert_eq!(fs::read(&path).unwrap(), b"external write after consent");
        }
    }
    assert!(
        fs::read_dir(&dir.0)
            .unwrap()
            .all(|entry| entry.unwrap().file_type().unwrap().is_file())
    );
}

#[test]
#[ignore = "isolated native HWND replacement confirmation geometry"]
fn native_replacement_confirmation_controls_never_overlap_and_full_path_remains_paged() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let path = dir.0.join("конкретный-просмотренный-документ.pianino");
    fs::write(&path, b"old project").unwrap();
    replacement_preview(owner.0, &mut app, path.clone());
    activate(owner.0, &mut app, Control::Replace);
    for (width, height) in [(850, 500), (1160, 680), (1600, 1000)] {
        let layout = canvas::Layout::new(width, height, 96).with_app(&app);
        let controls = layout.accessible_workspace(&app);
        assert!(
            controls
                .iter()
                .any(|(action, _, _)| *action == Action::ExportControl(Control::ConfirmReplace))
        );
        assert!(!controls.iter().any(|(action, _, _)| matches!(
            action,
            Action::ExportControl(Control::Save | Control::Replace | Control::Preview)
        )));
        for (i, (action, bounds, _)) in controls.iter().enumerate() {
            assert!(
                bounds.x >= 0.
                    && bounds.y >= 0.
                    && bounds.x + bounds.width <= width as f64
                    && bounds.y + bounds.height <= height as f64
            );
            assert_eq!(
                layout.workspace_hit(
                    &app,
                    (bounds.x + bounds.width / 2.) as i32,
                    (bounds.y + bounds.height / 2.) as i32
                ),
                Some(*action)
            );
            for (_, other, _) in controls.iter().skip(i + 1) {
                assert!(
                    bounds.x + bounds.width <= other.x
                        || other.x + other.width <= bounds.x
                        || bounds.y + bounds.height <= other.y
                        || other.y + other.height <= bounds.y
                );
            }
        }
        let mut visible = String::new();
        for page in 0..100 {
            app.workspace.export.as_mut().unwrap().detail_page = page;
            let layout = canvas::Layout::new(width, height, 96).with_app(&app);
            for (_, _, text) in layout.export_text(&app) {
                visible.push_str(&text);
            }
            if !layout
                .export_actions(&app)
                .iter()
                .any(|(action, _, _)| *action == Action::ExportControl(Control::Details(page + 1)))
            {
                break;
            }
        }
        assert!(visible.contains(&path.display().to_string()), "{visible}");
    }
}

#[test]
#[ignore = "isolated native HWND export owner"]
fn native_preview_save_keeps_source_transport_and_original_file() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let original = app.book.recovery_bytes().unwrap();
    let identity = app.book.project.snapshot();
    let phase = app.player.read().0;
    let path = dir.0.join("reviewed.pianino");
    prepared(owner.0, &mut app, path.clone());
    assert!(!path.exists());
    activate(owner.0, &mut app, Control::Save);
    wait(owner.0, &mut app);
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(identity.matches(&app.book.project));
    assert_eq!(app.player.read().0, phase);
    assert!(
        app.workspace
            .export
            .as_ref()
            .unwrap()
            .status
            .starts_with("Сохранено:")
    );
    activate(owner.0, &mut app, Control::Cancel);
    assert!(app.workspace.export.is_none());
}

#[test]
#[ignore = "isolated native HWND export owner"]
fn native_save_rejects_changed_path_pending_edit_and_reopened_source() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let a = dir.0.join("before.pianino");
    prepared(owner.0, &mut app, a.clone());
    let b = dir.0.join("after.pianino");
    app.workspace.export.as_mut().unwrap().path = Some(b.clone());
    activate(owner.0, &mut app, Control::Save);
    assert!(!busy(&app));
    assert!(!a.exists() && !b.exists());
    assert!(app.workspace.export.as_ref().unwrap().error);
    prepared(owner.0, &mut app, a.clone());
    app.book.begin();
    app.book.adjust(0x56);
    activate(owner.0, &mut app, Control::Save);
    assert!(!a.exists());
    assert!(app.workspace.export.as_ref().unwrap().error);
    prepared(owner.0, &mut app, a.clone());
    let bytes = app.book.project.bytes().to_vec();
    app.book = crate::notes::Book::read(&dir.0.join("reopened.mid"), &bytes).unwrap();
    poll_completed(owner.0, &mut app);
    assert!(!enabled(&app, Control::Save));
    assert!(!a.exists());
}

#[test]
#[ignore = "isolated native HWND export owner"]
fn native_lossy_save_requires_ack_and_refuses_a_raced_existing_target() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    open(&mut app);
    activate(owner.0, &mut app, Control::Format(Format::OriginalMidi));
    let path = dir.0.join("original-copy.mid");
    choose(&mut app, path.clone());
    activate(owner.0, &mut app, Control::Preview);
    wait(owner.0, &mut app);
    assert!(!enabled(&app, Control::Save));
    activate(owner.0, &mut app, Control::Save);
    assert!(!path.exists());
    activate(owner.0, &mut app, Control::Acknowledge);
    assert!(enabled(&app, Control::Save));
    fs::write(&path, b"existing").unwrap();
    activate(owner.0, &mut app, Control::Save);
    wait(owner.0, &mut app);
    assert_eq!(fs::read(path).unwrap(), b"existing");
    assert!(app.workspace.export.as_ref().unwrap().error);
}

#[test]
#[ignore = "isolated native HWND export owner"]
fn native_close_and_escape_retain_the_worker_and_block_competing_transport() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    open(&mut app);
    let release = held(app.workspace.export.as_mut().unwrap(), false);
    assert_eq!(
        super::super::super::route(owner.0, 0x10, 0, 0, &mut app),
        Some(0)
    );
    assert!(busy(&app));
    assert!(app.workspace.export.as_ref().unwrap().window_close);
    let phase = app.player.read().0;
    super::super::super::action(owner.0, &mut app, 0);
    assert_eq!(app.player.read().0, phase);
    assert!(!workspace::enabled(&app, Action::New));
    assert!(!workspace::enabled(
        &app,
        Action::Navigate(Destination::Studio)
    ));
    let layout = app_layout(owner.0, &app);
    assert!(route(owner.0, &mut app, &layout, 0x100, 27, 0));
    assert!(busy(&app));
    release.send(()).unwrap();
    wait(owner.0, &mut app);
    assert!(app.workspace.export.is_none());
    assert!(
        app.hud_error
            .as_deref()
            .is_some_and(|message| message.contains("late export"))
    );
}

#[test]
#[ignore = "isolated native HWND export shutdown and journal"]
fn native_shutdown_joins_and_records_late_fault_before_the_final_journal() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    app.diagnostic = Some(crate::diagnostics::Logger::start(dir.0.clone()).unwrap());
    open(&mut app);
    let release = held(app.workspace.export.as_mut().unwrap(), true);
    release.send(()).unwrap();
    super::super::super::finish_app_diagnostics(
        owner.0,
        &mut app,
        crate::diagnostics::Kind::Closed,
    );
    assert!(app.workspace.export.is_none());
    assert!(app.hud_error.is_some());
    let files = fs::read_dir(&dir.0)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    // Logger format has its own tested names. Read the sidecar and journal by
    // their signatures so a rename never weakens the stage assertion.
    let bytes = files
        .iter()
        .filter_map(|path| fs::read(path).ok())
        .collect::<Vec<_>>();
    let sidecar = bytes
        .iter()
        .find(|bytes| bytes.starts_with(b"PNFAULT1"))
        .unwrap();
    let journals = bytes
        .iter()
        .filter(|bytes| bytes.starts_with(b"PNDIAG02"))
        .map(Vec::as_slice)
        .collect::<Vec<_>>();
    let report = crate::diagnostics::faults::report(sidecar, &journals).unwrap();
    assert_eq!(
        report.last,
        Some(Fault {
            operation: Operation::DocumentExport,
            reason: Reason::WorkerPanic
        })
    );
}

#[test]
#[ignore = "isolated native HWND export pointer and keyboard geometry"]
fn native_export_controls_share_pointer_and_accessibility_bounds_at_small_sizes() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    open(&mut app);
    for (width, height) in [(850, 500), (1160, 680), (1600, 1000)] {
        let layout = canvas::Layout::new(width, height, 96).with_app(&app);
        let controls = layout.accessible_workspace(&app);
        assert_eq!(
            controls
                .iter()
                .filter(|(action, _, _)| !matches!(
                    action,
                    Action::ExportControl(Control::Details(_))
                ))
                .count(),
            15
        );
        for (action, bounds, _) in &controls {
            assert!(bounds.width > 0. && bounds.height > 0.);
            assert!(bounds.x >= 0. && bounds.y >= 0.);
            assert!(bounds.x + bounds.width <= width as f64);
            assert!(bounds.y + bounds.height <= height as f64);
            assert_eq!(
                layout.workspace_hit(
                    &app,
                    (bounds.x + bounds.width / 2.) as i32,
                    (bounds.y + bounds.height / 2.) as i32
                ),
                Some(*action)
            );
        }
        let before = app.player.read().0;
        assert!(route(owner.0, &mut app, &layout, 0x100, 9, 0));
        assert_eq!(app.player.read().0, before);
        assert!(app.workspace.focus.is_some());
    }
}

#[test]
#[ignore = "isolated native HWND and measured export detail pagination"]
fn native_large_text_keeps_full_destination_and_limits_reachable_by_detail_pages() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    open(&mut app);
    app.workspace.export.as_mut().unwrap().path = Some(
        std::env::temp_dir()
            .join("длинная-папка-".repeat(35))
            .join("проверенная-копия.pianino"),
    );
    for scale in [
        pianino_neon::appearance::TextScale::Normal,
        pianino_neon::appearance::TextScale::Large,
        pianino_neon::appearance::TextScale::Larger,
    ] {
        app.appearance.applied.text_scale = scale;
        app.workspace.export.as_mut().unwrap().detail_page = 0;
        let layout = canvas::Layout::new(850, 500, 96).with_app(&app);
        let mut seen = String::new();
        let mut pages = 0;
        loop {
            for (id, bounds, text) in layout.export_text(&app) {
                assert!(bounds.x >= 0. && bounds.x + bounds.width <= 850.);
                assert!(bounds.y >= 264. && bounds.y + bounds.height < 395.);
                if id != "export.composition.page" {
                    seen.push_str(&text);
                }
            }
            pages += 1;
            assert!(pages < 100);
            let current_page = app.workspace.export.as_ref().unwrap().detail_page;
            let next = layout
                .workspace_actions(&app)
                .into_iter()
                .find_map(|(action, _, _)| match action {
                    Action::ExportControl(Control::Details(page)) if page > current_page => {
                        Some(page)
                    }
                    _ => None,
                });
            let Some(next) = next else {
                break;
            };
            activate(owner.0, &mut app, Control::Details(next));
        }
        assert!(pages > 1);
        assert!(seen.contains("проверенная-копия.pianino"));
        assert!(seen.contains("Существующий файл требует"));
        assert!(!enabled(&app, Control::Save));
    }
}

#[test]
#[ignore = "isolated native HWND export destination failure visibility"]
fn native_destination_failure_revokes_old_preview_and_paints_its_actual_reason() {
    let owner = Owner::new();
    let dir = Directory::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    let path = dir.0.join("reviewed.pianino");
    prepared(owner.0, &mut app, path.clone());
    let before = app.workspace.export.as_ref().unwrap().generation;
    app.workspace
        .export
        .as_mut()
        .unwrap()
        .fail("Не удалось открыть окно выбора файла");
    let panel = app.workspace.export.as_ref().unwrap();
    assert!(panel.generation > before);
    assert!(panel.lines().is_empty());
    assert!(!enabled(&app, Control::Save));
    let layout = app_layout(owner.0, &app);
    assert!(
        layout
            .export_text(&app)
            .iter()
            .any(|(id, _, text)| id == "screen.status" && text.contains("Не удалось открыть"))
    );
    assert!(!path.exists());
}
