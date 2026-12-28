use super::*;
use crate::acapella::{
    game_collision::{Delivery, Error as GateError},
    input::{
        Edge,
        game_accepted::{DeliveryFact, Receipt},
    },
};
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
        if matches!(scan, 0x1e | 0x1f | 0x2a) {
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

fn pump_for(duration: Duration) {
    let deadline = Instant::now() + duration;
    while Instant::now() < deadline {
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

fn release_fixture_note() -> Delivery {
    let packet = packet(0x1e, false);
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
        let release = [
            packet(0x1e, false),
            packet(0x1f, false),
            packet(0x2a, false),
        ];
        unsafe {
            SendInput(
                release.len() as u32,
                release.as_ptr(),
                size_of::<Packet>() as i32,
            )
        };
    }
}

fn local_source(window: &Window, origin: Instant) -> Source {
    let target = WindowInput::capture(window.hwnd as isize).unwrap();
    Source::start_retained(
        &target,
        &crate::keys::Mapping::Virtual.preparation(),
        91,
        origin,
    )
    .unwrap()
}

fn typed_receipt(
    receipts: &mut Vec<Receipt>,
    receipt: Receipt,
    token: Token,
    key: u16,
    down: bool,
    possible: u64,
) {
    assert_eq!(receipt.token(), token);
    assert_eq!(receipt.key(), PhysicalKey(key));
    assert_eq!(receipt.edge(), if down { Edge::Down } else { Edge::Up });
    assert_eq!(receipt.delivery(), DeliveryFact::Accepted);
    assert_eq!(receipt.result(), Ok(()));
    assert_eq!(receipt.possible_owned(), possible);
    receipts.push(receipt);
}

#[test]
#[ignore = "isolated Windows desktop: real SendInput to owned receivers; not physical-keyboard acceptance"]
fn native_program_input_is_observed_as_injected_and_never_published_as_human() {
    let target = Window::new("Pianino GameAssist input owned receiver");
    target.focus();
    let check = WindowInput::capture(target.hwnd as isize).unwrap();
    for scan in [0x1e, 0x1f, 0x2a, 0x36] {
        assert!(
            !check.already_down(PhysicalKey(scan)).unwrap(),
            "fixture key initially held"
        );
    }
    let _release = ReleaseFixtureKeys;
    let foreign = Window::new("Pianino GameAssist input unrelated receiver");
    foreign.focus();
    let other = WindowInput::capture(foreign.hwnd as isize).unwrap();
    let starts = HOOK_THREAD_STARTS.load(Ordering::Relaxed);
    let origin = Instant::now();
    let mapping = crate::keys::Mapping::Virtual.preparation();
    // The real piano61 layout has s/S, but no uppercase A. Establish the
    // fixture's shifted pair before opening an observer or emitting input.
    for shifted in [false, true] {
        assert!(
            mapping
                .iter()
                .flatten()
                .any(|key| key.code == 0x1f && key.shift == shifted)
        );
    }
    assert!(matches!(
        Source::start_retained(&check, &mapping, 91, origin),
        Err(InputError::FocusLost)
    ));
    assert_eq!(HOOK_THREAD_STARTS.load(Ordering::Relaxed), starts);
    target.focus();
    // A valid capability for a different owned window must be refused before
    // any observer thread or hook starts. No raw PID/handle API is exposed.
    assert!(matches!(
        Source::start_with(
            check.clone(),
            other.duplicate_for_thread().unwrap(),
            &mapping,
            91,
            origin
        ),
        Err(InputError::InvalidSession)
    ));
    assert_eq!(HOOK_THREAD_STARTS.load(Ordering::Relaxed), starts);
    drop(other);
    let mut source = Source::start_retained(&check, &mapping, 91, origin).unwrap();
    assert_eq!(source.origin(), origin);
    assert_eq!(source.target.window_id(), target.hwnd as isize);
    drop(check); // Reader and hook keep their own retained capabilities.
    let token = source.token();
    // An idle consumer must request a fresh producer fence without waiting
    // for an input message. The observer alone timestamps the advance; the
    // wake neither emits a keyboard event nor supplies a human observation.
    let receiver_before_wake = RECEIVED.load(Ordering::Relaxed);
    let mut wake_edges = Vec::new();
    let before_wake = source
        .drain_into(token, &mut wake_edges)
        .unwrap()
        .through_ns();
    assert!(wake_edges.is_empty());
    let mut after_wake = before_wake;
    wait_until(|| {
        after_wake = source
            .drain_into(token, &mut wake_edges)
            .unwrap()
            .through_ns();
        assert!(wake_edges.is_empty());
        source.wake.observed.load(Ordering::Relaxed) > 0 && after_wake > before_wake
    });
    assert_eq!(RECEIVED.load(Ordering::Relaxed), receiver_before_wake);
    println!(
        "GAME_ASSIST_CONSUMER_WAKE observed={} before_ns={before_wake} after_ns={after_wake} receiver_edges=0 human_events=0",
        source.wake.observed.load(Ordering::Relaxed),
    );
    let mut program = source.take_game_output().unwrap().unwrap();
    assert!(source.take_game_output().unwrap().is_none());
    assert!(source.take_program_gate().is_none());
    let received_before = RECEIVED.load(Ordering::Relaxed);
    let shift = 1u64 << 0x2a;
    let note = 1u64 << 0x1e;
    let shifted_note = 1u64 << 0x1f;
    let mut receipts = Vec::new();
    // Every edge now passes the production typed sender. No test SendInput
    // closure sits between GameAccepted and the operating system.
    for (key, down, possible) in [
        (0x2a, true, shift),
        (0x1f, true, shift | shifted_note),
        (0x1f, false, shift),
        (0x2a, false, 0),
        (0x1e, true, note),
        (0x1e, false, 0),
    ] {
        let edge = if down { Edge::Down } else { Edge::Up };
        let receipt = program.edge(token, PhysicalKey(key), edge);
        assert_eq!(receipt.boundary(), Ok(()));
        typed_receipt(&mut receipts, receipt, token, key, down, possible);
    }
    wait_until(|| {
        RECEIVED.load(Ordering::Relaxed) >= received_before + 6
            && source
                .inbox
                .shared
                .observed_injected
                .load(Ordering::Relaxed)
                >= 6
    });
    let mut edges = Vec::new();
    let fence = source.drain_into(token, &mut edges).unwrap();
    assert!(edges.is_empty());
    assert!(fence.through_ns() > 0);
    assert_eq!(source.held_mask(token).unwrap(), 0);

    let down = program.edge(token, PhysicalKey(0x1e), Edge::Down);
    typed_receipt(&mut receipts, down, token, 0x1e, true, note);
    wait_until(|| {
        source
            .inbox
            .shared
            .observed_injected
            .load(Ordering::Relaxed)
            >= 7
    });
    source.stop(token).unwrap();
    assert_eq!(
        source.drain_into(token, &mut edges),
        Err(InputError::Stopped)
    );
    assert!(edges.is_empty());
    let cleanup = program.cleanup();
    assert!(cleanup.complete());
    assert_eq!(cleanup.receipts().len(), 1);
    let up = cleanup.receipts()[0];
    typed_receipt(&mut receipts, up, token, 0x1e, false, 0);
    // After the exact final Up cleared ownership, the deliberately stopped
    // hook may already have retired. Neither observation erases that Up.
    assert!(matches!(
        up.boundary(),
        Err(GateError::Boundary(InputError::Stopped) | GateError::CaptureUnknown)
    ));
    assert!(program.clean());
    assert!(program.status().is_err());
    wait_until(|| RECEIVED.load(Ordering::Relaxed) >= received_before + 8);
    let injected = source
        .inbox
        .shared
        .observed_injected
        .load(Ordering::Relaxed);
    assert!(injected >= 7);
    drop(program);
    drop(source);

    // The only direct fixture sender below restores an attempted fixture key
    // after its deliberately abandoned observer. It does not fabricate an
    // accepted Up in the production owner's ledger.
    let mut bounded = local_source(&target, origin);
    let mut obligation = bounded.take_game_output().unwrap().unwrap();
    let down = obligation.edge(obligation.token(), PhysicalKey(0x1e), Edge::Down);
    assert_eq!(down.delivery(), DeliveryFact::Accepted);
    assert_eq!(down.result(), Ok(()));
    typed_receipt(&mut receipts, down, bounded.token(), 0x1e, true, note);
    wait_until(|| {
        bounded
            .inbox
            .shared
            .observed_injected
            .load(Ordering::Relaxed)
            >= 1
    });
    let abandoned_injected = bounded
        .inbox
        .shared
        .observed_injected
        .load(Ordering::Relaxed);
    bounded.stop(bounded.token()).unwrap();
    let dropping = Instant::now();
    drop(bounded);
    let drop_elapsed_ms = dropping.elapsed().as_millis();
    assert!(
        drop_elapsed_ms < 1000,
        "observer Drop waited for an unresolved release"
    );
    assert_eq!(obligation.boundary(), Err(GateError::CaptureUnknown));
    assert_eq!(obligation.possible_owned(), note);
    let refused = obligation.cleanup();
    assert!(!refused.complete());
    assert_eq!(refused.receipts().len(), 1);
    assert_eq!(
        refused.receipts()[0].delivery(),
        DeliveryFact::WriterNotCalled
    );
    assert_eq!(
        refused.receipts()[0].result(),
        Err(crate::acapella::input::game_accepted::Error::Gate(
            GateError::CaptureUnknown
        ))
    );
    println!(
        "GAME_ASSIST_BLOCKED_CLEANUP session={} epoch={} key=30 down=false writer_called=false possible={note} reason=capture_unknown",
        obligation.token().session(),
        obligation.token().epoch()
    );
    assert_eq!(release_fixture_note(), Delivery::Accepted);
    assert_eq!(obligation.possible_owned(), note);
    drop(obligation);
    wait_until(|| RECEIVED.load(Ordering::Relaxed) >= received_before + 10);

    let mut next = local_source(&target, origin);
    assert_ne!(next.token(), token);
    let mut focus_obligation = next.take_game_output().unwrap().unwrap();
    let focus_token = next.token();
    let down = focus_obligation.edge(focus_token, PhysicalKey(0x1e), Edge::Down);
    typed_receipt(&mut receipts, down, focus_token, 0x1e, true, note);
    wait_until(|| {
        RECEIVED.load(Ordering::Relaxed) >= received_before + 11
            && next.inbox.shared.observed_injected.load(Ordering::Relaxed) >= 1
    });
    let focus_injected = next.inbox.shared.observed_injected.load(Ordering::Relaxed);
    assert!(next.drain_into(focus_token, &mut edges).is_ok());
    assert!(edges.is_empty());
    foreign.focus();
    wait_until(|| next.status() == Err(InputError::FocusLost));
    assert!(matches!(
        next.take_game_output(),
        Err(InputError::FocusLost)
    ));
    let focus_before = RECEIVED.load(Ordering::Relaxed);
    let refused = focus_obligation.cleanup();
    assert!(!refused.complete());
    assert_eq!(refused.remaining(), note);
    assert_eq!(refused.receipts().len(), 1);
    let blocked = refused.receipts()[0];
    assert_eq!(blocked.token(), focus_token);
    assert_eq!(
        (blocked.key(), blocked.edge()),
        (PhysicalKey(0x1e), Edge::Up)
    );
    assert_eq!(blocked.delivery(), DeliveryFact::WriterNotCalled);
    assert_eq!(
        blocked.result(),
        Err(crate::acapella::input::game_accepted::Error::Gate(
            GateError::CaptureUnknown
        ))
    );
    assert_eq!(blocked.possible_owned(), note);
    // Service both owned receivers while the unrelated one is foreground.
    // No cleanup Up may be redirected to it, even though the process and
    // UI thread are the same as those of the originally selected target.
    pump_for(Duration::from_millis(40));
    let focus_after = RECEIVED.load(Ordering::Relaxed);
    assert_eq!(unsafe { GetForegroundWindow() }, foreign.hwnd);
    assert_eq!(focus_after, focus_before);
    println!(
        "GAME_ASSIST_FOCUS_CLEANUP session={} epoch={} key=30 down=false writer_called=false possible={note} received_before={focus_before} received_after={focus_after} reason=capture_unknown",
        focus_token.session(),
        focus_token.epoch()
    );
    target.focus();
    assert_eq!(
        next.drain_into(next.token(), &mut edges),
        Err(InputError::FocusLost)
    );
    assert!(edges.is_empty());
    assert_eq!(focus_obligation.boundary(), Err(GateError::CaptureUnknown));
    assert_eq!(focus_obligation.possible_owned(), note);
    // Explicit fixture teardown after returning to its own receiver. It is
    // not a production cleanup receipt and cannot clear the retained mask.
    assert_eq!(release_fixture_note(), Delivery::Accepted);
    wait_until(|| RECEIVED.load(Ordering::Relaxed) >= received_before + 12);
    assert_eq!(focus_obligation.possible_owned(), note);
    for (index, receipt) in receipts.iter().enumerate() {
        let stopped = receipt.boundary() == Err(GateError::Boundary(InputError::Stopped));
        println!(
            "GAME_ASSIST_TYPED_EDGE ordinal={} session={} epoch={} key={} down={} accepted=true stopped={} possible={}",
            index + 1,
            receipt.token().session(),
            receipt.token().epoch(),
            receipt.key().0,
            receipt.edge() == Edge::Down,
            stopped,
            receipt.possible_owned()
        );
    }
    println!(
        "GAME_ASSIST_NON_INJECTED_NATIVE_PASS injected_observed={injected} human_events=0 stop_terminal=true focus_terminal=true guarded_cleanup=true drop_elapsed_ms={drop_elapsed_ms} pending_retained=true typed_edges=10 abandoned_injected={abandoned_injected} focus_injected={focus_injected} focus_retained=true no_redirected_up=true retained_target=true wrong_target_refused=true hardware_acceptance=false live_integration=false"
    );
}
