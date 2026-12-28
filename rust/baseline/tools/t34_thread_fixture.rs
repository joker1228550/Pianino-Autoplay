//! Serial, owned-thread calibration for the external T34 observer.
//! It creates no Studio process or windows and never touches another process.
//! Build with the repository's Rust 1.88.0; no additional dependencies.

#[cfg(not(windows))]
fn main() {
    eprintln!("The owned-thread fixture requires Windows x64.");
    std::process::exit(2);
}

#[cfg(windows)]
mod native {
    use std::{
        ffi::c_void,
        io::{self, BufRead, Write},
        mem::size_of,
        ptr,
        sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
    };

    type Handle = *mut c_void;
    type ThreadStart = unsafe extern "system" fn(*mut c_void) -> u32;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;
    const STILL_ACTIVE: u32 = 259;
    const TIMEOUT_MS: u32 = 5_000;
    const QUEUE: u32 = 1;
    const EXIT: u32 = 2;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    impl FileTime {
        fn value(&self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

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

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> Handle;
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GetLastError() -> u32;
        fn SetLastError(error: u32);
        fn CreateEventW(
            attributes: *const c_void,
            manual_reset: i32,
            initial_state: i32,
            name: *const u16,
        ) -> Handle;
        fn SetEvent(event: Handle) -> i32;
        fn CreateThread(
            attributes: *const c_void,
            stack_size: usize,
            start: Option<ThreadStart>,
            parameter: *mut c_void,
            flags: u32,
            thread_id: *mut u32,
        ) -> Handle;
        fn GetThreadId(thread: Handle) -> u32;
        fn GetProcessIdOfThread(thread: Handle) -> u32;
        fn GetThreadTimes(
            thread: Handle,
            created: *mut FileTime,
            ended: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetProcessTimes(
            process: Handle,
            created: *mut FileTime,
            ended: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetExitCodeThread(thread: Handle, code: *mut u32) -> i32;
        fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetGuiResources(process: Handle, flags: u32) -> u32;
        fn PeekMessageW(
            message: *mut Message,
            hwnd: Handle,
            first: u32,
            last: u32,
            remove: u32,
        ) -> i32;
    }

    struct OwnedHandle(Handle);
    impl OwnedHandle {
        fn new(handle: Handle, operation: &str) -> Self {
            assert!(!handle.is_null(), "{operation}: {}", unsafe {
                GetLastError()
            });
            Self(handle)
        }
        fn close(&mut self) -> bool {
            if self.0.is_null() {
                return true;
            }
            if unsafe { CloseHandle(self.0) } == 0 {
                return false;
            }
            self.0 = ptr::null_mut();
            true
        }
    }
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            let _ = self.close();
        }
    }

    struct Context {
        request: Handle,
        ack: Handle,
        command: AtomicU32,
        completed: AtomicU32,
        worker_tid: AtomicU32,
        worker_lane: AtomicU32,
        queue_initialized: AtomicBool,
        peek_result: AtomicI32,
        peek_last_error: AtomicU32,
    }

    // These two real entry points are intentionally distinct. Their exact PCs,
    // not an assumed system handle-type number, are the qualification oracle.
    unsafe extern "system" fn entry_a(parameter: *mut c_void) -> u32 {
        unsafe { worker(parameter, 1) }
    }
    unsafe extern "system" fn entry_b(parameter: *mut c_void) -> u32 {
        unsafe { worker(parameter, 2) }
    }

    unsafe fn worker(parameter: *mut c_void, lane: u32) -> u32 {
        if parameter.is_null() {
            return 10;
        }
        // The main thread keeps this Box alive until the real thread is joined.
        // No assertion or Rust panic crosses either native entry point.
        let context = unsafe { &*(parameter as *const Context) };
        context
            .worker_tid
            .store(unsafe { GetCurrentThreadId() }, Ordering::Release);
        context.worker_lane.store(lane, Ordering::Release);
        if unsafe { SetEvent(context.ack) } == 0 {
            return 11;
        }
        loop {
            if unsafe { WaitForSingleObject(context.request, u32::MAX) } != WAIT_OBJECT_0 {
                return 12;
            }
            let command = context.command.load(Ordering::Acquire);
            match command {
                QUEUE => {
                    if context.queue_initialized.load(Ordering::Acquire) {
                        return 13;
                    }
                    let mut message = Message::default();
                    unsafe { SetLastError(0) };
                    let result = unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 0) };
                    context.peek_result.store(result, Ordering::Release);
                    context
                        .peek_last_error
                        .store(unsafe { GetLastError() }, Ordering::Release);
                    context.queue_initialized.store(true, Ordering::Release);
                }
                EXIT => {}
                _ => return 14,
            }
            context.completed.store(command, Ordering::Release);
            if unsafe { SetEvent(context.ack) } == 0 {
                return 15;
            }
            if command == EXIT {
                return 0;
            }
        }
    }

    struct Lane {
        context: Box<Context>,
        thread: OwnedHandle,
        request: OwnedHandle,
        ack: OwnedHandle,
        lane: u32,
        tid: u32,
        birth: u64,
        entry_pc: usize,
        original_handle: usize,
        queue_requested: bool,
        exited: bool,
        exit_code: u32,
    }
    impl Lane {
        fn create(lane: u32, entry: ThreadStart) -> Self {
            let request = OwnedHandle::new(
                unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) },
                "CreateEventW(request)",
            );
            let ack = OwnedHandle::new(
                unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) },
                "CreateEventW(ack)",
            );
            let mut context = Box::new(Context {
                request: request.0,
                ack: ack.0,
                command: AtomicU32::new(0),
                completed: AtomicU32::new(0),
                worker_tid: AtomicU32::new(0),
                worker_lane: AtomicU32::new(0),
                queue_initialized: AtomicBool::new(false),
                peek_result: AtomicI32::new(-1),
                peek_last_error: AtomicU32::new(0),
            });
            let mut tid = 0;
            let thread = OwnedHandle::new(
                unsafe {
                    CreateThread(
                        ptr::null(),
                        0,
                        Some(entry),
                        (&mut *context as *mut Context).cast(),
                        0,
                        &mut tid,
                    )
                },
                "CreateThread",
            );
            let original_handle = thread.0 as usize;
            let mut result = Self {
                context,
                thread,
                request,
                ack,
                lane,
                tid,
                birth: 0,
                entry_pc: entry as usize,
                original_handle,
                queue_requested: false,
                exited: false,
                exit_code: STILL_ACTIVE,
            };
            assert_eq!(
                unsafe { WaitForSingleObject(result.ack.0, TIMEOUT_MS) },
                WAIT_OBJECT_0,
                "worker ready timeout"
            );
            assert_ne!(tid, 0);
            assert_eq!(unsafe { GetThreadId(result.thread.0) }, tid);
            assert_eq!(unsafe { GetProcessIdOfThread(result.thread.0) }, unsafe {
                GetCurrentProcessId()
            });
            assert_eq!(result.context.worker_tid.load(Ordering::Acquire), tid);
            assert_eq!(result.context.worker_lane.load(Ordering::Acquire), lane);
            let mut created = FileTime::default();
            let mut ended = FileTime::default();
            let mut kernel = FileTime::default();
            let mut user = FileTime::default();
            assert_ne!(
                unsafe {
                    GetThreadTimes(
                        result.thread.0,
                        &mut created,
                        &mut ended,
                        &mut kernel,
                        &mut user,
                    )
                },
                0
            );
            result.birth = created.value();
            assert_ne!(result.birth, 0);
            result
        }

        fn command(&mut self, command: u32) {
            assert!(!self.exited && !self.thread.0.is_null());
            if command == QUEUE {
                assert!(!self.queue_requested);
                self.queue_requested = true;
            }
            self.context.completed.store(0, Ordering::Release);
            self.context.command.store(command, Ordering::Release);
            assert_ne!(unsafe { SetEvent(self.request.0) }, 0);
            assert_eq!(
                unsafe { WaitForSingleObject(self.ack.0, TIMEOUT_MS) },
                WAIT_OBJECT_0,
                "worker command timeout"
            );
            assert_eq!(self.context.completed.load(Ordering::Acquire), command);
            if command == EXIT {
                assert_eq!(
                    unsafe { WaitForSingleObject(self.thread.0, TIMEOUT_MS) },
                    WAIT_OBJECT_0,
                    "worker join timeout"
                );
                self.exited = true;
            }
            assert_ne!(
                unsafe { GetExitCodeThread(self.thread.0, &mut self.exit_code) },
                0
            );
            assert_eq!(self.exit_code, if self.exited { 0 } else { STILL_ACTIVE });
        }

        fn close_joined(&mut self) {
            assert!(self.exited);
            assert!(self.thread.close(), "CloseHandle(thread)");
            assert!(self.request.close(), "CloseHandle(request)");
            assert!(self.ack.close(), "CloseHandle(ack)");
        }

        fn validate_snapshot(&self) {
            if self.thread.0.is_null() {
                assert!(self.exited);
                return;
            }
            assert_eq!(unsafe { GetThreadId(self.thread.0) }, self.tid);
            assert_eq!(self.context.worker_tid.load(Ordering::Acquire), self.tid);
            assert_eq!(self.context.worker_lane.load(Ordering::Acquire), self.lane);
            let mut actual_exit = 0;
            assert_ne!(
                unsafe { GetExitCodeThread(self.thread.0, &mut actual_exit) },
                0
            );
            assert_eq!(
                actual_exit, self.exit_code,
                "thread state changed outside a command"
            );
            assert_eq!(
                unsafe { WaitForSingleObject(self.thread.0, 0) },
                if self.exited {
                    WAIT_OBJECT_0
                } else {
                    WAIT_TIMEOUT
                }
            );
            let mut created = FileTime::default();
            let mut ended = FileTime::default();
            let mut kernel = FileTime::default();
            let mut user = FileTime::default();
            assert_ne!(
                unsafe {
                    GetThreadTimes(
                        self.thread.0,
                        &mut created,
                        &mut ended,
                        &mut kernel,
                        &mut user,
                    )
                },
                0
            );
            assert_eq!(created.value(), self.birth, "thread identity changed");
            if self.exited {
                assert_ne!(ended.value(), 0);
            }
        }

        fn json(&self) -> String {
            format!(
                concat!(
                    "{{\"lane\":{},\"tid\":{},\"created_filetime\":{},",
                    "\"expected_start_pc\":{},\"handle\":{},\"original_handle\":{},",
                    "\"queue_requested\":{},\"queue_initialized\":{},\"exited\":{},",
                    "\"native_exit_code\":{},\"worker_tid\":{},\"worker_lane\":{},",
                    "\"peek_result\":{},\"peek_last_error\":{}}}"
                ),
                self.lane,
                self.tid,
                self.birth,
                self.entry_pc,
                self.thread.0 as usize,
                self.original_handle,
                self.queue_requested,
                self.context.queue_initialized.load(Ordering::Acquire),
                self.exited,
                self.exit_code,
                self.context.worker_tid.load(Ordering::Acquire),
                self.context.worker_lane.load(Ordering::Acquire),
                self.context.peek_result.load(Ordering::Acquire),
                self.context.peek_last_error.load(Ordering::Acquire)
            )
        }
    }
    impl Drop for Lane {
        fn drop(&mut self) {
            if self.thread.0.is_null() || self.exited {
                return;
            }
            self.context.command.store(EXIT, Ordering::Release);
            let posted = unsafe { SetEvent(self.request.0) } != 0;
            let joined = posted
                && unsafe { WaitForSingleObject(self.thread.0, TIMEOUT_MS) } == WAIT_OBJECT_0;
            if !joined {
                // Do not free a Context that a native thread can still access.
                // A failed cleanup cannot emit a successful fixture receipt.
                eprintln!("Owned-thread fixture could not join its native worker");
                std::process::exit(3);
            }
            self.exited = true;
        }
    }

    fn process_birth() -> u64 {
        let mut created = FileTime::default();
        let mut ended = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();
        assert_ne!(
            unsafe {
                GetProcessTimes(
                    GetCurrentProcess(),
                    &mut created,
                    &mut ended,
                    &mut kernel,
                    &mut user,
                )
            },
            0
        );
        assert_ne!(created.value(), 0);
        created.value()
    }

    fn report(phase: &str, birth: u64, lanes: &[Lane; 2], handles_closed: bool) {
        for lane in lanes {
            lane.validate_snapshot();
        }
        let mut out = io::stdout().lock();
        writeln!(
            out,
            concat!(
                "{{\"schema\":\"pianino.t34-owned-thread.fixture.v1\",",
                "\"phase\":\"{}\",\"pid\":{},\"main_tid\":{},",
                "\"process_created_filetime\":{},\"user_objects\":{},",
                "\"handles_closed\":{},\"threads\":[{},{}]}}"
            ),
            phase,
            unsafe { GetCurrentProcessId() },
            unsafe { GetCurrentThreadId() },
            birth,
            unsafe { GetGuiResources(GetCurrentProcess(), 1) },
            handles_closed,
            lanes[0].json(),
            lanes[1].json()
        )
        .expect("fixture output");
        out.flush().expect("fixture flush");
    }

    pub fn main() {
        assert_eq!(size_of::<usize>(), 8, "Windows x64 is required");
        assert_eq!(size_of::<Message>(), 48, "MSG ABI changed");
        assert_eq!(size_of::<FileTime>(), 8, "FILETIME ABI changed");
        assert_eq!(
            std::env::args().skip(1).collect::<Vec<_>>(),
            ["--owned-thread-fixture-v1"]
        );
        assert_ne!(
            entry_a as usize, entry_b as usize,
            "entry points were merged"
        );
        let birth = process_birth();
        // Stabilize the main thread's queue before the controlled owners exist.
        let mut message = Message::default();
        unsafe { PeekMessageW(&mut message, ptr::null_mut(), 0, 0, 0) };
        let mut lanes = [Lane::create(1, entry_a), Lane::create(2, entry_b)];
        assert_ne!(lanes[0].tid, lanes[1].tid);
        assert_ne!(lanes[0].original_handle, lanes[1].original_handle);
        report("threads-ready", birth, &lanes, false);
        let input = io::stdin();
        let mut lines = input.lock().lines();
        for phase in [
            "queue-a",
            "queue-b",
            "exit-a",
            "both-exited",
            "handles-closed",
        ] {
            let command = lines
                .next()
                .expect("fixture command missing")
                .expect("fixture input");
            assert_eq!(command, "next", "unexpected fixture command");
            match phase {
                "queue-a" => lanes[0].command(QUEUE),
                "queue-b" => lanes[1].command(QUEUE),
                "exit-a" => lanes[0].command(EXIT),
                "both-exited" => lanes[1].command(EXIT),
                "handles-closed" => {
                    lanes[0].close_joined();
                    lanes[1].close_joined();
                }
                _ => unreachable!(),
            }
            report(phase, birth, &lanes, phase == "handles-closed");
        }
    }
}

#[cfg(windows)]
fn main() {
    native::main();
}
