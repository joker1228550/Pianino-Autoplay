//! Native fixtures use only this process's windows and temporary profile.
//! No game, global input injection, sound device or live authorization.
use super::*;
use crate::win::{CreateWindowExW, GetModuleHandleW, SendMessageW, wide};
use std::sync::atomic::{AtomicUsize, Ordering};

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsIconic(hwnd: Handle) -> i32;
    fn GetWindow(hwnd: Handle, command: u32) -> Handle;
    fn GetActiveWindow() -> Handle;
    fn GetFocus() -> Handle;
    fn GetCapture() -> Handle;
    fn SetActiveWindow(hwnd: Handle) -> Handle;
    fn SetFocus(hwnd: Handle) -> Handle;
    #[cfg_attr(target_pointer_width = "32", link_name = "GetWindowLongW")]
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
    #[cfg_attr(target_pointer_width = "32", link_name = "SetWindowLongW")]
    fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
}

struct Host {
    hwnd: Handle,
    _activation_guard: std::sync::MutexGuard<'static, ()>,
}
impl Host {
    fn new() -> Self {
        let activation_guard = crate::win::NATIVE_HWND_TEST_GUARD
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("T21 owned fixture").as_ptr(),
                0x00cf0000,
                40,
                40,
                1100,
                800,
                0,
                0,
                GetModuleHandleW(null()),
                0,
            )
        };
        assert_ne!(hwnd, 0);
        unsafe {
            ShowWindow(hwnd, 4);
            SetActiveWindow(hwnd);
            SetFocus(hwnd);
        }
        Self {
            hwnd,
            _activation_guard: activation_guard,
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        // The guard field drops only after this destructor returns.
        unsafe { DestroyWindow(self.hwnd) };
    }
}

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(1);
        let root = std::env::temp_dir().join(format!(
            "pianino-notification-native-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        Self(root.join("neon-ui3180.json"))
    }
    fn service(&self) -> Service {
        Service::with_store(true, Some(Store::new(self.0.clone())))
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn activation() -> [Handle; 4] {
    unsafe {
        [
            native::foreground(),
            GetActiveWindow(),
            GetFocus(),
            GetCapture(),
        ]
    }
}

fn event() -> Event {
    let mut event = Event::new(
        Category::Errors,
        "Проверка",
        "Не удалось открыть выбранную композицию.",
    );
    event.action = Some(Action::OpenSettings);
    event
}

fn point(service: &Service, page: Page, hit: Hit) -> (Handle, isize) {
    let state = service.state.borrow();
    let panel = state.panels[page_index(page)].as_ref().unwrap();
    let control = panel
        .geometry
        .controls(&panel.model)
        .into_iter()
        .find(|c| c.hit == hit)
        .unwrap();
    let [l, t, r, b] = panel.geometry.pixels(control.rect);
    let hwnd = panel.window.hwnd;
    let lp = (((t + b) / 2) << 16) | ((l + r) / 2);
    (hwnd, lp as isize)
}

fn click(service: &Service, page: Page, hit: Hit) {
    let (hwnd, lp) = point(service, page, hit);
    unsafe {
        SendMessageW(hwnd, 0x201, 1, lp);
        SendMessageW(hwnd, 0x202, 0, lp);
    }
}

#[test]
fn native_center_reads_only_selected_event_and_retains_filter_query_across_reopen() {
    let host = Host::new();
    let profile = Profile::new();
    let mut service = profile.service();
    service.ci_foreground(Some(true));
    service.record(host.hwnd, event(), false);
    let id = service.state.borrow().center.entries()[0].id;
    service.record(
        host.hwnd,
        Event::new(Category::Warnings, "Другая задача", "Другое событие"),
        false,
    );
    service.open(host.hwnd, Page::Center).unwrap();
    assert_eq!(service.metric(1), 2);
    let hwnd = service.window(Page::Center);
    let query = "Не удалось";
    for unit in query.encode_utf16() {
        unsafe { SendMessageW(hwnd, 0x102, usize::from(unit), 0) };
    }
    assert_eq!(service.metric(29), 1);
    assert_eq!(service.metric(20), id as isize);
    click(&service, Page::Center, Hit::Filter(true));
    assert_eq!(service.metric(45), 1);
    let revision = service.metric(47) as u64;
    click(&service, Page::Center, Hit::MarkRead(id, revision));
    assert_eq!(service.metric(1), 1);
    assert_eq!(service.metric(29), 0);
    assert_eq!(service.metric(41), query.chars().count() as isize);
    click(&service, Page::Center, Hit::Filter(false));
    assert_eq!(service.metric(20), id as isize);
    assert_eq!(service.metric(48), 0);
    assert_eq!(service.metric(47), revision as isize + 1);
    unsafe { SendMessageW(hwnd, 0x100, 0x1b, 0) };
    assert_eq!(service.metric(6), 0);
    service.open(host.hwnd, Page::Center).unwrap();
    assert_eq!(service.metric(6), 1);
    assert_eq!(service.metric(1), 1);
    assert_eq!(service.metric(20), id as isize);
    assert_eq!(service.metric(41), query.chars().count() as isize);
    assert_eq!(service.metric(45), 0);
    assert_eq!(service.metric(48), 0);
    assert!(service.take_action().is_none());
    assert!(!profile.0.exists());
}

#[test]
fn native_clear_confirmation_cancels_and_preserves_later_event_versions() {
    let host = Host::new();
    let profile = Profile::new();
    let mut service = profile.service();
    service.ci_foreground(Some(true));
    service.record(host.hwnd, event(), false);
    let changed_id = service.state.borrow().center.entries()[0].id;
    service.record(
        host.hwnd,
        Event::new(Category::Results, "Задача", "Прежний результат"),
        false,
    );
    let deleted_id = service.state.borrow().center.entries()[0].id;
    service.set_update(
        host.hwnd,
        Some(Event::new(Category::Updates, "Обновления", "Версия готова")),
        false,
    );
    service.open(host.hwnd, Page::Center).unwrap();
    click(&service, Page::Center, Hit::Entry(deleted_id));
    click(&service, Page::Center, Hit::Clear);
    assert_eq!(service.metric(46), 2);
    assert_eq!(
        service.metric(37),
        416,
        "Cancel owns initial confirmation focus"
    );
    let hwnd = service.window(Page::Center);
    unsafe { SendMessageW(hwnd, 0x100, 0x1b, 0) };
    assert_eq!(service.metric(46), -1);
    assert_eq!(service.metric(6), 1);
    assert_eq!(service.metric(0), 3);
    assert_eq!(service.metric(20), deleted_id as isize);
    click(&service, Page::Center, Hit::Clear);
    let (_, confirm) = point(&service, Page::Center, Hit::ClearConfirm);
    unsafe { SendMessageW(hwnd, 0x201, 1, confirm) };
    service.record(host.hwnd, event(), false);
    service.record(
        host.hwnd,
        Event::new(Category::Warnings, "Поздняя задача", "Новое событие"),
        false,
    );
    service.set_update(
        host.hwnd,
        Some(Event::new(
            Category::Updates,
            "Обновления",
            "Другая версия готова",
        )),
        false,
    );
    unsafe { SendMessageW(hwnd, 0x202, 0, confirm) };
    assert_eq!(
        service.metric(46),
        2,
        "a changed panel invalidates the old press"
    );
    assert_eq!(service.metric(0), 4);
    // The confirmation owns input; the painted search underneath cannot change.
    let search = (86 << 16) | 120;
    unsafe {
        SendMessageW(hwnd, 0x201, 1, search);
        SendMessageW(hwnd, 0x202, 0, search);
        SendMessageW(hwnd, 0x102, usize::from(b'x'), 0);
    }
    assert_eq!(service.metric(41), 0);
    assert_eq!(service.metric(46), 2);
    click(&service, Page::Center, Hit::ClearConfirm);
    assert_eq!(service.metric(46), -1);
    assert_eq!(service.metric(0), 3);
    assert_eq!(service.metric(30), 1);
    assert_eq!(service.metric(1), 3);
    let state = service.state.borrow();
    assert!(state.center.entries().iter().any(|e| e.id == changed_id));
    assert!(state.center.entries().iter().all(|e| e.id != deleted_id));
    drop(state);
    assert!(service.take_action().is_none());
    assert!(!profile.0.exists());

    click(&service, Page::Center, Hit::Clear);
    let (_, old_confirm) = point(&service, Page::Center, Hit::ClearConfirm);
    unsafe { SendMessageW(hwnd, 0x201, 1, old_confirm) };
    unsafe { SendMessageW(hwnd, 0x10, 0, 0) };
    assert_eq!(service.metric(46), -1);
    unsafe { SendMessageW(hwnd, 0x202, 0, old_confirm) };
    assert_eq!(service.metric(0), 3);
    service.open(host.hwnd, Page::Center).unwrap();
    unsafe { SendMessageW(hwnd, 0x202, 0, old_confirm) };
    assert_eq!(service.metric(46), -1);
    assert_eq!(
        service.metric(0),
        3,
        "old confirmation cannot survive close and reopen"
    );
}

#[test]
fn native_notification_toast_is_owned_noactivate_single_deadline_and_raii() {
    let host = Host::new();
    let profile = Profile::new();
    let mut service = profile.service();
    service.ci_foreground(Some(true));
    let before = activation();
    service.record(host.hwnd, event(), false);
    let toast = service.toast_window();
    assert_ne!(toast, 0);
    assert_eq!(activation(), before);
    unsafe {
        assert_eq!(GetWindow(toast, 4), host.hwnd);
        assert_eq!(
            GetWindowLongPtrW(toast, -20) as u32 & native::TOAST_EX,
            native::TOAST_EX
        );
        assert_eq!(
            GetWindowLongPtrW(toast, -20) as u32 & 0x8,
            0,
            "must not be global topmost"
        );
        assert_eq!(SendMessageW(toast, 0x21, host.hwnd, (0x201 << 16) | 1), 3);
        assert_eq!(SendMessageW(toast, 0x84, 0, 0), 1);
        assert_eq!(SendMessageW(toast, 0x8162, 14, 0), 1);
    }
    let deadline = service.state.borrow().toast.as_ref().unwrap().deadline;
    service.record(host.hwnd, event(), false);
    assert_eq!(service.toast_window(), toast);
    assert_eq!(service.metric(35), 2);
    assert_eq!(service.metric(42), 2);
    assert_eq!(service.metric(18), 1);
    assert_eq!(
        service.state.borrow().toast.as_ref().unwrap().deadline,
        deadline
    );
    service.ci_foreground(Some(false));
    service.sync(host.hwnd, false);
    assert_eq!((service.metric(5), service.metric(14)), (0, 1));
    service.ci_foreground(Some(true));
    service.sync(host.hwnd, false);
    assert_eq!(
        (service.metric(5), service.metric(18), service.metric(17)),
        (1, 1, 0)
    );
    assert_eq!(activation(), before);
    service.state.borrow_mut().epoch = Instant::now() - Duration::from_secs(16);
    unsafe { SendMessageW(toast, 0x113, TIMER, 0) };
    assert_eq!((service.metric(5), service.metric(14)), (0, 0));
    drop(service);
    assert_eq!(unsafe { IsWindow(toast) }, 0);
    assert_eq!(activation(), before);
}

#[test]
fn native_notification_draft_cancel_save_corrupt_refusal_and_stop_relay() {
    let host = Host::new();
    let profile = Profile::new();
    let mut service = profile.service();
    service.ci_foreground(Some(true));
    service.set_stop_binding(0x7a);
    service.open(host.hwnd, Page::Settings).unwrap();
    let settings = service.window(Page::Settings);
    assert_eq!(unsafe { GetWindow(settings, 4) }, host.hwnd);
    click(&service, Page::Settings, Hit::Popup(Category::Errors));
    assert_eq!((service.metric(8), service.metric(21)), (7, 6));
    unsafe { ShowWindow(settings, 6) };
    assert_ne!(unsafe { IsIconic(settings) }, 0);
    service.open(host.hwnd, Page::Settings).unwrap();
    assert_eq!(unsafe { IsIconic(settings) }, 0);
    assert_eq!((service.metric(7), service.metric(21)), (1, 6));
    unsafe { SendMessageW(settings, 0x100, 0x7a, 0) };
    assert!(service.take_stop());
    assert!(!service.take_stop());
    assert_eq!((service.metric(7), service.metric(21)), (1, 6));
    assert!(service.take_action().is_none());
    unsafe {
        SendMessageW(settings, 0x100, 0x73, 0);
        SendMessageW(settings, 0x100, 0x7a, 1 << 30);
    }
    assert!(!service.take_stop());
    click(&service, Page::Settings, Hit::Reset);
    assert_eq!(service.metric(21), 7);
    click(&service, Page::Settings, Hit::Sound);
    assert_eq!((service.metric(12), service.metric(25)), (0, 1));
    unsafe { SendMessageW(settings, 0x100, 27, 0) };
    assert_eq!((service.metric(7), service.metric(12)), (0, 0));
    assert!(!profile.0.exists());
    service.open(host.hwnd, Page::Settings).unwrap();
    assert_eq!(service.metric(25), 0);
    click(&service, Page::Settings, Hit::Sound);
    click(&service, Page::Settings, Hit::Save);
    assert_eq!(
        (service.metric(7), service.metric(12), service.metric(32)),
        (0, 1, 1)
    );
    assert!(
        Store::new(profile.0.clone())
            .load()
            .unwrap()
            .preferences()
            .sound
    );
    std::fs::write(&profile.0, b"{broken fixture}").unwrap();
    service.open(host.hwnd, Page::Settings).unwrap();
    assert_eq!(
        (service.metric(19), service.metric(33), service.metric(34)),
        (1, 1, 0)
    );
    click(&service, Page::Settings, Hit::Save);
    assert_eq!(std::fs::read(&profile.0).unwrap(), b"{broken fixture}");
    assert_eq!(service.metric(32), 1);
    drop(service);
    assert_eq!(unsafe { IsWindow(settings) }, 0);

    let mut corrupt = profile.service();
    corrupt.ci_foreground(Some(true));
    corrupt.sync(host.hwnd, false);
    assert_eq!(
        (corrupt.metric(0), corrupt.metric(1), corrupt.metric(19)),
        (1, 1, 1)
    );
    for _ in 0..3 {
        corrupt.sync(host.hwnd, false);
    }
    assert_eq!((corrupt.metric(0), corrupt.metric(35)), (1, 1));
}

#[test]
fn native_notification_cookie_protects_recycled_handle_and_unwind_cleanup() {
    let host = Host::new();
    let hwnd = Cell::new(0);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let popup =
            native::Window::new(host.hwnd, WindowKind::Toast, std::rc::Weak::new()).unwrap();
        hwnd.set(popup.hwnd);
        panic!("fixture unwind");
    }));
    assert!(result.is_err());
    assert_eq!(unsafe { IsWindow(hwnd.get()) }, 0);
    let popup = native::Window::new(host.hwnd, WindowKind::Toast, std::rc::Weak::new()).unwrap();
    let hwnd = popup.hwnd;
    unsafe { SetWindowLongPtrW(hwnd, 0, 0) };
    drop(popup);
    assert_ne!(unsafe { IsWindow(hwnd) }, 0);
    unsafe { DestroyWindow(hwnd) };
}
