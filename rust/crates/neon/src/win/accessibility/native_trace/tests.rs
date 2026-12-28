use super::*;
use std::ptr::null;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        attributes: *const std::ffi::c_void,
        manual: i32,
        initial: i32,
        name: *const u16,
    ) -> isize;
    fn CloseHandle(handle: isize) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: usize,
        menu: usize,
        module: usize,
        parameter: usize,
    ) -> usize;
    fn DestroyWindow(hwnd: usize) -> i32;
    fn CreateMenu() -> usize;
    fn DestroyMenu(menu: usize) -> i32;
}

struct Boundary {
    name: &'static str,
    id: u64,
    site: u32,
    raw: i64,
    before: Snapshot,
    after: Snapshot,
    delta: [i64; 3],
}

#[test]
fn snapshot_qpc_encloses_activity_during_both_counter_queries() {
    let tick = Cell::new(1_u64);
    let stamp = || {
        let current = tick.get();
        tick.set(current + 1);
        current
    };
    let activity = Cell::new([0, 0]);
    for endpoint in [Endpoint::Before, Endpoint::After] {
        let snapshot = Snapshot::read_ordered(
            endpoint,
            |snapshot| snapshot.qpc = stamp(),
            |snapshot| {
                // A recorded callback can finish entirely during one native
                // counter query. Its interval must still overlap this edge.
                activity.set([stamp(), stamp()]);
                snapshot.handles = 1;
            },
        );
        let [entered, exited] = activity.get();
        assert!(entered < exited);
        match endpoint {
            Endpoint::Before => assert!(snapshot.qpc < entered),
            Endpoint::After => assert!(exited < snapshot.qpc),
        }
        assert_eq!(snapshot.handles, 1);
    }
}

// These independent fixture reads deliberately do not call Snapshot::read.
// Actual API return values and known native create/close deltas are the oracle.
fn oracle(owner: u32) -> Snapshot {
    unsafe {
        assert_eq!(GetCurrentThreadId(), owner);
        let mut qpc = 0;
        assert_ne!(QueryPerformanceCounter(&mut qpc), 0);
        assert!(qpc > 0);
        let mut handles = 0;
        assert_ne!(
            GetProcessHandleCount(GetCurrentProcess() as isize, &mut handles),
            0
        );
        SetLastError(0);
        let gdi = GetGuiResources(GetCurrentProcess() as isize, 0);
        assert_eq!(GetLastError(), 0);
        let user = GetGuiResources(GetCurrentProcess() as isize, 1);
        assert_eq!(GetLastError(), 0);
        Snapshot {
            qpc: qpc as u64,
            handles,
            gdi,
            user,
            valid: 15,
            error: 0,
        }
    }
}

fn boundary(
    name: &'static str,
    site: Site,
    context: Context,
    delta: [i64; 3],
    call: impl FnOnce() -> i64,
) -> Boundary {
    let before = oracle(context.owner_tid);
    unsafe { SetLastError(0x5a31) };
    let span = Span::begin(site, context);
    assert_eq!(unsafe { GetLastError() }, 0x5a31);
    let id = span.record.id;
    assert!(id > 0);
    let raw = call();
    assert_ne!(raw, 0, "native {name} operation failed");
    let last_error = unsafe { GetLastError() };
    span.finish(raw, -1, 0);
    assert_eq!(unsafe { GetLastError() }, last_error);
    let after = oracle(context.owner_tid);
    assert_eq!(
        [
            i64::from(after.handles) - i64::from(before.handles),
            i64::from(after.gdi) - i64::from(before.gdi),
            i64::from(after.user) - i64::from(before.user),
        ],
        delta,
        "native {name} counter effect differs"
    );
    Boundary {
        name,
        id,
        site: site as u32,
        raw,
        before,
        after,
        delta,
    }
}

#[test]
#[ignore = "isolated Windows process; explicit owned qualification directory"]
fn native_trace_exact_identity_resource_boundaries_and_cleanup() {
    snapshot_qpc_encloses_activity_during_both_counter_queries();
    assert_ne!(
        std::env::var_os("PN_T34_UIA_TRACE").as_deref(),
        Some(std::ffi::OsStr::new("1")),
        "qualification must independently exercise the disabled opt-in first"
    );
    let directory = PathBuf::from(
        std::env::var_os("PN_T34_UIA_TRACE_QUALIFICATION_DIR")
            .expect("native qualification requires its retained evidence directory"),
    );
    assert!(directory.is_absolute() && !directory.exists());
    fs::create_dir(&directory).unwrap();
    let class = "STATIC\0".encode_utf16().collect::<Vec<_>>();
    let title = "Pianino native trace qualification\0"
        .encode_utf16()
        .collect::<Vec<_>>();
    // The fixture deliberately creates its GUI state before the observer.
    // Trace production code never calls CreateWindow/PeekMessage/COM init.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            16,
            16,
            0,
            0,
            0,
            0,
        )
    };
    assert_ne!(hwnd, 0);
    let owner = unsafe { GetCurrentThreadId() };
    // Independently obtain the native generation; never copy the observer's
    // header or its thread_birth helper into the qualification oracle.
    let mut process_times = [FileTime::default(); 4];
    let mut thread_times = [FileTime::default(); 4];
    unsafe {
        assert_ne!(
            GetProcessTimes(
                GetCurrentProcess() as isize,
                &mut process_times[0],
                &mut process_times[1],
                &mut process_times[2],
                &mut process_times[3],
            ),
            0
        );
        assert_ne!(
            GetThreadTimes(
                GetCurrentThread(),
                &mut thread_times[0],
                &mut thread_times[1],
                &mut thread_times[2],
                &mut thread_times[3],
            ),
            0
        );
    }
    let process_birth = (u64::from(process_times[0].high) << 32) | u64::from(process_times[0].low);
    let birth = (u64::from(thread_times[0].high) << 32) | u64::from(thread_times[0].low);
    let identity = (unsafe { GetCurrentProcessId() }, process_birth);
    assert!(identity.0 != 0 && process_birth != 0 && birth >= process_birth);
    // Warm this exact USER API before the qualified +/-1 spans. The fixture's
    // owner window already initialized the GUI thread; this additional pair
    // prevents a first menu call from contaminating the measured boundary.
    let warmup_before = oracle(owner);
    let warmup_menu = unsafe { CreateMenu() };
    assert_ne!(warmup_menu, 0);
    assert_ne!(unsafe { DestroyMenu(warmup_menu) }, 0);
    let warmup_after = oracle(owner);
    assert_eq!(
        (warmup_before.handles, warmup_before.gdi, warmup_before.user),
        (warmup_after.handles, warmup_after.gdi, warmup_after.user),
        "native menu warmup did not restore resource counters"
    );
    let noop_before = oracle(owner);
    let mut disabled = Session::from_env().unwrap();
    disabled.activate_after_window_created().unwrap();
    assert!(disabled.state.is_none());
    let reads = SNAPSHOT_READS.load(Ordering::Relaxed);
    Span::begin(Site::CreateEventFixture, Context::default()).finish(0, -1, 0);
    disabled.drain();
    disabled.finish_after_cleanup().unwrap();
    assert_eq!(SNAPSHOT_READS.load(Ordering::Relaxed), reads);
    let noop_after = oracle(owner);
    assert_eq!(
        (noop_before.handles, noop_before.gdi, noop_before.user),
        (noop_after.handles, noop_after.gdi, noop_after.user)
    );

    let trace_path = directory.join("uia-native-trace.jsonl");
    let mut session = Session::configured(trace_path.clone()).unwrap();
    session.activate_after_window_created().unwrap();
    let header = session.header.as_ref().unwrap();
    assert_eq!(header.owner_tid, owner);
    assert_eq!(header.owner_created_filetime, birth);
    assert_eq!((header.pid, header.process_created_filetime), identity);
    assert_eq!(
        (header.before.handles, header.before.gdi, header.before.user),
        (header.after.handles, header.after.gdi, header.after.user),
        "preallocation added a runtime handle or GUI object"
    );
    let context = Context {
        object: new_object_id(),
        serial: 1,
        hwnd,
        owner_tid: owner,
        argument: 0,
    };
    assert!(context.object > 0);
    let created = boundary(
        "create_event",
        Site::CreateEventFixture,
        context,
        [1, 0, 0],
        || unsafe { CreateEventW(null(), 0, 0, null()) as i64 },
    );
    let closed = boundary(
        "close_event",
        Site::CloseEventFixture,
        context,
        [-1, 0, 0],
        || i64::from(unsafe { CloseHandle(created.raw as isize) }),
    );
    let menu = boundary(
        "create_menu",
        Site::CreateMenuFixture,
        context,
        [0, 0, 1],
        || unsafe { CreateMenu() as i64 },
    );
    let destroyed = boundary(
        "destroy_menu",
        Site::DestroyMenuFixture,
        context,
        [0, 0, -1],
        || i64::from(unsafe { DestroyMenu(menu.raw as usize) }),
    );
    session.drain();

    let parent = Span::begin(Site::NestedParentFixture, context);
    assert_eq!(parent.record.id, 5);
    let child = Span::begin(Site::NestedChildFixture, context);
    assert_eq!((child.record.id, child.record.parent), (6, 5));
    child.finish(0, -1, 0);
    session.drain(); // A completed nested record can drain before its parent.
    parent.finish(0, -1, 0);
    let retained = Span::begin(Site::LifetimeFixture, context);
    assert_eq!(retained.record.id, 7);
    session.stop_admission();
    assert!(!PUBLISHED.quiescent());
    assert_eq!(
        session
            .state
            .as_ref()
            .unwrap()
            .active
            .load(Ordering::Relaxed),
        1
    );
    let reads = SNAPSHOT_READS.load(Ordering::Relaxed);
    Span::begin(Site::LifetimeFixture, context).finish(0, -1, 0);
    assert_eq!(SNAPSHOT_READS.load(Ordering::Relaxed), reads);
    retained.finish(0, -1, 0);
    assert!(PUBLISHED.quiescent());
    assert_eq!(
        session
            .state
            .as_ref()
            .unwrap()
            .active
            .load(Ordering::Relaxed),
        0
    );
    assert_ne!(unsafe { DestroyWindow(hwnd) }, 0);
    session.finish_after_cleanup().unwrap();
    assert!(trace_path.is_file());
    assert_eq!(session.span_count, 7);
    assert_eq!(session.archive_overflow, 0);
    assert_eq!(session.drain_overflow, 0);
    let state = session.state.as_ref().unwrap();
    assert_eq!(state.full.load(Ordering::Relaxed), 0);
    assert_eq!(state.contended.load(Ordering::Relaxed), 0);
    assert_eq!(state.incomplete.load(Ordering::Relaxed), 0);
    assert_eq!(state.queue.pending(), 0);
    for record in &session.spans[..session.span_count] {
        assert_eq!((record.tid, record.thread_created_filetime), (owner, birth));
        assert!(record.identity_valid && record.completed);
        assert_eq!((record.before.valid, record.after.valid), (15, 15));
    }
    let mut out = BufWriter::new(
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join("qualification-oracle.json"))
            .unwrap(),
    );
    write!(out, "{{\"schema\":\"pianino.t34-uia-native-trace.fixture.v1\",\"pid\":{},\"process_created_filetime\":{},\"tid\":{},\"thread_created_filetime\":{},\"trace_file\":\"uia-native-trace.jsonl\",\"menu_warmup_succeeded\":true,\"disabled_noop\":true,\"last_error_preserved\":true,\"admission_stop_kept_live_state\":true,\"cleanup_errors\":[],\"boundaries\":[",
        identity.0, identity.1, owner, birth).unwrap();
    for (index, boundary) in [created, closed, menu, destroyed].iter().enumerate() {
        if index != 0 {
            write!(out, ",").unwrap();
        }
        write!(out, "{{\"name\":\"{}\",\"span_id\":{},\"site\":{},\"raw_return\":{},\"succeeded\":true,\"before\":",
            boundary.name, boundary.id, boundary.site, boundary.raw).unwrap();
        boundary.before.write(&mut out).unwrap();
        write!(out, ",\"after\":").unwrap();
        boundary.after.write(&mut out).unwrap();
        write!(
            out,
            ",\"expected_delta\":{{\"handles\":{},\"gdi\":{},\"user\":{}}}}}",
            boundary.delta[0], boundary.delta[1], boundary.delta[2]
        )
        .unwrap();
    }
    writeln!(out, "]}}").unwrap();
    out.flush().unwrap();
    out.get_ref().sync_all().unwrap();
    println!("PN_T34_NATIVE_TRACE_QUALIFIED version=1");
}
