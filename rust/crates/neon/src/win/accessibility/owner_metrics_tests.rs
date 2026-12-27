//! Read-only diagnostic counters must neither execute nor retire owned work.
use super::*;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut std::ffi::c_void, flags: u32) -> i32;
    fn CoUninitialize();
}
#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
}

struct Owner(Handle);
impl Owner {
    fn new() -> Self {
        // Both S_OK and S_FALSE need the matching CoUninitialize.
        assert!(unsafe { CoInitializeEx(null_mut(), 2) } >= 0);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("UIA owner counter fixture").as_ptr(),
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
impl Drop for Owner {
    fn drop(&mut self) {
        closing(self.0);
        shutdown();
        unsafe {
            DestroyWindow(self.0);
            CoUninitialize();
        }
    }
}

#[test]
#[ignore = "isolated native STA HWND and retained owner queue"]
fn native_uia_owner_counters_do_not_dispatch_or_drain_and_are_ci_scoped() {
    let owner = Owner::new();
    let mut app = calibrate::lifetime_tests::fixture_app();
    attach(owner.0, initial_frame(owner.0, &app));
    assert_eq!(ci_lifetime_metric(1009), 0);
    assert_eq!(ci_lifetime_metric(1010), 0);

    // Opening the real HUD scene queues Structure. Then enqueue its actual
    // Cancel, whose dispatch would close the HUD. Metric reads must do neither.
    assert!(desktop_settings::hud_command(
        owner.0, &mut app, 0x50, false
    ));
    publish(owner.0, initial_frame(owner.0, &app));
    assert!(app.placement.editing());
    assert!(ci_lifetime_metric(1010) > 0);
    let (bridge, ticket) = RUNTIME.with(|slot| {
        let runtime = slot.borrow();
        let runtime = runtime.as_ref().unwrap();
        let ticket = runtime.bridge.lock().ticket("hud.cancel").unwrap();
        (runtime.bridge.clone(), ticket)
    });
    assert_eq!(
        request(&bridge, ticket, actions::Operation::Invoke),
        ffi::OK
    );
    assert_eq!(ci_lifetime_metric(1009), 1);
    let before = (ci_lifetime_metric(1009), ci_lifetime_metric(1010));
    for _ in 0..32 {
        assert_eq!((ci_lifetime_metric(1009), ci_lifetime_metric(1010)), before);
        assert!(app.placement.editing());
    }
    shutdown();
    assert_eq!(ci_lifetime_metric(1009), -1);
    assert_eq!(ci_lifetime_metric(1010), -1);

    app.ci = false;
    attach(owner.0, initial_frame(owner.0, &app));
    assert_eq!(ci_lifetime_metric(1009), -1);
    assert_eq!(ci_lifetime_metric(1010), -1);
}
