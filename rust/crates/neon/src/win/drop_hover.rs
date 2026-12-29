//! OLE file hover is separate from App/UIA ownership. The target retains only
//! bounded path names, never a source COM pointer, and schedules the existing
//! import on the window owner's normal message route after Drop.
use super::*;
use std::{
    cell::{Cell, RefCell},
    ffi::c_void,
    sync::atomic::{AtomicU32, AtomicUsize, Ordering, fence},
};

pub(super) const WAKE: u32 = 0x83a0;
pub(super) const CI: u32 = 0x83a1;
const COPY: u32 = 1;
const CF_HDROP: u16 = 15;
const TYMED_HGLOBAL: u32 = 1;
const S_OK: i32 = 0;
const E_NOINTERFACE: i32 = 0x80004002u32 as i32;
const E_POINTER: i32 = 0x80004003u32 as i32;
const E_FAIL: i32 = 0x80004005u32 as i32;
const NOT_REGISTERED: i32 = 0x80040100u32 as i32;

#[repr(C)]
#[derive(PartialEq, Eq)]
struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}
const UNKNOWN: Guid = Guid {
    a: 0,
    b: 0,
    c: 0,
    d: [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
};
const TARGET: Guid = Guid {
    a: 0x122,
    b: 0,
    c: 0,
    d: [0xc0, 0, 0, 0, 0, 0, 0, 0x46],
};

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Point {
    x: i32,
    y: i32,
}
#[repr(C)]
struct Format {
    format: u16,
    device: *mut c_void,
    aspect: u32,
    index: i32,
    tymed: u32,
}
#[repr(C)]
struct Medium {
    tymed: u32,
    handle: Handle,
    release: *mut c_void,
}
#[repr(C)]
struct DataVTable {
    query: usize,
    add_ref: usize,
    release: usize,
    get_data: unsafe extern "system" fn(*mut Data, *const Format, *mut Medium) -> i32,
}
#[repr(C)]
struct Data {
    vtable: *const DataVTable,
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn OleInitialize(reserved: *mut c_void) -> i32;
    fn OleUninitialize();
    fn RegisterDragDrop(hwnd: Handle, target: *mut Target) -> i32;
    fn RevokeDragDrop(hwnd: Handle) -> i32;
    fn ReleaseStgMedium(medium: *mut Medium);
}
#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
impl Area {
    fn contains(self, point: Point) -> bool {
        (self.left..self.right).contains(&point.x) && (self.top..self.bottom).contains(&point.y)
    }
    fn center(self) -> Point {
        Point {
            x: self.left + (self.right - self.left) / 2,
            y: self.top + (self.bottom - self.top) / 2,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone {
    Full,
    Compact,
    Document,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Policy {
    hwnd: Handle,
    all: Area,
    full: bool,
    compact: Option<Area>,
    document: bool,
}
impl Policy {
    fn active(self) -> bool {
        self.full || self.compact.is_some()
    }
    fn zone(self, point: Point) -> Option<Zone> {
        if !self.all.contains(point) {
            None
        } else if self.full {
            Some(Zone::Full)
        } else if self.compact.is_some_and(|a| a.contains(point)) {
            Some(Zone::Compact)
        } else if self.document {
            Some(Zone::Document)
        } else {
            None
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Cue {
    #[default]
    Idle,
    FullAccept,
    FullReject,
    CompactAccept,
    CompactReject,
}
impl Cue {
    pub(crate) fn full(self) -> Option<(&'static str, bool)> {
        match self {
            Self::FullAccept => Some(("Отпустите файлы: проверим и добавим в библиотеку", true)),
            Self::FullReject => Some(("Этот тип файлов не поддерживается", false)),
            _ => None,
        }
    }
    pub(crate) fn compact(self) -> Option<(&'static str, bool)> {
        match self {
            Self::CompactAccept => Some(("Отпустите для проверки", true)),
            Self::CompactReject => Some(("Формат не поддерживается", false)),
            _ => None,
        }
    }
}
struct Session {
    paths: Option<Vec<PathBuf>>,
    library_ok: bool,
    document_ok: bool,
    epoch: u64,
}
impl Session {
    fn accepts(&self, zone: Zone) -> bool {
        match zone {
            Zone::Full | Zone::Compact => self.library_ok,
            Zone::Document => self.document_ok,
        }
    }
}
struct Pending {
    zone: Zone,
    paths: Vec<PathBuf>,
    epoch: u64,
}
#[derive(Clone, Copy)]
struct Registration {
    hwnd: Handle,
    object: *mut Target,
}

thread_local! {
    static POLICY: Cell<Policy> = const { Cell::new(Policy { hwnd:0, all: Area{left:0,top:0,right:0,bottom:0}, full:false,compact:None,document:false }) };
    static EPOCH: Cell<u64> = const { Cell::new(1) };
    static SERIAL: Cell<u64> = const { Cell::new(1) };
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
    static CUE: Cell<Cue> = const { Cell::new(Cue::Idle) };
    static OLE: Cell<bool> = const { Cell::new(false) };
    static REG: Cell<Option<Registration>> = const { Cell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static FAILED: Cell<bool> = const { Cell::new(false) };
}
static LIVE: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn cue() -> Cue {
    CUE.get()
}
fn post(hwnd: Handle) -> bool {
    hwnd != 0 && unsafe { PostMessageW(hwnd, WAKE, 0, 0) != 0 }
}
fn set_cue(hwnd: Handle, next: Cue) {
    if CUE.replace(next) != next {
        let _ = post(hwnd);
    }
}
fn reset_session(hwnd: Handle) -> bool {
    SERIAL.set(SERIAL.get().wrapping_add(1));
    let had_session = SESSION.with(|slot| slot.borrow_mut().take().is_some());
    set_cue(hwnd, Cue::Idle);
    had_session
}
pub(super) fn cancel(hwnd: Handle) -> bool {
    reset_session(hwnd)
}
/// A stray legacy notification cannot duplicate an active OLE gesture.
pub(super) fn owns_gesture(hwnd: Handle) -> bool {
    REG.get().is_some_and(|r| r.hwnd == hwnd)
        && (SESSION.with(|s| s.borrow().is_some()) || PENDING.with(|p| p.borrow().is_some()))
}

/// Calculate geometry from the same layout as paint/hit testing. No COM or file
/// operation occurs here. A changed context invalidates every earlier intent.
fn calculate(hwnd: Handle, app: &App) -> Policy {
    if !OLE.get()
        || FAILED.get()
        || app.data.is_some()
        || app.catalog.is_some()
        || app.preferences.is_some()
        || app.appearance.panel.is_some()
        || app.import.is_some()
        || app.loading.active()
    {
        return Policy::default();
    }
    let full = app.music.as_ref().is_some_and(|p| p.can_hover_drop());
    let compact = if music::quick::can_hover_drop(app) {
        let layout = app_layout(hwnd, app);
        (layout.quick_count(app) != 0).then(|| layout.compact_drop_bounds())
    } else {
        None
    };
    if !full && compact.is_none() {
        return Policy::default();
    }
    let mut client = Rect::default();
    let mut origin = [0i32; 2];
    // SAFETY: both buffers are local; owner checks the current client rectangle.
    if unsafe { GetClientRect(hwnd, &mut client) == 0 || ClientToScreen(hwnd, &mut origin) == 0 }
        || client.r <= client.l
        || client.b <= client.t
    {
        return Policy::default();
    }
    let xy = |x: i32, y: i32, right: i32, bottom: i32| Area {
        left: origin[0].saturating_add(x),
        top: origin[1].saturating_add(y),
        right: origin[0].saturating_add(right),
        bottom: origin[1].saturating_add(bottom),
    };
    let compact = compact.map(|[x, y, r, b]| xy(x, y, r, b));
    Policy {
        hwnd,
        all: xy(client.l, client.t, client.r, client.b),
        full,
        compact,
        document: compact.is_some() && document::can_open_drop(app),
    }
}
fn set_policy(value: Policy) {
    let previous = POLICY.replace(value);
    if previous != value {
        EPOCH.set(EPOCH.get().wrapping_add(1));
        let hwnd = if previous.hwnd != 0 {
            previous.hwnd
        } else {
            value.hwnd
        };
        reset_session(hwnd);
        PENDING.with(|slot| {
            slot.borrow_mut().take();
        });
        if previous.active() != value.active() {
            let _ = post(hwnd);
        }
    }
}
pub(super) fn observe(hwnd: Handle, app: &App) {
    set_policy(calculate(hwnd, app));
}

/// Only profile-neutral, local path metadata may be queried for directories;
/// an extension match requires no filesystem access. The worker still checks
/// the actual file contents and paths only after the user releases the drop.
fn local_directory(path: &Path) -> bool {
    let name = path.to_string_lossy();
    let drive = name.strip_prefix(r"\\?\").unwrap_or(&name);
    let Some(root) = drive.get(..3) else {
        return false;
    };
    if !matches!(unsafe { GetDriveTypeW(wide(root).as_ptr()) }, 2 | 3 | 5 | 6) {
        return false;
    }
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}
fn classify(paths: Option<Vec<PathBuf>>, epoch: u64) -> Session {
    let library_ok = paths.as_ref().is_some_and(|p| {
        !p.is_empty()
            && p.iter()
                .all(|path| music::supported_file(path) || local_directory(path))
    });
    let document_ok = paths
        .as_ref()
        .is_some_and(|p| p.len() == 1 && music::supported_file(&p[0]));
    Session {
        paths,
        library_ok,
        document_ok,
        epoch,
    }
}
fn read_names(data: *mut Data) -> Option<Vec<PathBuf>> {
    if data.is_null() {
        return None;
    }
    let fmt = Format {
        format: CF_HDROP,
        device: std::ptr::null_mut(),
        aspect: 1,
        index: -1,
        tymed: TYMED_HGLOBAL,
    };
    let mut medium = Medium {
        tymed: 0,
        handle: 0,
        release: std::ptr::null_mut(),
    };
    // SAFETY: IDataObject is provided by OLE for this callback. It owns the
    // returned medium; no IDataObject pointer escapes this synchronous call.
    let hr = unsafe { ((*(*data).vtable).get_data)(data, &fmt, &mut medium) };
    if hr < 0 {
        return None;
    }
    struct Owned(Medium);
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: this is the one STGMEDIUM returned by successful GetData.
            unsafe { ReleaseStgMedium(&mut self.0) };
        }
    }
    let medium = Owned(medium);
    if medium.0.tymed != TYMED_HGLOBAL {
        return None;
    }
    // Borrowed parser must not call DragFinish on this source-owned medium.
    document::inspect_drop(medium.0.handle).ok()
}

fn feedback(point: Point, allowed: u32) -> u32 {
    let policy = POLICY.get();
    if policy.hwnd == 0
        || unsafe { IsWindowEnabled(policy.hwnd) == 0 || IsWindowVisible(policy.hwnd) == 0 }
    {
        reset_session(policy.hwnd);
        return 0;
    }
    let zone = policy.zone(point);
    let Some(accepted) = SESSION.with(|slot| {
        slot.borrow().as_ref().map(|s| {
            s.epoch == EPOCH.get() && allowed & COPY != 0 && zone.is_some_and(|z| s.accepts(z))
        })
    }) else {
        set_cue(policy.hwnd, Cue::Idle);
        return 0;
    };
    let cue = match (zone, accepted) {
        (Some(Zone::Full), true) => Cue::FullAccept,
        (Some(Zone::Full), false) => Cue::FullReject,
        (Some(Zone::Compact), true) => Cue::CompactAccept,
        (Some(Zone::Compact), false) => Cue::CompactReject,
        _ => Cue::Idle,
    };
    set_cue(policy.hwnd, cue);
    if accepted { COPY } else { 0 }
}

#[repr(C)]
struct VTable {
    query: unsafe extern "system" fn(*mut Target, *const Guid, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut Target) -> u32,
    release: unsafe extern "system" fn(*mut Target) -> u32,
    enter: unsafe extern "system" fn(*mut Target, *mut Data, u32, Point, *mut u32) -> i32,
    over: unsafe extern "system" fn(*mut Target, u32, Point, *mut u32) -> i32,
    leave: unsafe extern "system" fn(*mut Target) -> i32,
    drop_data: unsafe extern "system" fn(*mut Target, *mut Data, u32, Point, *mut u32) -> i32,
}
#[repr(C)]
struct Target {
    vtable: *const VTable,
    refs: AtomicU32,
}
static VTABLE: VTable = VTable {
    query,
    add_ref,
    release,
    enter,
    over,
    leave,
    drop_data,
};
unsafe extern "system" fn query(this: *mut Target, iid: *const Guid, out: *mut *mut c_void) -> i32 {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    unsafe {
        *out = std::ptr::null_mut();
    }
    if unsafe { *iid == UNKNOWN || *iid == TARGET } {
        unsafe {
            add_ref(this);
            *out = this.cast();
        }
        S_OK
    } else {
        E_NOINTERFACE
    }
}
unsafe extern "system" fn add_ref(this: *mut Target) -> u32 {
    // SAFETY: COM calls IUnknown only with a live interface pointer.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "system" fn release(this: *mut Target) -> u32 {
    let remaining = unsafe { (*this).refs.fetch_sub(1, Ordering::Release) - 1 };
    if remaining == 0 {
        fence(Ordering::Acquire);
        LIVE.fetch_sub(1, Ordering::Relaxed);
        // SAFETY: COM reference count reached zero exactly once.
        unsafe {
            drop(Box::from_raw(this));
        }
    }
    remaining
}
unsafe extern "system" fn enter(
    _: *mut Target,
    data: *mut Data,
    _: u32,
    point: Point,
    effect: *mut u32,
) -> i32 {
    if effect.is_null() {
        return E_POINTER;
    }
    let allowed = unsafe { *effect };
    let p = POLICY.get();
    reset_session(p.hwnd);
    if p.hwnd == 0 || unsafe { IsWindowEnabled(p.hwnd) == 0 || IsWindowVisible(p.hwnd) == 0 } {
        unsafe {
            *effect = 0;
        }
        return S_OK;
    }
    let epoch = EPOCH.get();
    let serial = SERIAL.get();
    let session = classify(read_names(data), epoch);
    // A delayed source may pump messages. Never resurrect a cancelled or
    // obsolete gesture after the window context changed under GetData.
    if serial == SERIAL.get() && epoch == EPOCH.get() {
        SESSION.with(|slot| {
            slot.replace(Some(session));
        });
        unsafe {
            *effect = feedback(point, allowed);
        }
    } else {
        unsafe {
            *effect = 0;
        }
    }
    S_OK
}
unsafe extern "system" fn over(_: *mut Target, _: u32, point: Point, effect: *mut u32) -> i32 {
    if effect.is_null() {
        return E_POINTER;
    }
    unsafe {
        *effect = feedback(point, *effect);
    }
    S_OK
}
unsafe extern "system" fn leave(_: *mut Target) -> i32 {
    reset_session(POLICY.get().hwnd);
    S_OK
}
unsafe extern "system" fn drop_data(
    _: *mut Target,
    data: *mut Data,
    _: u32,
    point: Point,
    effect: *mut u32,
) -> i32 {
    if effect.is_null() {
        return E_POINTER;
    }
    let allowed = unsafe { *effect };
    unsafe {
        *effect = 0;
    }
    let policy = POLICY.get();
    let epoch = EPOCH.get();
    let session = SESSION.with(|slot| slot.borrow_mut().take());
    reset_session(policy.hwnd);
    let serial = SERIAL.get();
    let (Some(session), Some(zone)) = (session, policy.zone(point)) else {
        return S_OK;
    };
    if epoch != session.epoch
        || allowed & COPY == 0
        || !session.accepts(zone)
        || unsafe { IsWindowEnabled(policy.hwnd) == 0 || IsWindowVisible(policy.hwnd) == 0 }
    {
        return S_OK;
    }
    let Some(paths) = read_names(data) else {
        return S_OK;
    };
    if serial != SERIAL.get() || epoch != EPOCH.get() || session.paths.as_ref() != Some(&paths) {
        return S_OK;
    }
    let admitted = PENDING.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_some() {
            return false;
        }
        *slot = Some(Pending { zone, paths, epoch });
        true
    });
    if admitted && post(policy.hwnd) {
        // COPY is acceptance for processing, never a claim of committed data.
        unsafe {
            *effect = COPY;
        }
    } else if admitted {
        PENDING.with(|slot| {
            slot.borrow_mut().take();
        });
    }
    S_OK
}

pub(super) fn dispatch(hwnd: Handle, app: &mut App) {
    let pending = PENDING.with(|slot| slot.borrow_mut().take());
    if let Some(p) = pending
        && p.epoch == EPOCH.get()
        && calculate(hwnd, app) == POLICY.get()
    {
        match p.zone {
            Zone::Full => music::drop_paths(hwnd, app, p.paths),
            Zone::Compact => music::quick::drop_paths(hwnd, app, p.paths),
            Zone::Document => {
                if let Some(path) = p.paths.into_iter().next() {
                    document::drop_selected(hwnd, app, path);
                }
            }
        }
    }
    invalidate(hwnd);
}

fn create_target() -> *mut Target {
    LIVE.fetch_add(1, Ordering::Relaxed);
    Box::into_raw(Box::new(Target {
        vtable: &VTABLE,
        refs: AtomicU32::new(1),
    }))
}
fn revoke() {
    let Some(reg) = REG.get() else {
        return;
    };
    if BUSY.replace(true) {
        return;
    }
    let hr = unsafe { RevokeDragDrop(reg.hwnd) };
    BUSY.set(false);
    if hr >= 0 || hr == NOT_REGISTERED {
        REG.set(None);
        // Restore the legacy shell path only after OLE released its reference.
        if unsafe { IsWindow(reg.hwnd) != 0 } {
            document::accept_legacy(reg.hwnd, true);
        }
        unsafe {
            release(reg.object);
        }
    } else {
        // Refuse additional registration; keep our own reference until OLE
        // uninitializes. Never force-close a handle or free an OLE-owned ref.
        FAILED.set(true);
    }
}
/// Run only at the outer UI message-loop boundary, not inside an App or UIA
/// callback. Registration owns one ref and the system owns its own AddRef.
pub(super) fn sync_registration() {
    if !OLE.get() || BUSY.get() || FAILED.get() {
        return;
    }
    let p = POLICY.get();
    // A nested message loop may have received WAKE while App was borrowed.
    // The outer owner retries the one pending delivery, never a COM callback.
    if PENDING.with(|slot| slot.borrow().is_some()) {
        let _ = post(p.hwnd);
    }
    if let Some(reg) = REG.get() {
        if !p.active() || reg.hwnd != p.hwnd {
            revoke();
        }
        return;
    }
    if p.active() && !FAILED.get() {
        BUSY.set(true);
        let object = create_target();
        let hr = unsafe { RegisterDragDrop(p.hwnd, object) };
        BUSY.set(false);
        if hr >= 0 {
            REG.set(Some(Registration {
                hwnd: p.hwnd,
                object,
            }));
            // Exactly one path for Explorer drops while the target is live.
            if unsafe { IsWindow(p.hwnd) != 0 } {
                document::accept_legacy(p.hwnd, false);
            }
            if POLICY.get() != p || unsafe { IsWindow(p.hwnd) == 0 } {
                revoke();
            }
        } else {
            unsafe {
                release(object);
            }
            FAILED.set(true);
        }
    }
}
pub(super) fn deactivate() {
    set_policy(Policy::default());
    revoke();
}
pub(super) fn owner_destroyed(hwnd: Handle) {
    if POLICY.get().hwnd == hwnd {
        set_policy(Policy::default());
    }
    // Ordinary destruction comes from DefWindowProc outside App. If an
    // unusual nested callback destroys the window while App is borrowed,
    // defer COM revoke to the outer owner instead of re-entering App/UIA.
    let outside_app = APP.with(|slot| slot.try_borrow().is_ok());
    if outside_app && REG.get().is_some_and(|r| r.hwnd == hwnd) {
        revoke();
    }
}
pub(super) struct Apartment;
impl Apartment {
    pub(super) fn enter() -> Option<Self> {
        // CoInitializeEx (the browser) is not a substitute for OleInitialize.
        let hr = unsafe { OleInitialize(std::ptr::null_mut()) };
        if hr < 0 {
            return None;
        }
        OLE.set(true);
        Some(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        set_policy(Policy::default());
        revoke();
        OLE.set(false);
        // No pending App borrow/callback here: the outer message loop ended.
        unsafe {
            OleUninitialize();
        }
        if let Some(reg) = REG.replace(None) {
            unsafe {
                release(reg.object);
            }
        }
    }
}

// Bounded owned-window CI fixture calls the exact registered native vtable
// using a synthetic IDataObject with freshly allocated CF_HDROP media. It is
// not Explorer, a screen-coordinate drag source, or a forced system setting.
#[repr(C)]
struct FixtureData {
    vtable: *const DataVTable,
    id: usize,
}
unsafe extern "system" fn fixture_get(
    data: *mut Data,
    fmt: *const Format,
    medium: *mut Medium,
) -> i32 {
    if fmt.is_null() || medium.is_null() || unsafe { (*fmt).format != CF_HDROP } {
        return E_FAIL;
    }
    let id = unsafe { (*data.cast::<FixtureData>()).id };
    let Some(handle) = document::local_drop(id) else {
        return E_FAIL;
    };
    unsafe {
        *medium = Medium {
            tymed: TYMED_HGLOBAL,
            handle,
            release: std::ptr::null_mut(),
        };
    }
    S_OK
}
static FIXTURE_VTABLE: DataVTable = DataVTable {
    query: 0,
    add_ref: 0,
    release: 0,
    get_data: fixture_get,
};
pub(super) fn ci(hwnd: Handle, command: usize, zone: isize) -> isize {
    if command == 6 {
        return cue() as isize;
    }
    if command == 7 {
        return LIVE.load(Ordering::Relaxed) as isize;
    }
    if command == 8 {
        return isize::from(REG.get().is_some());
    }
    if command == 9 {
        return isize::from(unsafe { GetWindowLongPtrW(hwnd, -20) } & 0x10 != 0);
    }
    if command == 11 {
        return isize::from(PENDING.with(|slot| slot.borrow().is_some()));
    }
    // Preserve the existing CI fixture oracle. Only a bounded fixture ID and
    // zone cross the process boundary; the child still creates its own medium.
    if !(0..=0x0804).contains(&zone) {
        return -1;
    }
    let fixture = (zone >> 8) as usize;
    let zone = zone & 0xff;
    if fixture != 0 && !(1..=8).contains(&fixture) {
        return -1;
    }
    let Some(reg) = REG.get().filter(|r| r.hwnd == hwnd) else {
        return -1;
    };
    let p = POLICY.get();
    let point = match zone {
        1 if p.full => p.all.center(),
        2 => match p.compact {
            Some(area) => area.center(),
            None => return -1,
        },
        3 => Point {
            x: p.all.left + 4,
            y: p.all.top + 4,
        },
        4 => Point {
            x: p.all.left - 10,
            y: p.all.top - 10,
        },
        _ => return -1,
    };
    let mut effect = COPY;
    let mut data = FixtureData {
        vtable: &FIXTURE_VTABLE,
        id: if fixture != 0 {
            fixture
        } else if command == 2 {
            9
        } else if command == 10 {
            6
        } else if zone == 2 {
            10
        } else {
            1
        },
    };
    let raw = (&raw mut data).cast::<Data>();
    // Own a reference for the full callback even if a reentrant close revokes.
    unsafe {
        add_ref(reg.object);
    }
    let result = unsafe {
        let vtable = &*(*reg.object).vtable;
        match command {
            1 | 2 | 10 => (vtable.enter)(reg.object, raw, 0, point, &mut effect),
            3 => {
                effect = 0;
                (vtable.leave)(reg.object)
            }
            4 => (vtable.drop_data)(reg.object, raw, 0, point, &mut effect),
            5 => (vtable.over)(reg.object, 0, point, &mut effect),
            _ => E_FAIL,
        }
    };
    unsafe {
        release(reg.object);
    }
    if result < 0 { -1 } else { effect as isize }
}
