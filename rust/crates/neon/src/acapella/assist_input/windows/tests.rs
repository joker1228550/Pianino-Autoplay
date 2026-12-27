use super::*;
use crate::acapella::{game_collision::Delivery, input::Edge};
use std::{
    mem::{offset_of, size_of},
    sync::atomic::{AtomicU64, Ordering},
};

#[test]
fn low_level_metadata_and_message_layout_match_windows_abi() {
    assert_eq!(offset_of!(KeyboardEvent, vk), 0);
    assert_eq!(offset_of!(KeyboardEvent, scan), 4);
    assert_eq!(offset_of!(KeyboardEvent, flags), 8);
    assert_eq!(offset_of!(KeyboardEvent, time), 12);
    assert_eq!(offset_of!(KeyboardEvent, extra), 16);
    if size_of::<usize>() == 8 {
        assert_eq!(size_of::<KeyboardEvent>(), 24);
        assert_eq!(size_of::<Message>(), 48);
    } else {
        assert_eq!(size_of::<KeyboardEvent>(), 20);
        assert_eq!(size_of::<Message>(), 32);
    }
}

#[repr(C)]
struct Class {
    style: u32,
    procedure: extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyPacket {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MousePacket {
    x: i32,
    y: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
union PacketData {
    key: KeyPacket,
    mouse: MousePacket,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Packet {
    kind: u32,
    data: PacketData,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const Class) -> u16;
    fn UnregisterClassW(name: *const u16, instance: Handle) -> i32;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        data: *mut c_void,
    ) -> Handle;
    fn DestroyWindow(window: Handle) -> i32;
    fn DefWindowProcW(window: Handle, message: u32, wp: usize, lp: isize) -> isize;
    fn ShowWindow(window: Handle, how: i32) -> i32;
    fn SetForegroundWindow(window: Handle) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn SetFocus(window: Handle) -> Handle;
    fn SendInput(count: u32, input: *const Packet, bytes: i32) -> u32;
}

static RECEIVED: AtomicU64 = AtomicU64::new(0);

extern "system" fn receiver(window: Handle, message: u32, wp: usize, lp: isize) -> isize {
    if matches!(message, 0x100 | 0x101 | 0x104 | 0x105) {
        let scan = ((lp as usize >> 16) & 0xff) as u8;
        if matches!(scan, 0x1e | 0x2a) {
            RECEIVED.fetch_add(1, Ordering::Relaxed);
        }
    }
    // SAFETY: ordinary processing for this fixture-owned window.
    unsafe { DefWindowProcW(window, message, wp, lp) }
}

fn utf16(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

struct Window {
    hwnd: Handle,
    class: Vec<u16>,
    instance: Handle,
}

impl Window {
    fn new(label: &str) -> Self {
        let class = utf16(label);
        let instance = unsafe { GetModuleHandleW(ptr::null()) };
        let definition = Class {
            style: 0,
            procedure: receiver,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: ptr::null_mut(),
            cursor: ptr::null_mut(),
            background: ptr::null_mut(),
            menu: ptr::null(),
            name: class.as_ptr(),
        };
        assert_ne!(unsafe { RegisterClassW(&definition) }, 0);
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0x10cf0000,
                30,
                30,
                440,
                180,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null_mut(),
            )
        };
        assert!(!hwnd.is_null());
        Self {
            hwnd,
            class,
            instance,
        }
    }
    fn focus(&self) {
        // The test changes focus only between its own two local receivers.
        unsafe {
            ShowWindow(self.hwnd, 5);
            SetForegroundWindow(self.hwnd);
            SetFocus(self.hwnd);
        }
        wait_until(|| unsafe { GetForegroundWindow() == self.hwnd });
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            UnregisterClassW(self.class.as_ptr(), self.instance);
        }
    }
}

fn pump() {
    let mut message = Message::default();
    while unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 1) } != 0 {
        unsafe { DispatchMessageW(&message) };
    }
}

fn wait_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "native owned-receiver observation timed out"
        );
        pump();
        thread::sleep(Duration::from_millis(2));
    }
    pump();
}

fn packet(scan: u16, down: bool) -> Packet {
    let mut data = PacketData {
        mouse: MousePacket {
            x: 0,
            y: 0,
            data: 0,
            flags: 0,
            time: 0,
            extra: 0,
        },
    };
    data.key = KeyPacket {
        vk: 0,
        scan,
        flags: 8 | if down { 0 } else { 2 },
        time: 0,
        extra: 0,
    };
    Packet { kind: 1, data }
}

fn inject_pair() {
    let packets = [
        packet(0x2a, true),
        packet(0x1e, true),
        packet(0x1e, false),
        packet(0x2a, false),
    ];
    assert_eq!(
        unsafe { SendInput(4, packets.as_ptr(), size_of::<Packet>() as i32) },
        4
    );
}

fn send_program_edge(key: PhysicalKey, edge: Edge) -> Delivery {
    let packet = packet(key.0, edge == Edge::Down);
    match unsafe { SendInput(1, &packet, size_of::<Packet>() as i32) } {
        1 => Delivery::Accepted,
        0 => Delivery::Rejected,
        _ => Delivery::Partial,
    }
}

struct ReleaseFixtureKeys;

impl Drop for ReleaseFixtureKeys {
    fn drop(&mut self) {
        // Initial holds were checked empty before the fixture's first send.
        // Pair attempted fixture inputs even if a native assertion failed.
        let release = [packet(0x1e, false), packet(0x2a, false)];
        unsafe { SendInput(2, release.as_ptr(), size_of::<Packet>() as i32) };
    }
}

fn local_source(window: &Window, origin: Instant) -> Source {
    let hwnd = window.hwnd as isize;
    let target = WindowInput::capture(hwnd).unwrap();
    let mapping = crate::keys::Mapping::Virtual.preparation();
    // Only the test can use this private factory for its own process.
    // Production start requires an opaque explicitly selected Selection.
    Source::start_with(
        target,
        move || WindowInput::capture(hwnd),
        &mapping,
        91,
        origin,
    )
    .unwrap()
}

#[test]
#[ignore = "isolated Windows desktop: real SendInput to owned receivers; not physical-keyboard acceptance"]
fn native_program_input_is_observed_as_injected_and_never_published_as_human() {
    let target = Window::new("Pianino GameAssist input owned receiver");
    target.focus();
    let check = WindowInput::capture(target.hwnd as isize).unwrap();
    for scan in [0x1e, 0x2a, 0x36] {
        assert!(
            !check.already_down(PhysicalKey(scan)).unwrap(),
            "fixture key initially held"
        );
    }
    let _release = ReleaseFixtureKeys;
    let origin = Instant::now();
    let mut source = local_source(&target, origin);
    assert_eq!(source.origin(), origin);
    let token = source.token();
    let received_before = RECEIVED.load(Ordering::Relaxed);
    inject_pair();
    wait_until(|| {
        RECEIVED.load(Ordering::Relaxed) >= received_before + 4
            && source
                .inbox
                .shared
                .observed_injected
                .load(Ordering::Relaxed)
                >= 4
    });
    let mut edges = Vec::new();
    let fence = source.drain_into(token, &mut edges).unwrap();
    assert!(edges.is_empty());
    assert!(fence.through_ns() > 0);
    assert_eq!(source.held_mask(token).unwrap(), 0);
    let mut program = source.take_program_gate().unwrap();
    assert!(source.take_program_gate().is_none());
    let down = program
        .reserve(token, PhysicalKey(0x1e), Edge::Down)
        .unwrap();
    program
        .execute(down, |key, edge| {
            let result = send_program_edge(key, edge);
            if result == Delivery::Accepted {
                wait_until(|| {
                    source
                        .inbox
                        .shared
                        .observed_injected
                        .load(Ordering::Relaxed)
                        >= 5
                });
            }
            result
        })
        .unwrap();
    assert_eq!(program.possible_owned(), 1 << 0x1e);
    source.stop(token).unwrap();
    assert_eq!(
        source.drain_into(token, &mut edges),
        Err(InputError::Stopped)
    );
    assert!(edges.is_empty());
    let up = program.reserve(token, PhysicalKey(0x1e), Edge::Up).unwrap();
    program
        .execute(up, |key, edge| {
            let result = send_program_edge(key, edge);
            if result == Delivery::Accepted {
                wait_until(|| {
                    source
                        .inbox
                        .shared
                        .observed_injected
                        .load(Ordering::Relaxed)
                        >= 6
                });
            }
            result
        })
        .unwrap();
    assert_eq!(program.possible_owned(), 0);
    assert!(program.status().is_err());
    let injected = source
        .inbox
        .shared
        .observed_injected
        .load(Ordering::Relaxed);
    assert!(injected >= 6);
    drop(source);

    // A missing release receipt must not make Source::drop wait for the
    // cleanup budget, nor fabricate a clean ledger. This is our own fixture
    // Down; the separate fixture owner restores it after the observer closes.
    let mut bounded = local_source(&target, origin);
    let mut obligation = bounded.take_program_gate().unwrap();
    let down = obligation
        .reserve(bounded.token(), PhysicalKey(0x1e), Edge::Down)
        .unwrap();
    obligation
        .execute(down, |key, edge| {
            let result = send_program_edge(key, edge);
            if result == Delivery::Accepted {
                wait_until(|| {
                    bounded
                        .inbox
                        .shared
                        .observed_injected
                        .load(Ordering::Relaxed)
                        >= 1
                });
            }
            result
        })
        .unwrap();
    bounded.stop(bounded.token()).unwrap();
    let dropping = Instant::now();
    drop(bounded);
    let drop_elapsed_ms = dropping.elapsed().as_millis();
    assert!(
        drop_elapsed_ms < 1000,
        "observer Drop waited for an unresolved release"
    );
    assert!(!obligation.capture_known());
    assert_eq!(obligation.possible_owned(), 1 << 0x1e);
    assert!(
        obligation
            .reserve(obligation.token(), PhysicalKey(0x1e), Edge::Up)
            .is_err()
    );
    assert_eq!(
        send_program_edge(PhysicalKey(0x1e), Edge::Up),
        Delivery::Accepted
    );
    assert_eq!(obligation.possible_owned(), 1 << 0x1e); // No invented gate ACK.
    drop(obligation);

    let mut next = local_source(&target, origin);
    assert_ne!(next.token(), token);
    let foreign = Window::new("Pianino GameAssist input unrelated receiver");
    foreign.focus();
    wait_until(|| next.status() == Err(InputError::FocusLost));
    target.focus();
    assert_eq!(
        next.drain_into(next.token(), &mut edges),
        Err(InputError::FocusLost)
    );
    assert!(edges.is_empty());
    println!(
        "GAME_ASSIST_NON_INJECTED_NATIVE_PASS injected_observed={injected} human_events=0 stop_terminal=true focus_terminal=true guarded_cleanup=true drop_elapsed_ms={drop_elapsed_ms} pending_retained=true hardware_acceptance=false live_integration=false"
    );
}
