//! One local WinMM input. The callback carries a generation number, never a
//! pointer to a window, driver buffer or recording. Only the worker touches
//! the open device. Closing a take never opens the next port automatically.
use std::{
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU8, AtomicUsize, Ordering::*},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

#[repr(C)]
#[derive(Default, Clone, PartialEq, Eq)]
struct Caps {
    manufacturer: u16,
    product: u16,
    version: u32,
    name: [u16; 32],
    support: u32,
}

#[link(name = "winmm")]
unsafe extern "system" {
    fn midiInGetNumDevs() -> u32;
    fn midiInGetDevCapsW(id: usize, caps: *mut Caps, size: u32) -> u32;
    fn midiInMessage(id: usize, msg: u32, a: usize, b: usize) -> u32;
    fn midiInOpen(handle: *mut usize, id: u32, callback: usize, cookie: usize, flags: u32) -> u32;
    fn midiInGetID(handle: usize, id: *mut u32) -> u32;
    fn midiInStart(handle: usize) -> u32;
    fn midiInStop(handle: usize) -> u32;
    fn midiInReset(handle: usize) -> u32;
    fn midiInClose(handle: usize) -> u32;
}

/// The numeric index is valid only for this enumeration. Some virtual
/// drivers have no device interface. Require a new selection after hotplug.
#[derive(Clone, Eq, PartialEq)]
pub struct Port {
    pub id: u32,
    pub name: String,
    caps: Caps,
    interface: Vec<u16>,
}
impl std::fmt::Debug for Port {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Device interface paths can contain serial numbers.
        f.debug_struct("Port")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

fn describe(id: u32) -> Result<Port, String> {
    let mut caps = Caps::default();
    let mut size = 0u32;
    let mut interface = Vec::new();
    // SAFETY: MIDIINCAPSW has 32 UTF-16 code units. DRV_QUERYDEVICEINTERFACE*
    // use the numeric ID, first returning a byte size, then filling our slice.
    unsafe {
        let p = id as usize;
        if midiInGetDevCapsW(p, &mut caps, size_of::<Caps>() as u32) != 0 {
            return Err("Порт MIDI недоступен. Обновите список.".into());
        }
        if midiInMessage(p, 0x80d, (&raw mut size) as usize, 0) == 0
            && (2..=8192).contains(&size)
            && size % 2 == 0
        {
            interface.resize(size as usize / 2, 0u16);
            if midiInMessage(p, 0x80c, interface.as_mut_ptr() as usize, size as usize) != 0 {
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
    })
}

/// Enumerate only in the device picker, never in the mixer.
pub fn ports() -> Result<Vec<Port>, String> {
    // SAFETY: no handles are needed for enumeration.
    let count = unsafe { midiInGetNumDevs() };
    if count > 4096 {
        return Err("Слишком много портов MIDI".into());
    }
    (0..count).map(describe).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Started(Instant),
    /// Driver milliseconds since midiInStart. Preserve order for equal times.
    Data {
        ms: u32,
        bytes: [u8; 3],
    },
}

const RUN: u8 = 0;
const STOP: u8 = 1;
const LOST: u8 = 2;
const OVERFLOW: u8 = 3;
const INVALID: u8 = 4;
const MIM_CLOSE: u32 = 0x3c2;
const MIM_DATA: u32 = 0x3c3;
const MIM_ERROR: u32 = 0x3c5;
const MIM_MOREDATA: u32 = 0x3cc;

struct Route {
    cookie: usize,
    queue: SyncSender<Event>,
    state: Arc<AtomicU8>,
}
impl Route {
    fn receive(&self, cookie: usize, msg: u32, word: u32, ms: u32) {
        if cookie != self.cookie || self.state.load(Acquire) != RUN {
            return;
        }
        let error = match msg {
            MIM_CLOSE => LOST,
            MIM_ERROR => INVALID,
            MIM_DATA | MIM_MOREDATA => {
                let [status, key, value, _] = word.to_le_bytes();
                match status & 0xf0 {
                    0x80 | 0x90 => {}
                    0xb0 if key == 64 => {}
                    _ => return,
                }
                let data = Event::Data {
                    ms,
                    bytes: [status, key, value],
                };
                if key > 127 || value > 127 {
                    INVALID
                } else if self.queue.try_send(data).is_err() {
                    OVERFLOW
                } else {
                    return;
                }
            }
            _ => return,
        };
        let _ = self.state.compare_exchange(RUN, error, AcqRel, Acquire);
    }
}

static OWNER: Mutex<()> = Mutex::new(());
static ROUTE: RwLock<Option<Route>> = RwLock::new(None);
static NEXT: AtomicUsize = AtomicUsize::new(1);

// MIDIINPROC delivers both the packed message and the driver's dwParam2
// timestamp. The only writes to ROUTE are before start and after cancellation.
// Never wait, call WinMM, allocate a buffer, log or touch the UI here.
extern "system" fn callback(_: usize, msg: u32, cookie: usize, data: usize, ms: usize) {
    if let Ok(slot) = ROUTE.try_read()
        && let Some(route) = slot.as_ref()
    {
        route.receive(cookie, msg, data as u32, ms as u32);
    }
}

struct Device(usize);
impl Drop for Device {
    fn drop(&mut self) {
        *ROUTE.write().unwrap_or_else(|e| e.into_inner()) = None;
        // SAFETY: one worker owns this handle. No SysEx buffers are queued.
        // A late callback has no pointer and cannot enter the next generation.
        unsafe {
            midiInStop(self.0);
            midiInReset(self.0);
            midiInClose(self.0);
        }
    }
}
impl Device {
    fn open(port: &Port, route: Route) -> Result<(Self, Instant), String> {
        let mut handle = 0;
        if route.state.load(Acquire) != RUN
            || describe(port.id)? != *port
            || route.state.load(Acquire) != RUN
        {
            return Err("Список устройств изменился. Выберите MIDI-вход снова.".into());
        }
        // SAFETY: callback has the MIDIINPROC ABI. The session cookie is an
        // integer. The output pointer is valid throughout the synchronous call.
        let code = unsafe {
            midiInOpen(
                &mut handle,
                port.id,
                callback as usize,
                route.cookie,
                0x30000 | 0x20, // CALLBACK_FUNCTION | MIDI_IO_STATUS
            )
        };
        if code != 0 {
            return Err(format!("Не удалось открыть MIDI-вход. Код {code}"));
        }
        let device = Self(handle);
        if !device.connected(port) || route.state.load(Acquire) != RUN {
            return Err("MIDI-вход изменился до старта".into());
        }
        *ROUTE.write().unwrap_or_else(|e| e.into_inner()) = Some(route);
        let anchor = Instant::now();
        // SAFETY: open succeeded and device remains exclusively owned.
        let code = unsafe { midiInStart(handle) };
        if code != 0 {
            return Err(format!("Не удалось начать приём MIDI. Код {code}"));
        }
        Ok((device, anchor))
    }
    fn connected(&self, port: &Port) -> bool {
        let mut current = 0;
        // SAFETY: current points to a writable UINT for the owned device.
        (unsafe { midiInGetID(self.0, &mut current) == 0 && current == port.id })
            && describe(port.id).is_ok_and(|p| p == *port)
    }
}

pub struct Input {
    worker: thread::Thread,
    state: Arc<AtomicU8>,
    ready: Receiver<Result<Instant, String>>,
    data: Receiver<Event>,
    started: bool,
}
impl Input {
    pub fn open(port: &Port) -> Result<Self, String> {
        let port = port.clone();
        let state = Arc::new(AtomicU8::new(RUN));
        let (opened, ready) = mpsc::sync_channel(1);
        let (queue, data) = mpsc::sync_channel(2048);
        let signal = state.clone();
        let worker = thread::Builder::new()
            .name("Pianino MIDI input".into())
            .spawn(move || {
                let Ok(_owner) = OWNER.try_lock() else {
                    let _ = opened.try_send(Err("Предыдущий MIDI-вход ещё открыт".into()));
                    return;
                };
                let route = Route {
                    cookie: NEXT.fetch_add(1, Relaxed),
                    queue,
                    state: signal.clone(),
                };
                let (device, anchor) = match Device::open(&port, route) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = opened.try_send(Err(e));
                        return;
                    }
                };
                if opened.try_send(Ok(anchor)).is_err() {
                    return;
                }
                while signal.load(Acquire) == RUN {
                    thread::park_timeout(Duration::from_millis(150));
                    if signal.load(Acquire) == RUN && !device.connected(&port) {
                        let _ = signal.compare_exchange(RUN, LOST, AcqRel, Acquire);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            worker: worker.thread().clone(),
            state,
            ready,
            data,
            started: false,
        })
    }

    /// Drain once per UI tick. A gap is terminal after the intact prefix.
    /// On error release notes, seal the incomplete take and drop this input.
    pub fn poll(&mut self) -> Result<Option<Event>, String> {
        if !self.started {
            match self.ready.try_recv() {
                Ok(Ok(at)) => {
                    self.started = true;
                    return Ok(Some(Event::Started(at)));
                }
                Ok(Err(msg)) => return Err(msg),
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) => return Err("MIDI-вход не запущен".into()),
            }
        }
        match self.data.try_recv() {
            Ok(data) => Ok(Some(data)),
            Err(error) => match self.state.load(Acquire) {
                RUN if error == TryRecvError::Empty => Ok(None),
                OVERFLOW => Err("Переполнение очереди MIDI".into()),
                INVALID => Err("Ошибка сообщения MIDI".into()),
                _ => Err("MIDI-вход отключён".into()),
            },
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        self.state.store(STOP, Release);
        self.worker.unpark();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_preserves_clock_order_and_channel_until_first_gap() {
        let (queue, data) = mpsc::sync_channel(3);
        let state = Arc::new(AtomicU8::new(RUN));
        let route = Route {
            cookie: 7,
            queue,
            state: state.clone(),
        };
        route.receive(6, MIM_DATA, 0x7f4090, 0);
        route.receive(7, MIM_DATA, 0x7f07b1, 0);
        route.receive(7, MIM_DATA, 0x7f4092, 71);
        route.receive(7, MIM_MOREDATA, 0x4040b2, 71);
        route.receive(7, MIM_DATA, 0x004092, 88);
        let send = |ms, bytes| Event::Data { ms, bytes };
        assert_eq!(state.load(Acquire), RUN);
        route.receive(7, MIM_DATA, 0x204082, 89);
        assert_eq!(state.load(Acquire), OVERFLOW);
        assert_eq!(data.try_recv(), Ok(send(71, [0x92, 64, 127])));
        route.receive(7, MIM_DATA, 0x204082, 90);
        assert_eq!(data.try_recv(), Ok(send(71, [0xb2, 64, 64])));
        assert_eq!(data.try_recv(), Ok(send(88, [0x92, 64, 0])));
        assert_eq!(data.try_recv(), Err(TryRecvError::Empty));
    }

    #[test]
    fn detached_port_does_not_resume_on_a_late_packet() {
        let (queue, data) = mpsc::sync_channel(1);
        let state = Arc::new(AtomicU8::new(RUN));
        let route = Route {
            cookie: 12,
            queue,
            state: state.clone(),
        };
        route.receive(12, MIM_CLOSE, 0, 0);
        route.receive(12, MIM_DATA, 0x7f4092, 1);
        assert_eq!(state.load(Acquire), LOST);
        assert_eq!(data.try_recv(), Err(TryRecvError::Empty));
        assert_eq!(size_of::<Caps>(), 76);
    }

    #[test]
    fn anchor_precedes_buffered_messages_and_fault_follows_the_intact_prefix() {
        let (opened, ready) = mpsc::sync_channel(1);
        let (queue, data) = mpsc::sync_channel(2);
        let state = Arc::new(AtomicU8::new(RUN));
        let mut input = Input {
            worker: thread::current(),
            state: state.clone(),
            ready,
            data,
            started: false,
        };
        let route = Route {
            cookie: 1,
            queue,
            state,
        };
        route.receive(1, MIM_DATA, 0x213c82, 27);
        route.receive(1, MIM_ERROR, 0, 29);
        assert_eq!(input.poll(), Ok(None));
        let now = Instant::now();
        opened.try_send(Ok(now)).unwrap();
        assert_eq!(input.poll(), Ok(Some(Event::Started(now))));
        assert_eq!(
            input.poll(),
            Ok(Some(Event::Data {
                ms: 27,
                bytes: [0x82, 60, 33]
            }))
        );
        assert!(input.poll().is_err());
    }
}
