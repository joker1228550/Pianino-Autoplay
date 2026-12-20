//! WinMM short-message adapter. Open and use on one dedicated worker.
//! Interface names are opaque identities, not display names or filesystem paths.
//! Reference: Microsoft Learn, midiOutOpen, midiOutShortMsg, MIDIOUTCAPSW,
//! and Obtaining a Device Interface Name (reviewed 2026-12-20).
use super::{Channels, Message, Session, Sink};
use std::sync::{Mutex, MutexGuard};

#[repr(C)]
#[derive(Default, Clone, PartialEq, Eq)]
struct Caps {
    manufacturer: u16,
    product: u16,
    version: u32,
    name: [u16; 32],
    technology: u16,
    voices: u16,
    notes: u16,
    channel_mask: u16,
    support: u32,
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn midiOutGetNumDevs() -> u32;
    fn midiOutGetDevCapsW(id: usize, caps: *mut Caps, size: u32) -> u32;
    fn midiOutMessage(id: usize, message: u32, first: usize, second: usize) -> u32;
    fn midiOutOpen(handle: *mut usize, id: u32, callback: usize, cookie: usize, flags: u32) -> u32;
    fn midiOutGetID(handle: usize, id: *mut u32) -> u32;
    fn midiOutShortMsg(handle: usize, word: u32) -> u32;
    fn midiOutClose(handle: usize) -> u32;
}

#[derive(Clone, PartialEq, Eq)]
pub struct Port {
    pub id: u32,
    pub name: String,
    caps: Caps,
    interface: Vec<u16>,
    diagnostic: bool,
}
impl std::fmt::Debug for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The opaque interface may contain a hardware serial number.
        f.debug_struct("MidiOutputPort")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("stable_identity", &self.stable_identity())
            .finish_non_exhaustive()
    }
}
impl Port {
    /// Two bounded CI selector fixtures intentionally share a display name.
    /// They are never accepted by open(), including in an ordinary process.
    pub fn diagnostic(index: u8, channels: u16) -> Result<Self, &'static str> {
        if index > 1 || channels == 0 {
            return Err("Недопустимый MIDI fixture");
        }
        Ok(Self {
            id: 0xffff_fe00 + u32::from(index),
            name: "CI MIDI output".into(),
            caps: Caps {
                channel_mask: channels,
                ..Caps::default()
            },
            interface: vec![0xfffe, u16::from(index) + 1],
            diagnostic: true,
        })
    }
    pub fn is_diagnostic(&self) -> bool {
        self.diagnostic
    }
    pub fn stable_identity(&self) -> bool {
        !self.interface.is_empty()
    }
    pub fn available_channels(&self) -> u16 {
        self.caps.channel_mask
    }
}

fn describe(id: u32) -> Result<Port, String> {
    let mut caps = Caps::default();
    let mut bytes = 0u32;
    let mut interface = Vec::new();
    // SAFETY: exact MIDIOUTCAPSW ABI, bounded writable buffers. These two
    // intercepted driver queries take a device ID cast to HMIDIOUT, not an
    // opened device handle. They neither open nor reset a MIDI endpoint.
    unsafe {
        if midiOutGetDevCapsW(id as usize, &mut caps, size_of::<Caps>() as u32) != 0 {
            return Err("MIDI-выход недоступен. Обновите список устройств".into());
        }
        if midiOutMessage(id as usize, 0x80d, (&raw mut bytes) as usize, 0) == 0
            && (2..=8192).contains(&bytes)
            && bytes % 2 == 0
        {
            interface.resize(bytes as usize / 2, 0);
            if midiOutMessage(
                id as usize,
                0x80c,
                interface.as_mut_ptr() as usize,
                bytes as usize,
            ) != 0
            {
                interface.clear();
            } else if let Some(end) = interface.iter().position(|&c| c == 0) {
                interface.truncate(end);
            } else {
                interface.clear();
            }
        }
    }
    let end = caps
        .name
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(caps.name.len());
    Ok(Port {
        id,
        name: String::from_utf16_lossy(&caps.name[..end]),
        caps,
        interface,
        diagnostic: false,
    })
}

/// Refresh only on the picker/worker. A missing identity stays visible but
/// cannot silently become a name-based selection of another physical port.
pub fn ports() -> Result<Vec<Port>, String> {
    // SAFETY: this is a read-only device count with no callbacks.
    let count = unsafe { midiOutGetNumDevs() };
    if count > 4096 {
        return Err("Слишком много портов MIDI-выхода".into());
    }
    (0..count).map(describe).collect()
}

static OWNER: Mutex<()> = Mutex::new(());

/// Creation is private: callers receive an owned Session, never a raw handle.
/// The mutex guard also prevents sending the device to a different thread.
pub struct Device {
    handle: usize,
    port: Port,
    _owner: MutexGuard<'static, ()>,
}
impl Device {
    /// Revalidate during the worker's idle polling as well as before opening.
    pub fn connected(&self) -> bool {
        let mut id = 0;
        // SAFETY: this owner retains the open handle and the UINT is writable.
        (unsafe { midiOutGetID(self.handle, &mut id) == 0 })
            && id == self.port.id
            && describe(id).is_ok_and(|p| p == self.port)
    }
}
impl Sink for Device {
    fn healthy(&self) -> bool {
        self.connected()
    }
    fn short(&mut self, message: Message) -> Result<(), String> {
        let mut id = 0;
        // SAFETY: the session owns this handle; all messages carry a complete
        // validated channel status. No stream or SysEx buffers are queued.
        let result = unsafe {
            if midiOutGetID(self.handle, &mut id) != 0 || id != self.port.id {
                return Err("Соединение с выбранным MIDI-выходом потеряно".into());
            }
            midiOutShortMsg(self.handle, message.packed())
        };
        if result == 0 {
            Ok(())
        } else {
            Err(format!("MIDI-выход не принял сообщение. Код {result}"))
        }
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: Session's Drop has already attempted bounded owned cleanup.
        // A device-wide midiOutReset would also stop foreign channels. There
        // are no long-message buffers requiring an asynchronous close wait.
        unsafe {
            midiOutClose(self.handle);
        }
    }
}

/// Must run on the eventual sending worker, after an explicit endpoint and
/// channel reservation. No MIDI_MAPPER or automatically selected fallback.
pub fn open(
    port: &Port,
    channels: Channels,
    midi_input_active: bool,
) -> Result<Session<Device>, String> {
    if port.is_diagnostic() {
        return Err("Диагностический MIDI-порт не является устройством".into());
    }
    if midi_input_active {
        return Err("Завершите приём MIDI перед открытием MIDI-выхода".into());
    }
    let owner = OWNER
        .try_lock()
        .map_err(|_| "Предыдущий MIDI-выход ещё открыт")?;
    if !port.stable_identity() || describe(port.id)? != *port {
        return Err(
            "Нет подтверждённого идентификатора MIDI-выхода. Выберите устройство снова".into(),
        );
    }
    if channels.mask() & !port.available_channels() != 0 {
        return Err("Выбранные каналы недоступны на MIDI-выходе".into());
    }
    let mut handle = 0;
    // SAFETY: bounded enumerated ID, valid output pointer; CALLBACK_NULL means
    // no driver callback can retain a Rust pointer or access another session.
    let result = unsafe { midiOutOpen(&mut handle, port.id, 0, 0, 0) };
    if result != 0 {
        return Err(format!(
            "Не удалось открыть выбранный MIDI-выход. Код {result}"
        ));
    }
    let device = Device {
        handle,
        port: port.clone(),
        _owner: owner,
    };
    if !device.connected() {
        return Err("MIDI-выход изменился до начала сеанса".into());
    }
    Ok(Session::new(device, channels))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn caps_matches_the_windows_unicode_abi() {
        assert_eq!(size_of::<Caps>(), 84);
        assert_eq!(std::mem::align_of::<Caps>(), 4);
    }
}
