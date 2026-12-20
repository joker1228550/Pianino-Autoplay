use super::*;
use std::sync::{Mutex, Once};

static GUARD: Mutex<()> = Mutex::new(());
static CLASS_ONCE: Once = Once::new();

unsafe extern "system" fn fixture_procedure(
    hwnd: Handle,
    message: u32,
    wp: usize,
    lp: isize,
) -> isize {
    let result = unsafe { super::procedure(hwnd, message, wp, lp) };
    if message == 0x24 && lp != 0 {
        // Font fixtures intentionally extend beyond a small CI desktop. Keep
        // production minimum/layout behavior, but do not let the monitor's
        // maximum tracking size clamp the exact client dimensions under test.
        let bounds = unsafe { &mut *(lp as *mut Minimum) };
        bounds.maximum_size = Point { x: 4096, y: 4096 };
        bounds.maximum = Point { x: 4096, y: 4096 };
    }
    result
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
    fn MapWindowPoints(from: Handle, to: Handle, rect: *mut Rect, count: u32) -> i32;
    fn SetActiveWindow(hwnd: Handle) -> Handle;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn CreateDIBSection(
        dc: Handle,
        info: *const u32,
        usage: u32,
        bits: *mut *mut u8,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn GetTextColor(dc: Handle) -> u32;
    fn GetBkMode(dc: Handle) -> i32;
}

struct Fixture {
    state: Box<RefCell<Window>>,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Fixture {
    fn new() -> Self {
        let guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            SetProcessDpiAwarenessContext(-4);
        }
        let name = wide("Pianino.Setup.Neon.Fixture");
        let instance = unsafe { GetModuleHandleW(null()) };
        CLASS_ONCE.call_once(|| {
            let class = Class {
                style: 3,
                procedure: fixture_procedure,
                class_extra: 0,
                window_extra: 0,
                instance,
                icon: 0,
                cursor: 0,
                brush: 16,
                menu: null(),
                name: name.as_ptr(),
            };
            assert_ne!(unsafe { RegisterClassW(&class) }, 0);
        });
        let hwnd = unsafe {
            CreateWindowExW(
                0x10000,
                name.as_ptr(),
                wide("Owned setup UI fixture").as_ptr(),
                0x02cf0000,
                30,
                30,
                1100,
                800,
                0,
                0,
                instance,
                null_mut(),
            )
        };
        assert_ne!(hwnd, 0);
        let (tx, rx) = mpsc::channel();
        let state = Box::new(RefCell::new(Window {
            hwnd,
            controls: BTreeMap::new(),
            tx,
            rx,
            cancel: Arc::new(AtomicBool::new(false)),
            busy: false,
            closing: false,
            plan: None,
            owner_launch: None,
            partial: None,
            snapshot: None,
            automatic: false,
            fonts: [0, 0],
            automatic_profile: true,
            download_pid: 0,
            default_button: Cell::new(PLAN),
        }));
        unsafe {
            SetWindowLongPtrW(hwnd, -21, (&*state as *const RefCell<Window>) as isize);
        }
        state
            .borrow_mut()
            .controls(&std::env::temp_dir().join("Pianino-ReadOnly-UI-Fixture"))
            .unwrap();
        state.borrow_mut().busy = false;
        state.borrow().buttons();
        unsafe {
            ShowWindow(hwnd, 4);
            SetActiveWindow(hwnd);
        }
        Self {
            state,
            _guard: guard,
        }
    }
    fn control(&self, id: usize) -> Handle {
        self.state.borrow().control(id)
    }
    fn size(&self, width: i32, height: i32) {
        let hwnd = self.state.borrow().hwnd;
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let mut outer = Rect {
            right: width,
            bottom: height,
            ..Rect::default()
        };
        assert_ne!(
            unsafe { AdjustWindowRectExForDpi(&mut outer, 0x02cf0000, 0, 0x10000, dpi) },
            0
        );
        unsafe {
            MoveWindow(
                hwnd,
                30,
                30,
                outer.right - outer.left,
                outer.bottom - outer.top,
                1,
            );
        }
        self.state.borrow().layout();
        let mut client = Rect::default();
        unsafe {
            GetClientRect(hwnd, &mut client);
        }
        assert_eq!([client.right, client.bottom], [width, height]);
    }
}

#[test]
fn software_owner_show_observes_same_busy_window_and_rejects_stale_launch() {
    let fixture = Fixture::new();
    fixture.size(924, 741);
    let hwnd = fixture.state.borrow().hwnd;
    let child_bounds = |state: &Window| {
        state
            .controls
            .iter()
            .map(|(&id, &control)| {
                let mut rect = Rect::default();
                assert_ne!(unsafe { GetWindowRect(control, &mut rect) }, 0);
                unsafe {
                    MapWindowPoints(0, state.hwnd, &mut rect, 2);
                }
                (id, [rect.left, rect.top, rect.right, rect.bottom])
            })
            .collect::<Vec<_>>()
    };
    let before = child_bounds(&fixture.state.borrow());
    let config = crate::owner::Config {
        seed: crate::update_owner_transport::LaunchSeed {
            owner_pid: std::process::id(),
            owner_hwnd: hwnd,
            owner_nonce: 17,
            launch_nonce: 19,
            current_package: [3; 32],
        },
        offer: None,
    };
    {
        let mut state = fixture.state.borrow_mut();
        state.owner_launch = Some(config);
        state.busy = true;
    }
    // A real external minimize reaches WM_SIZE without a borrow already held.
    // The old test minimized under the borrow and missed the zero-client layout.
    unsafe {
        ShowWindow(hwnd, 6);
    }
    assert_ne!(unsafe { IsIconic(hwnd) }, 0);
    assert_eq!(child_bounds(&fixture.state.borrow()), before);
    // Restore under the same borrow as Window::poll. Its reentrant WM_SIZE
    // cannot run the normal handler, so show_owner must finish the layout.
    let state = fixture.state.borrow_mut();
    let (response, receiver) = mpsc::sync_channel(1);
    state.show_owner(crate::owner::ShowRequest {
        config,
        request: 1,
        response,
    });
    let observed = receiver.try_recv().unwrap();
    assert_eq!(observed.owner_pid, std::process::id());
    assert_eq!(observed.hwnd, state.hwnd);
    assert!(observed.visible && !observed.iconic);
    assert!(state.busy);
    let mut client = Rect::default();
    assert_ne!(unsafe { GetClientRect(hwnd, &mut client) }, 0);
    assert_eq!([client.right, client.bottom], [924, 741]);
    let restored = child_bounds(&state);
    assert_eq!(restored.len(), 19);
    assert_eq!(restored, before);
    for (index, (id, [left, top, right, bottom])) in restored.iter().enumerate() {
        assert!(
            *left >= 0
                && *top >= 0
                && right > left
                && bottom > top
                && *right <= client.right
                && *bottom <= client.bottom,
            "restored child outside client: {id}"
        );
        for (other, [x, y, end_x, end_y]) in &restored[..index] {
            assert!(
                right <= x || left >= end_x || bottom <= y || top >= end_y,
                "restored children overlap: {id}/{other}"
            );
        }
    }
    drop(state);
    let mut stale = config;
    stale.seed.launch_nonce += 1;
    unsafe {
        ShowWindow(hwnd, 6);
    }
    let state = fixture.state.borrow_mut();
    let (response, receiver) = mpsc::sync_channel(1);
    state.show_owner(crate::owner::ShowRequest {
        config: stale,
        request: 2,
        response,
    });
    assert!(!receiver.try_recv().unwrap().visible);
    assert_ne!(unsafe { IsIconic(state.hwnd) }, 0);
}

#[test]
fn software_owner_cancelled_launch_cannot_show_or_restart_owner() {
    let fixture = Fixture::new();
    let mut state = fixture.state.borrow_mut();
    let config = crate::owner::Config {
        seed: crate::update_owner_transport::LaunchSeed {
            owner_pid: std::process::id(),
            owner_hwnd: state.hwnd,
            owner_nonce: 23,
            launch_nonce: 29,
            current_package: [4; 32],
        },
        offer: None,
    };
    state.owner_launch = Some(config);
    state.busy = true;
    state.cancel.store(true, Ordering::Release);
    let (response, receiver) = mpsc::sync_channel(1);
    state.show_owner(crate::owner::ShowRequest {
        config,
        request: 1,
        response,
    });
    let observed = receiver.try_recv().unwrap();
    assert!(!observed.visible);
    assert_eq!(observed.hwnd, 0);
    assert!(state.cancel.load(Ordering::Acquire));
    assert!(state.busy && state.owner_launch == Some(config));
}
impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.state.borrow().hwnd);
        }
    }
}

fn raster(hwnd: Handle, preserve_dc: bool) -> Vec<u8> {
    let mut rect = Rect::default();
    unsafe {
        GetClientRect(hwnd, &mut rect);
    }
    let (width, height) = (rect.right as usize, rect.bottom as usize);
    let mut info = [0u32; 10];
    info[0] = 40;
    info[1] = width as u32;
    info[2] = (-(height as i32)) as u32;
    info[3] = 1 | 32 << 16;
    info[5] = (width * height * 4) as u32;
    let mut bits = null_mut();
    let dc = unsafe { CreateCompatibleDC(0) };
    assert_ne!(dc, 0);
    let dib = unsafe { CreateDIBSection(dc, info.as_ptr(), 0, &mut bits, 0, 0) };
    assert_ne!(dib, 0);
    assert!(!bits.is_null());
    let old = unsafe { SelectObject(dc, dib) };
    let before = unsafe { (GetTextColor(dc), GetBkMode(dc)) };
    unsafe {
        SendMessageW(hwnd, 0x318, dc, 4);
    }
    let after = unsafe { (GetTextColor(dc), GetBkMode(dc)) };
    let result = unsafe { std::slice::from_raw_parts(bits, width * height * 4) }.to_vec();
    unsafe {
        SelectObject(dc, old);
        DeleteObject(dib);
        DeleteDC(dc);
    }
    if preserve_dc {
        assert_eq!(before, after, "paint changed the caller's DC state");
    }
    result
}

#[test]
fn native_buttons_keep_dialog_contract_and_render_states() {
    let fixture = Fixture::new();
    fixture.size(924, 741);
    let (button, source) = (fixture.control(APPLY), fixture.control(SOURCE));
    unsafe {
        EnableWindow(button, 1);
        SetFocus(source);
    }
    let preserved = unsafe { GetWindowLongPtrW(button, -16) } & !15;
    let mut frames = Vec::new();
    fixture.state.borrow().set_default(PLAN);
    frames.push(raster(button, true));
    fixture.state.borrow().set_default(APPLY);
    assert_eq!(unsafe { SendMessageW(button, 0x87, 0, 0) } & 0x10, 0x10);
    let hwnd = fixture.state.borrow().hwnd;
    assert_eq!(
        unsafe { SendMessageW(hwnd, 0x400, 0, 0) } & 0xffff,
        APPLY as isize
    );
    frames.push(raster(button, true));
    unsafe {
        SetFocus(button);
    }
    assert_eq!(unsafe { GetFocus() }, button);
    frames.push(raster(button, true));
    unsafe {
        SendMessageW(button, 0xf3, 1, 0);
    }
    frames.push(raster(button, true));
    unsafe {
        SendMessageW(button, 0xf3, 0, 0);
        EnableWindow(button, 0);
    }
    frames.push(raster(button, true));
    assert_eq!(
        frames
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        5
    );
    for frame in &frames {
        assert!(
            frame
                .chunks_exact(4)
                .filter(|p| p[..3] == [0x2b, 0x16, 0x14] || p[..3] == [0x4b, 0x30, 0x2b])
                .count()
                > 100
        );
        assert!(
            frame
                .chunks_exact(4)
                .filter(|p| p[0].max(p[1]).max(p[2]) > 0x80)
                .count()
                > 30
        );
    }
    assert_eq!(
        unsafe { GetWindowLongPtrW(button, -16) } & !(15 | 0x0800_0000),
        preserved
    );
    assert_eq!(unsafe { IsWindowEnabled(button) }, 0);
    println!(
        "SETUP_NEON_STATES normal/default/focused/pressed/disabled=5 native-button=true dc-restored=true"
    );
}

#[test]
fn native_setup_fits_actual_fonts_and_compact_bounds() {
    let fixture = Fixture::new();
    for (scale, width, height) in [
        (100, 840, 600),
        (125, 1024, 640),
        (150, 1280, 760),
        // The native minimum is measured at the narrowest supported width.
        // At 200% font size it needs 1182 px on the CI font fixture, even
        // though the wider layout itself would fit in a shorter window.
        (200, 1680, 1200),
    ] {
        let fonts = [(15, 400), (22, 600)].map(|(h, weight)| unsafe {
            CreateFontW(
                -h * scale / 100,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Segoe UI").as_ptr(),
            )
        });
        assert!(!fonts.contains(&0));
        for (&id, &control) in &fixture.state.borrow().controls {
            unsafe {
                SendMessageW(control, 0x30, fonts[usize::from(id == 300)], 1);
            }
        }
        fixture.size(width, height);
        let state = fixture.state.borrow();
        let mut placed = Vec::new();
        for (&id, &control) in &state.controls {
            let mut rect = Rect::default();
            unsafe {
                GetWindowRect(control, &mut rect);
                MapWindowPoints(0, state.hwnd, &mut rect, 2);
            }
            assert!(
                rect.left >= 0
                    && rect.top >= 0
                    && rect.right > rect.left
                    && rect.bottom > rect.top
                    && rect.right <= width
                    && rect.bottom <= height,
                "out of client: {id} scale {scale}"
            );
            if BUTTONS.contains(&id) || [300, 301, 303, 310, 311, 312].contains(&id) {
                let wrap = !BUTTONS.contains(&id);
                let padding = if wrap { 0 } else { 16 };
                let size = theme::extent(control, rect.right - rect.left - padding, wrap);
                assert!(
                    size[0] <= rect.right - rect.left - padding
                        && size[1] <= rect.bottom - rect.top,
                    "clipped native label {id} scale {scale}: {size:?}"
                );
            }
            for (other, prior) in &placed {
                let prior: &Rect = prior;
                assert!(
                    rect.right <= prior.left
                        || rect.left >= prior.right
                        || rect.bottom <= prior.top
                        || rect.top >= prior.bottom,
                    "overlap {id}/{other} scale {scale}"
                );
            }
            placed.push((id, rect));
        }
        assert_eq!(placed.len(), 19);
        drop(state);
        // Reset the borrowed font handles before deleting the fixture fonts.
        fixture.state.borrow_mut().fonts();
        for font in fonts {
            unsafe {
                DeleteObject(font);
            }
        }
    }
    println!(
        "SETUP_NEON_GEOMETRY client/font=840x600@100,1024x640@125,1280x760@150,1680x1200@200 controls=19 overlaps=0 clipped-labels=0 monitor-dpi-changed=false"
    );
}

#[test]
fn high_contrast_button_branch_delegates_to_windows() {
    let fixture = Fixture::new();
    let decorated = fixture.control(PLAN);
    fixture.state.borrow().set_default(APPLY);
    unsafe {
        SendMessageW(decorated, 0xf4, 0, 1);
        SetFocus(fixture.control(SOURCE));
    }
    let mut rect = Rect::default();
    unsafe {
        GetClientRect(decorated, &mut rect);
    }
    let plain = unsafe {
        CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("Проверить план").as_ptr(),
            0x50010000,
            0,
            0,
            rect.right,
            rect.bottom,
            fixture.state.borrow().hwnd,
            900,
            GetModuleHandleW(null()),
            null_mut(),
        )
    };
    assert_ne!(plain, 0);
    unsafe {
        SendMessageW(plain, 0x30, SendMessageW(decorated, 0x31, 0, 0) as usize, 0);
    }
    // This selects the production fallback branch; the OS setting is untouched.
    unsafe {
        theme::attach(decorated, 1);
    }
    for enabled in [1, 0] {
        unsafe {
            EnableWindow(decorated, enabled);
            EnableWindow(plain, enabled);
        }
        let expected = raster(plain, false);
        assert!(
            expected
                .chunks_exact(4)
                .filter(|p| p[0].max(p[1]).max(p[2]) > 0x80)
                .count()
                > 30
        );
        assert_eq!(raster(decorated, false), expected);
    }
    unsafe {
        DestroyWindow(plain);
    }
    println!("SETUP_NEON_HIGH_CONTRAST native-equality=2 os-setting-changed=false");
}
