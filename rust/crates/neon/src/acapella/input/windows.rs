//! Ordinary Windows input adapter for an explicitly selected target.
//! No process memory, hooks, forced focus, alternate injection or bypass.
//! SendInput is system-wide: Windows offers no atomic foreground-check +
//! delivery. We check before and after Down; only owned Up can clean up
//! after focus loss. Real server compatibility is not proven by ABI tests.

use super::{Edge, InputBackend, PhysicalKey, slot};
use std::{ffi::c_void, ptr::NonNull};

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
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn GetKeyboardLayout(thread: u32) -> Handle;
    fn MapVirtualKeyExW(code: u32, kind: u32, layout: Handle) -> u32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn SendInput(count: u32, input: *const Input, size: i32) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
}

struct Process(NonNull<c_void>);

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: exactly one owned handle from OpenProcess.
        unsafe { CloseHandle(self.0.as_ptr()) };
    }
}

fn identity(window: Handle) -> Option<(u32, u32)> {
    let mut pid = 0;
    // SAFETY: caller-provided HWND is only a lookup token; no dereference.
    let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (thread != 0 && pid != 0).then_some((thread, pid))
}

pub struct WindowInput {
    window: NonNull<c_void>,
    process: Process,
    pid: u32,
    thread: u32,
}

impl WindowInput {
    /// Call on the input owner thread with the HWND explicitly selected by
    /// the user. The original process handle detects exit and PID reuse.
    /// Never activate or change the target window in this adapter.
    pub fn capture(hwnd: isize) -> Result<Self, String> {
        let window = NonNull::new(hwnd as Handle).ok_or("Выберите игровое окно.")?;
        let (thread, pid) = identity(window.as_ptr()).ok_or("Игровое окно недоступно.")?;
        // SAFETY: SYNCHRONIZE only; no game memory or privileged access.
        let process = unsafe { OpenProcess(0x0010_0000, 0, pid) };
        let process = Process(NonNull::new(process).ok_or("Не удалось проверить процесс игры.")?);
        let result = Self {
            window,
            process,
            pid,
            thread,
        };
        if !result.target_current() {
            return Err("Выбранное окно должно находиться на переднем плане.".into());
        }
        Ok(result)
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
        unsafe {
            WaitForSingleObject(self.process.0.as_ptr(), 0) == 258
                && GetForegroundWindow() == self.window.as_ptr()
                && identity(self.window.as_ptr()) == Some((self.thread, self.pid))
        }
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

    fn send(&mut self, key: PhysicalKey, edge: Edge) -> Result<(), String> {
        let input = packet(key, edge)?;
        if edge == Edge::Down && !self.target_current() {
            return Err("Ввод отменён: изменилось активное игровое окно.".into());
        }
        // SAFETY: one correctly sized INPUT. Success means Windows accepted
        // an event, not that the game processed it. No retry or fallback on
        // denied input, including UIPI or a protected game.
        let accepted = unsafe { SendInput(1, &input, std::mem::size_of::<Input>() as i32) };
        if accepted != 1 {
            return Err("Windows не приняла клавиатурное событие.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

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
