//! Ordinary Windows input adapter for an explicitly selected target.
//! No process memory, hooks, forced focus, alternate injection or bypass.
//! SendInput is system-wide: Windows offers no atomic foreground-check +
//! delivery. We check before and after Down; only owned Up can clean up
//! after focus loss. Real server compatibility is not proven by ABI tests.

use super::{Edge, InputBackend, PhysicalKey, slot};
use std::{ffi::c_void, ptr::NonNull, rc::Rc};

pub mod game_writer;

type Handle = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Keyboard {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Mouse {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
union InputData {
    keyboard: Keyboard,
    mouse: Mouse,
}

#[repr(C)]
struct Input {
    kind: u32,
    data: InputData,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> Handle;
    fn EnumWindows(callback: extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
    fn IsWindowVisible(window: Handle) -> i32;
    fn GetWindowTextW(window: Handle, text: *mut u16, capacity: i32) -> i32;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn GetKeyboardLayout(thread: u32) -> Handle;
    fn MapVirtualKeyExW(code: u32, kind: u32, layout: Handle) -> u32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn SendInput(count: u32, input: *const Input, size: i32) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentProcess() -> Handle;
    fn DuplicateHandle(
        source_process: Handle,
        source: Handle,
        target_process: Handle,
        target: *mut Handle,
        access: u32,
        inherit: i32,
        options: u32,
    ) -> i32;
    fn GetProcessId(process: Handle) -> u32;
    fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
}

struct Process(NonNull<c_void>);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: exactly one owned handle from OpenProcess or an adopted
        // DuplicateHandle result.
        unsafe { CloseHandle(self.0.as_ptr()) };
    }
}

fn identity(window: Handle) -> Option<(u32, u32)> {
    let mut pid = 0;
    // SAFETY: caller-provided HWND is only a lookup token; no dereference.
    let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (thread != 0 && pid != 0).then_some((thread, pid))
}

/// The picker only returns titled, visible game-like windows. A title is
/// a hint, not authentication of a server or permission to automate it.
/// Keep the exact HWND/TID/PID selected by the user; never choose a target
/// by process name at Start or activate a different window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    hwnd: isize,
    thread: u32,
    pid: u32,
    title: String,
}

impl Selection {
    pub fn label(&self) -> String {
        format!("{} · PID {}", self.title, self.pid)
    }

    pub fn same_window(&self, other: &Self) -> bool {
        (self.hwnd, self.thread, self.pid) == (other.hwnd, other.thread, other.pid)
    }

    /// Recheck the exact selected HWND/TID/PID, without activating the
    /// window or opening a process. Never replace it with a different row.
    pub fn refresh(&self) -> Option<Self> {
        selection_at(self.hwnd as Handle).filter(|next| self.same_window(next))
    }
}

fn game_title(title: &str) -> bool {
    let title = title.to_lowercase();
    ["majestic", "grand theft auto", "gta v", "alt:v", "altv"]
        .iter()
        .any(|part| title.contains(part))
}

fn selection_at(hwnd: Handle) -> Option<Selection> {
    let (thread, pid) = identity(hwnd)?;
    // SAFETY: only top-level visibility and bounded caption queries.
    if unsafe { IsWindowVisible(hwnd) == 0 || GetCurrentProcessId() == pid } {
        return None;
    }
    let mut text = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) };
    if n <= 0 || n as usize >= text.len() - 1 {
        return None;
    }
    let title = String::from_utf16_lossy(&text[..n as usize]);
    if !game_title(&title) || identity(hwnd) != Some((thread, pid)) {
        return None;
    }
    Some(Selection {
        hwnd: hwnd as isize,
        thread,
        pid,
        title,
    })
}

pub fn selectable_windows() -> Result<Vec<Selection>, String> {
    extern "system" fn visit(hwnd: Handle, data: isize) -> i32 {
        // SAFETY: synchronous EnumWindows; data points to the unique Vec.
        let rows = unsafe { &mut *(data as *mut Vec<Selection>) };
        if rows.len() >= 64 {
            return 0;
        }
        if let Some(selection) = selection_at(hwnd) {
            rows.push(selection);
        }
        1
    }
    let mut rows: Vec<Selection> = Vec::with_capacity(16);
    // SAFETY: callback and local pointer remain valid for the call.
    let ok = unsafe { EnumWindows(visit, (&mut rows as *mut Vec<Selection>) as isize) };
    if ok == 0 && rows.len() != 64 {
        return Err("Не удалось перечислить игровые окна.".into());
    }
    rows.sort_by(|a, b| {
        a.title
            .cmp(&b.title)
            .then(a.pid.cmp(&b.pid))
            .then(a.hwnd.cmp(&b.hwnd))
    });
    Ok(rows)
}

#[derive(Clone)]
pub struct WindowInput {
    window: NonNull<c_void>,
    process: Rc<Process>,
    pid: u32,
    thread: u32,
    delivered_qpc: Option<u64>,
}

#[derive(Clone, Copy)]
pub(super) struct TargetToken {
    pub hwnd: u64,
    pub pid: u32,
    pub thread: u32,
}

/// One duplicated kernel capability and its immutable window identity.
/// This contains no Rc or borrowed handle. The integer is a Windows handle,
/// never a pointer to thread-local Rust memory; ownership may move threads.
/// No public raw-token constructor can retarget it or substitute a PID.
pub(crate) struct RetainedTarget {
    process: usize,
    token: TargetToken,
}

impl Drop for RetainedTarget {
    fn drop(&mut self) {
        if self.process != 0 {
            // SAFETY: one owned DuplicateHandle result, not yet adopted.
            unsafe { CloseHandle(self.process as Handle) };
        }
    }
}

impl RetainedTarget {
    pub(crate) fn matches(&self, target: &WindowInput) -> bool {
        let expected = target.token();
        self.process != 0
            && self.token.hwnd == expected.hwnd
            && self.token.pid == expected.pid
            && self.token.thread == expected.thread
            && target.target_exists()
            // SAFETY: an owned duplicate with identity-query/wait rights.
            && unsafe {
                GetProcessId(self.process as Handle) == expected.pid
                    && WaitForSingleObject(self.process as Handle, 0) == 258
            }
    }

    pub(crate) fn into_window(mut self) -> Result<WindowInput, String> {
        let raw = std::mem::replace(&mut self.process, 0);
        let process = Rc::new(Process(
            NonNull::new(raw as Handle).ok_or("Нет удержанного процесса наблюдения.")?,
        ));
        let result = WindowInput {
            window: NonNull::new(self.token.hwnd as Handle).ok_or("Нет окна наблюдения.")?,
            process,
            pid: self.token.pid,
            thread: self.token.thread,
            delivered_qpc: None,
        };
        // The Rc is created on the receiving thread. Every failure after
        // adoption drops this one owner; RetainedTarget can no longer close
        // the same handle. A dead or replaced target never reaches a hook.
        if unsafe { GetProcessId(result.process.0.as_ptr()) } != result.pid
            || !result.target_exists()
        {
            return Err("Удержанное окно наблюдения изменилось.".into());
        }
        Ok(result)
    }
}

impl WindowInput {
    pub fn window_id(&self) -> isize {
        self.window.as_ptr() as isize
    }

    /// Duplicate this exact retained process for a receiving thread. Never
    /// call OpenProcess again or recover a target from its numeric PID.
    pub(crate) fn duplicate_for_thread(&self) -> Result<RetainedTarget, String> {
        if !self.target_exists() {
            return Err("Удержанное игровое окно недоступно.".into());
        }
        let mut duplicate = std::ptr::null_mut();
        // SAFETY: both pseudo process handles name this process. SAME_ACCESS
        // retains only the original wait/identity rights; the duplicate is
        // non-inheritable and immediately placed under a unique RAII owner.
        if unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                self.process.0.as_ptr(),
                GetCurrentProcess(),
                &mut duplicate,
                0,
                0,
                2,
            )
        } == 0
            || duplicate.is_null()
        {
            return Err("Не удалось удержать процесс для наблюдения.".into());
        }
        let retained = RetainedTarget {
            process: duplicate as usize,
            token: self.token(),
        };
        if !retained.matches(self) {
            return Err("Игровое окно изменилось до начала наблюдения.".into());
        }
        Ok(retained)
    }

    pub(super) fn token(&self) -> TargetToken {
        TargetToken {
            hwnd: self.window.as_ptr() as u64,
            pid: self.pid,
            thread: self.thread,
        }
    }

    pub(super) fn process_handle(&self) -> usize {
        self.process.0.as_ptr() as usize
    }

    /// The process handle was duplicated by the launcher into this helper,
    /// never reopened by PID. It identifies the selected process instance.
    pub(super) fn from_retained(token: TargetToken, process: usize) -> Result<Self, String> {
        // SAFETY: identity query only; never reopen a supplied PID or read
        // the target's memory. Reject wrong-type capabilities before use.
        if unsafe { GetProcessId(process as Handle) } != token.pid {
            return Err("Удержанный процесс не соответствует выбранной цели.".into());
        }
        let process = Rc::new(Process(
            NonNull::new(process as Handle).ok_or("Нет удержанного процесса цели.")?,
        ));
        let result = Self {
            window: NonNull::new(token.hwnd as Handle).ok_or("Нет выбранного окна.")?,
            process,
            pid: token.pid,
            thread: token.thread,
            delivered_qpc: None,
        };
        if !result.target_exists() {
            return Err("Выбранный процесс или окно изменились.".into());
        }
        Ok(result)
    }

    /// Retain the selected process on the worker before lengthy audio
    /// preparation. Foreground is required later, not during arming.
    pub fn selected(selection: &Selection) -> Result<Self, String> {
        let window = NonNull::new(selection.hwnd as Handle).ok_or("Выберите игровое окно.")?;
        if identity(window.as_ptr()) != Some((selection.thread, selection.pid)) {
            return Err("Выбранное окно изменилось. Выберите его снова.".into());
        }
        let result = Self::retain(window, selection.thread, selection.pid)?;
        if !result.target_exists() {
            return Err("Выбранный процесс завершён.".into());
        }
        Ok(result)
    }

    fn retain(window: NonNull<c_void>, thread: u32, pid: u32) -> Result<Self, String> {
        // SAFETY: wait + limited identity query only; no game memory,
        // process modification, debug privilege or elevated access.
        let process = unsafe { OpenProcess(0x0010_1000, 0, pid) };
        let process = Rc::new(Process(
            NonNull::new(process).ok_or("Не удалось проверить процесс игры.")?,
        ));
        Ok(Self {
            window,
            process,
            pid,
            thread,
            delivered_qpc: None,
        })
    }

    pub fn capture(hwnd: isize) -> Result<Self, String> {
        let window = NonNull::new(hwnd as Handle).ok_or("Выберите игровое окно.")?;
        let (thread, pid) = identity(window.as_ptr()).ok_or("Игровое окно недоступно.")?;
        let result = Self::retain(window, thread, pid)?;
        if !result.target_current() {
            return Err("Выбранное окно должно находиться на переднем плане.".into());
        }
        Ok(result)
    }

    pub fn target_exists(&self) -> bool {
        // SAFETY: non-blocking wait on the retained process; never replace
        // a dead target with a newly discovered HWND.
        unsafe {
            WaitForSingleObject(self.process.0.as_ptr(), 0) == 258
                && identity(self.window.as_ptr()) == Some((self.thread, self.pid))
        }
    }

    pub(super) fn send_owned(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        self.delivered_qpc = None;
        let input = packet(key, edge)?;
        if edge == Edge::Down && !self.target_current() {
            return Err("Ввод отменён: изменилось активное игровое окно.".into());
        }
        // SAFETY: only the independent P09 input owner calls this method.
        // Windows acceptance is not proof of delivery to the game.
        let accepted = unsafe { SendInput(1, &input, std::mem::size_of::<Input>() as i32) };
        if accepted != 1 {
            return Err("Windows не приняла клавиатурное событие.".into());
        }
        self.delivered_qpc = pianino_output::loopback::qpc::now();
        Ok(())
    }
    pub(super) fn delivered_qpc(&self) -> Option<u64> {
        self.delivered_qpc
    }
}

fn packet(key: PhysicalKey, edge: Edge) -> Result<Input, String> {
    if slot(key).is_none() {
        return Err("Недопустимый физический код клавиши.".into());
    }
    // KEYEVENTF_SCANCODE | KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP.
    let flags = 0x0008 | u32::from(key.0 & 0xff00 == 0xe000) | (u32::from(edge == Edge::Up) << 1);
    // Initialize the full union including its unused tail before FFI.
    let mut data = InputData {
        mouse: Mouse {
            dx: 0,
            dy: 0,
            data: 0,
            flags: 0,
            time: 0,
            extra: 0,
        },
    };
    data.keyboard = Keyboard {
        vk: 0,
        scan: key.0 & 0xff,
        flags,
        time: 0,
        extra: 0,
    };
    Ok(Input { kind: 1, data })
}

impl InputBackend for WindowInput {
    fn target_current(&self) -> bool {
        // SAFETY: no blocking wait or window activation. The retained
        // process handle cannot silently become a different process.
        self.target_exists() && unsafe { GetForegroundWindow() == self.window.as_ptr() }
    }

    fn already_down(&self, key: PhysicalKey) -> Result<bool, String> {
        if !self.target_current() || slot(key).is_none() {
            return Err("Игровое окно или клавиша недоступны.".into());
        }
        // SAFETY: only the requested physical key is queried, and only
        // while the selected foreground window is current. This detects
        // pre-existing holds, not a physical edge after our synthetic Down.
        let vk = unsafe { MapVirtualKeyExW(u32::from(key.0), 3, GetKeyboardLayout(self.thread)) };
        if vk == 0 || vk > 255 {
            return Err("Не удалось сопоставить физическую клавишу.".into());
        }
        Ok(unsafe { GetAsyncKeyState(vk as i32) } < 0)
    }

    fn send(&mut self, _key: PhysicalKey, _edge: Edge) -> Result<(), String> {
        Err("Ввод P09 требует независимого владельца клавиш.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn picker_title_is_only_a_game_hint() {
        assert!(game_title("Majestic RP"));
        assert!(game_title("Grand Theft Auto V"));
        assert!(game_title("alt:V Multiplayer"));
        assert!(!game_title("Untitled - Notepad"));
        assert!(!game_title(""));
    }

    #[test]
    fn sdk_input_layout_and_scan_flags() {
        let wide = size_of::<usize>() == 8;
        assert_eq!(size_of::<Keyboard>(), if wide { 24 } else { 16 });
        assert_eq!(size_of::<Mouse>(), if wide { 32 } else { 24 });
        assert_eq!(size_of::<Input>(), if wide { 40 } else { 28 });
        assert_eq!(offset_of!(Input, data), if wide { 8 } else { 4 });
        let normal = packet(PhysicalKey(0x12), Edge::Down).unwrap();
        let extended = packet(PhysicalKey(0xe052), Edge::Up).unwrap();
        let left_alt_down = packet(PhysicalKey(0x38), Edge::Down).unwrap();
        let left_alt_up = packet(PhysicalKey(0x38), Edge::Up).unwrap();
        // SAFETY: packet initialized the keyboard union arm.
        unsafe {
            assert_eq!(normal.data.keyboard.scan, 0x12);
            assert_eq!(normal.data.keyboard.flags, 0x8);
            assert_eq!(extended.data.keyboard.scan, 0x52);
            assert_eq!(extended.data.keyboard.flags, 0xb);
            assert_eq!(left_alt_down.data.keyboard.scan, 0x38);
            assert_eq!(left_alt_down.data.keyboard.flags, 0x8);
            assert_eq!(left_alt_up.data.keyboard.flags, 0xa);
        }
        assert!(packet(PhysicalKey(0), Edge::Down).is_err());
        assert!(WindowInput::capture(0).is_err());
    }
}
