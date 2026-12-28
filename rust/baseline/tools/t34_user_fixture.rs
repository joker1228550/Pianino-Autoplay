//! Standalone owned-USER calibration. Never opens Studio or a foreign window.
//! Compile with the repository's Rust 1.88.0, without additional dependencies.
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(not(windows))]
fn main() {
    eprintln!("The owned-USER fixture requires Windows x64.");
    std::process::exit(2);
}

#[cfg(windows)]
mod native {
    use std::{
        collections::BTreeMap,
        ffi::c_void,
        io::{self, BufRead, Write},
        mem::{align_of, size_of},
        sync::mpsc,
        thread,
        time::{Duration, Instant},
    };

    type Handle = *mut c_void;
    #[repr(C)]
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    struct Accel {
        flags: u8,
        key: u16,
        command: u16,
    }
    // Six-byte ACCEL entries retain their native stride. Align the array
    // passed across create/copy to a DWORD boundary, rather than changing
    // the entry type's size by increasing its own alignment.
    #[repr(C, align(4))]
    #[derive(Default)]
    struct AccelBuffer([Accel; 1]);
    #[repr(C)]
    #[derive(Default)]
    struct Message {
        hwnd: Handle,
        kind: u32,
        wp: usize,
        lp: isize,
        time: u32,
        point: [i32; 2],
        private: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateMenu() -> Handle;
        fn DestroyMenu(menu: Handle) -> i32;
        fn IsMenu(menu: Handle) -> i32;
        fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: *const u16) -> i32;
        fn GetMenuItemCount(menu: Handle) -> i32;
        fn GetMenuItemID(menu: Handle, index: i32) -> u32;
        fn CreateAcceleratorTableW(rows: *const Accel, count: i32) -> Handle;
        fn DestroyAcceleratorTable(table: Handle) -> i32;
        fn CopyAcceleratorTableW(table: Handle, rows: *mut Accel, count: i32) -> i32;
        fn GetGuiResources(process: Handle, flags: u32) -> u32;
        fn PeekMessageW(
            message: *mut Message,
            hwnd: Handle,
            first: u32,
            last: u32,
            remove: u32,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GetLastError() -> u32;
        fn GetModuleHandleW(name: *const u16) -> Handle;
        fn GetProcAddress(module: Handle, name: *const u8) -> Handle;
        fn GetProcessTimes(
            process: Handle,
            created: *mut u64,
            ended: *mut u64,
            kernel: *mut u64,
            user: *mut u64,
        ) -> i32;
    }
    fn users() -> u32 {
        // Current process only; zero is a valid initial count for this fixture.
        unsafe { GetGuiResources(GetCurrentProcess(), 1) }
    }
    fn line(value: &str) {
        let mut out = io::stdout().lock();
        writeln!(out, "{value}").expect("fixture output");
        out.flush().expect("fixture output flush");
    }
    #[derive(Clone, Copy)]
    enum Kind {
        Menu,
        Accelerator,
    }
    struct Object {
        handle: Handle,
        kind: Kind,
        expected: Accel,
    }
    impl Drop for Object {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                unsafe {
                    match self.kind {
                        Kind::Menu => {
                            DestroyMenu(self.handle);
                        }
                        Kind::Accelerator => {
                            DestroyAcceleratorTable(self.handle);
                        }
                    }
                }
            }
        }
    }
    struct Request {
        ordinal: u32,
        operation: String,
        slot: u16,
    }
    struct Reply {
        ordinal: u32,
        tid: u32,
        slot: u16,
        operation: String,
        handle: usize,
        result: usize,
        valid: bool,
        probe: i32,
        before: u32,
        after: u32,
        remaining: usize,
        elapsed_ns: u128,
    }
    fn execute(request: Request, objects: &mut BTreeMap<u16, Object>, origin: Instant) -> Reply {
        let Request {
            ordinal,
            operation,
            slot,
        } = request;
        let before = users();
        let (handle, result, valid, probe) = unsafe {
            match operation.as_str() {
                "menu_create" => {
                    assert!(!objects.contains_key(&slot), "occupied slot");
                    let h = CreateMenu();
                    let error = if h.is_null() { GetLastError() } else { 0 };
                    assert!(!h.is_null(), "CreateMenu failed: Windows {error}");
                    // Keep cleanup ownership before any fallible native probe.
                    objects.insert(
                        slot,
                        Object {
                            handle: h,
                            kind: Kind::Menu,
                            expected: Accel::default(),
                        },
                    );
                    let text: Vec<u16> = "Owned calibration item"
                        .encode_utf16()
                        .chain(Some(0))
                        .collect();
                    assert_ne!(
                        AppendMenuW(h, 0, usize::from(1000 + slot), text.as_ptr()),
                        0
                    );
                    let count = GetMenuItemCount(h);
                    let valid = IsMenu(h) != 0
                        && count == 1
                        && GetMenuItemID(h, 0) == u32::from(1000 + slot);
                    (h as usize, h as usize, valid, count)
                }
                "accelerator_create" => {
                    assert!(!objects.contains_key(&slot), "occupied slot");
                    let expected = Accel {
                        flags: 1,
                        key: 65 + slot,
                        command: 1000 + slot,
                    };
                    let input = AccelBuffer([expected]);
                    assert_eq!(input.0.as_ptr() as usize % 4, 0);
                    let h = CreateAcceleratorTableW(input.0.as_ptr(), 1);
                    // Preserve a native failure before probes, logging or
                    // another API can change this thread's last error.
                    let error = if h.is_null() { GetLastError() } else { 0 };
                    assert!(
                        !h.is_null(),
                        "CreateAcceleratorTableW failed: Windows {error}"
                    );
                    objects.insert(
                        slot,
                        Object {
                            handle: h,
                            kind: Kind::Accelerator,
                            expected,
                        },
                    );
                    let mut copied = AccelBuffer::default();
                    let count = CopyAcceleratorTableW(h, copied.0.as_mut_ptr(), 1);
                    (
                        h as usize,
                        h as usize,
                        count == 1 && copied.0[0] == expected,
                        count,
                    )
                }
                "menu_destroy" | "accelerator_destroy" => {
                    let mut object = objects.remove(&slot).expect("missing owned slot");
                    let h = object.handle;
                    let (result, valid, probe) = match (operation.as_str(), object.kind) {
                        ("menu_destroy", Kind::Menu) => {
                            let result = DestroyMenu(h);
                            // The native handle is invalid after successful destruction.
                            (result, IsMenu(h) != 0, GetMenuItemCount(h))
                        }
                        ("accelerator_destroy", Kind::Accelerator) => {
                            let result = DestroyAcceleratorTable(h);
                            let mut copied = AccelBuffer::default();
                            let count = CopyAcceleratorTableW(h, copied.0.as_mut_ptr(), 1);
                            (result, count == 1 && copied.0[0] == object.expected, count)
                        }
                        _ => panic!("wrong owned object kind"),
                    };
                    assert_ne!(result, 0, "owned destruction failed");
                    object.handle = std::ptr::null_mut();
                    (h as usize, result as u32 as usize, valid, probe)
                }
                "menu_invalid" => {
                    let result = DestroyMenu(std::ptr::null_mut());
                    (
                        0,
                        result as u32 as usize,
                        false,
                        IsMenu(std::ptr::null_mut()),
                    )
                }
                "accelerator_invalid" => {
                    let result = DestroyAcceleratorTable(std::ptr::null_mut());
                    (
                        0,
                        result as u32 as usize,
                        false,
                        CopyAcceleratorTableW(std::ptr::null_mut(), std::ptr::null_mut(), 0),
                    )
                }
                _ => panic!("unknown fixture operation"),
            }
        };
        Reply {
            ordinal,
            tid: unsafe { GetCurrentThreadId() },
            slot,
            operation,
            handle,
            result,
            valid,
            probe,
            before,
            after: users(),
            remaining: objects.len(),
            elapsed_ns: origin.elapsed().as_nanos(),
        }
    }
    pub fn main() {
        assert_eq!(size_of::<usize>(), 8, "x64 fixture required");
        assert_eq!(size_of::<Accel>(), 6, "ACCEL ABI changed");
        assert_eq!(align_of::<Accel>(), 2, "ACCEL field alignment changed");
        assert_eq!(std::mem::offset_of!(Accel, flags), 0);
        assert_eq!(std::mem::offset_of!(Accel, key), 2);
        assert_eq!(std::mem::offset_of!(Accel, command), 4);
        assert_eq!(size_of::<[Accel; 2]>(), 12, "ACCEL array stride changed");
        assert_eq!(
            align_of::<AccelBuffer>(),
            4,
            "native ACCEL buffer alignment"
        );
        assert_eq!(
            std::env::args().skip(1).collect::<Vec<_>>(),
            ["--owned-user-fixture-v1"]
        );
        let origin = Instant::now();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (reply_tx, reply_rx) = mpsc::channel();
        let mut lanes = Vec::new();
        let mut threads = Vec::new();
        for lane in 0..2 {
            let (tx, rx) = mpsc::channel::<Request>();
            lanes.push(tx);
            let ready = ready_tx.clone();
            let reply = reply_tx.clone();
            threads.push(thread::spawn(move || {
                let mut message = Message::default();
                unsafe {
                    PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, 0);
                }
                ready.send((lane, unsafe { GetCurrentThreadId() })).unwrap();
                let mut objects = BTreeMap::new();
                while let Ok(request) = rx.recv() {
                    reply.send(execute(request, &mut objects, origin)).unwrap();
                }
                assert!(
                    objects.is_empty(),
                    "fixture retained an owned USER object at exit"
                );
            }));
        }
        drop(ready_tx);
        drop(reply_tx);
        let mut tids = [0; 2];
        for _ in 0..2 {
            let (lane, tid) = ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            tids[lane] = tid;
        }
        let name: Vec<u16> = "user32.dll".encode_utf16().chain(Some(0)).collect();
        let module = unsafe { GetModuleHandleW(name.as_ptr()) };
        assert!(!module.is_null());
        let apis = [
            "CreateMenu",
            "DestroyMenu",
            "CreateAcceleratorTableW",
            "DestroyAcceleratorTable",
        ];
        let exports = apis
            .map(|name| {
                let mut bytes = name.as_bytes().to_vec();
                bytes.push(0);
                let pointer = unsafe { GetProcAddress(module, bytes.as_ptr()) };
                assert!(!pointer.is_null(), "required USER export unavailable");
                format!("\"{name}\":{}", pointer as usize)
            })
            .join(",");
        let (mut birth, mut ended, mut kernel, mut user) = (0, 0, 0, 0);
        assert_ne!(
            unsafe {
                GetProcessTimes(
                    GetCurrentProcess(),
                    &mut birth,
                    &mut ended,
                    &mut kernel,
                    &mut user,
                )
            },
            0
        );
        let baseline = users();
        line(&format!(
            "{{\"schema\":\"pianino.owned-user-fixture.v1\",\"ready\":true,\"pid\":{},\"main_tid\":{},\"owner_tids\":[{},{}],\"created_filetime\":{birth},\"image_base\":{},\"user_baseline\":{baseline},\"apis\":{{{exports}}}}}",
            unsafe { GetCurrentProcessId() },
            unsafe { GetCurrentThreadId() },
            tids[0],
            tids[1],
            unsafe { GetModuleHandleW(std::ptr::null()) } as usize
        ));
        let mut ordinal = 0;
        for raw in io::stdin().lock().lines() {
            let raw = raw.expect("fixture input");
            assert!(raw.len() <= 128 && raw.is_ascii(), "fixture command bound");
            if raw == "quit" {
                let before_join = users();
                drop(lanes);
                for owner in threads {
                    owner.join().expect("owner thread failed");
                }
                line(&format!(
                    "{{\"done\":true,\"operations\":{ordinal},\"owners_joined\":2,\"user_before_join\":{before_join},\"user_after_join\":{}}}",
                    users()
                ));
                return;
            }
            let parts: Vec<_> = raw.split_ascii_whitespace().collect();
            assert_eq!(parts.len(), 4, "fixture command fields");
            ordinal += 1;
            assert!(
                ordinal <= 16 && parts[0].parse::<u32>().unwrap() == ordinal,
                "fixture ordinal bound"
            );
            let lane: usize = parts[1].parse().unwrap();
            let slot: u16 = parts[3].parse().unwrap();
            assert!(lane < 2 && slot <= 16);
            lanes[lane]
                .send(Request {
                    ordinal,
                    operation: parts[2].into(),
                    slot,
                })
                .unwrap();
            let r = reply_rx
                .recv_timeout(Duration::from_secs(120))
                .expect("bounded fixture owner reply");
            assert_eq!(r.ordinal, ordinal);
            line(&format!(
                "{{\"ordinal\":{},\"lane\":{lane},\"tid\":{},\"operation\":\"{}\",\"slot\":{},\"handle\":{},\"result\":{},\"valid\":{},\"probe\":{},\"user_before\":{},\"user_after\":{},\"remaining\":{},\"elapsed_ns\":{}}}",
                r.ordinal,
                r.tid,
                r.operation,
                r.slot,
                r.handle,
                r.result,
                r.valid,
                r.probe,
                r.before,
                r.after,
                r.remaining,
                r.elapsed_ns
            ));
        }
        panic!("fixture input ended without explicit quit");
    }
}

#[cfg(windows)]
fn main() {
    native::main();
}
