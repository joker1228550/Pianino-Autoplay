//! One local WinMM input. The callback carries a generation number, never a
//! pointer to a window, driver buffer or recording. Only the worker touches
//! the open device. Closing a take never opens the next port automatically.
#[cfg(windows)]
use std::sync::Mutex;
use std::{
    sync::{
        Arc, RwLock,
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

#[cfg(windows)]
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

#[cfg(windows)]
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
#[cfg(windows)]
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

#[cfg(windows)]
static OWNER: Mutex<()> = Mutex::new(());
static ROUTE: RwLock<Option<Route>> = RwLock::new(None);
static NEXT: AtomicUsize = AtomicUsize::new(1);

// MIDIINPROC delivers both the packed message and the driver's dwParam2
// timestamp. The only writes to ROUTE are before start and after cancellation.
// Never wait, call WinMM, allocate a buffer, log or touch the UI here.
#[cfg(windows)]
extern "system" fn callback(_: usize, msg: u32, cookie: usize, data: usize, ms: usize) {
    if let Ok(slot) = ROUTE.try_read()
        && let Some(route) = slot.as_ref()
    {
        route.receive(cookie, msg, data as u32, ms as u32);
    }
}

#[cfg(windows)]
struct Device(usize);
#[cfg(windows)]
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
#[cfg(windows)]
impl Device {
    fn open(port: &Port, route: Route) -> Result<Option<(Self, Instant)>, String> {
        let mut handle = 0;
        if route.state.load(Acquire) != RUN {
            return Ok(None);
        }
        if describe(port.id)? != *port {
            return Err("Список устройств изменился. Выберите MIDI-вход снова.".into());
        }
        if route.state.load(Acquire) != RUN {
            return Ok(None);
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
        if !device.connected(port) {
            return Err("MIDI-вход изменился до старта".into());
        }
        if route.state.load(Acquire) != RUN {
            return Ok(None);
        }
        let state = route.state.clone();
        *ROUTE.write().unwrap_or_else(|e| e.into_inner()) = Some(route);
        if state.load(Acquire) != RUN {
            return Ok(None);
        }
        let anchor = Instant::now();
        // SAFETY: open succeeded and device remains exclusively owned.
        let code = unsafe { midiInStart(handle) };
        if code != 0 {
            return Err(format!("Не удалось начать приём MIDI. Код {code}"));
        }
        Ok(Some((device, anchor)))
    }
    fn connected(&self, port: &Port) -> bool {
        let mut current = 0;
        // SAFETY: current points to a writable UINT for the owned device.
        (unsafe { midiInGetID(self.0, &mut current) == 0 && current == port.id })
            && describe(port.id).is_ok_and(|p| p == *port)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Input(String),
    Panicked,
}
impl Failure {
    pub fn message(&self) -> &str {
        match self {
            Self::Input(message) => message,
            Self::Panicked => "Рабочий поток MIDI-входа завершился с ошибкой",
        }
    }
}

pub struct Input {
    worker: Option<thread::JoinHandle<()>>,
    state: Arc<AtomicU8>,
    ready: Receiver<Result<Instant, String>>,
    data: Receiver<Event>,
    started: bool,
    stopping: bool,
    reported: bool,
}
impl Input {
    #[cfg(windows)]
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
                    Ok(Some(v)) => v,
                    Ok(None) => return,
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
            worker: Some(worker),
            state,
            ready,
            data,
            started: false,
            stopping: false,
            reported: false,
        })
    }

    /// Drain once per UI tick. A gap is terminal after the intact prefix.
    /// A terminal error is delivered once. Cancellation retains the accepted
    /// prefix and the worker; only poll_closed or the post-pump drain joins it.
    pub fn poll(&mut self) -> Result<Option<Event>, Failure> {
        if self.reported {
            return Ok(None);
        }
        if !self.started {
            match self.ready.try_recv() {
                Ok(Ok(at)) => {
                    self.started = true;
                    return Ok(Some(Event::Started(at)));
                }
                Ok(Err(msg)) => return self.fail(msg),
                Err(TryRecvError::Empty) => return Ok(None),
                Err(TryRecvError::Disconnected) if self.stopping => return Ok(None),
                Err(TryRecvError::Disconnected) => {
                    return self.fail("MIDI-вход не запущен".into());
                }
            }
        }
        match self.data.try_recv() {
            Ok(data) => Ok(Some(data)),
            Err(error) => match self.state.load(Acquire) {
                RUN if error == TryRecvError::Empty => Ok(None),
                STOP if self.stopping => Ok(None),
                state => self.fail(state_error(state).into()),
            },
        }
    }

    fn fail(&mut self, message: String) -> Result<Option<Event>, Failure> {
        self.reported = true;
        Err(Failure::Input(message))
    }

    pub fn stopping(&self) -> bool {
        self.stopping
    }

    /// Revoke this route before sealing the recording. The short write lock
    /// waits only for an already running, nonblocking callback. No WinMM call
    /// or device wait holds it. Once it returns the accepted queue is stable,
    /// including a callback that observed RUN immediately before cancellation.
    pub fn stop(&mut self) {
        self.stopping = true;
        let _ = self.state.compare_exchange(RUN, STOP, AcqRel, Acquire);
        {
            let mut slot = ROUTE.write().unwrap_or_else(|e| e.into_inner());
            if slot
                .as_ref()
                .is_some_and(|route| Arc::ptr_eq(&route.state, &self.state))
            {
                *slot = None;
            }
        }
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    pub fn poll_closed(&mut self) -> Option<Result<(), Failure>> {
        if !self
            .worker
            .as_ref()
            .is_some_and(thread::JoinHandle::is_finished)
        {
            return None;
        }
        self.join()
    }

    /// Only the final owner, after the window pump has ended, may wait here.
    pub fn stop_and_join(&mut self) -> Option<Result<(), Failure>> {
        self.stop();
        self.join()
    }

    fn join(&mut self) -> Option<Result<(), Failure>> {
        let worker = self.worker.take()?;
        if worker.join().is_err() {
            self.reported = true;
            return Some(Err(Failure::Panicked));
        }
        let failure = if self.reported {
            None
        } else if let Ok(Err(message)) = self.ready.try_recv() {
            Some(message)
        } else {
            let state = self.state.load(Acquire);
            (!matches!(state, RUN | STOP)).then(|| state_error(state).into())
        };
        self.reported = true;
        Some(failure.map_or(Ok(()), |message| Err(Failure::Input(message))))
    }
}

fn state_error(state: u8) -> &'static str {
    match state {
        OVERFLOW => "Переполнение очереди MIDI",
        INVALID => "Ошибка сообщения MIDI",
        _ => "MIDI-вход отключён",
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        // UI cancellation must not wait on a driver. The Panel retains this
        // owner until completion, and shutdown has an explicit final join.
        self.stop();
    }
}

#[cfg(test)]
pub(crate) struct Fixture {
    route: Route,
    release: Option<SyncSender<FixtureResult>>,
}

#[cfg(test)]
enum FixtureResult {
    Complete,
    Failure(String),
    Panic,
}

#[cfg(test)]
impl Fixture {
    pub(crate) fn data(&self, ms: u32, bytes: [u8; 3]) {
        self.route.receive(
            self.route.cookie,
            MIM_DATA,
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0]),
            ms,
        );
    }

    pub(crate) fn invalid(&self) {
        self.route.receive(self.route.cookie, MIM_ERROR, 0, 0);
    }

    pub(crate) fn finish(&mut self) {
        self.complete(FixtureResult::Complete);
    }

    pub(crate) fn fail(&mut self, message: &str) {
        self.complete(FixtureResult::Failure(message.into()));
    }

    pub(crate) fn panic(&mut self) {
        self.complete(FixtureResult::Panic);
    }

    fn complete(&mut self, result: FixtureResult) {
        self.release.take().unwrap().send(result).unwrap();
    }
}

#[cfg(test)]
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(FixtureResult::Complete);
        }
    }
}

#[cfg(test)]
impl Input {
    /// The actual bounded event queue and retained thread, with no device.
    /// The final barrier lets tests prove that visible Stop is not a join.
    pub(crate) fn fixture(anchor: Option<Instant>) -> (Self, Fixture) {
        let state = Arc::new(AtomicU8::new(RUN));
        let (opened, ready) = mpsc::sync_channel(1);
        let (queue, data) = mpsc::sync_channel(2048);
        let (release, finish) = mpsc::sync_channel(1);
        let (entered, enter) = mpsc::sync_channel(1);
        let worker = thread::spawn(move || {
            if let Some(anchor) = anchor {
                opened.send(Ok(anchor)).unwrap();
            }
            entered.send(()).unwrap();
            match finish.recv().unwrap() {
                FixtureResult::Complete => {}
                FixtureResult::Failure(message) => {
                    opened.send(Err(message)).unwrap();
                }
                FixtureResult::Panic => panic!("injected MIDI worker failure"),
            }
        });
        enter.recv_timeout(Duration::from_secs(2)).unwrap();
        let route = Route {
            cookie: NEXT.fetch_add(1, Relaxed),
            queue,
            state: state.clone(),
        };
        (
            Self {
                worker: Some(worker),
                state,
                ready,
                data,
                started: false,
                stopping: false,
                reported: false,
            },
            Fixture {
                route,
                release: Some(release),
            },
        )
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
            worker: None,
            state: state.clone(),
            ready,
            data,
            started: false,
            stopping: false,
            reported: false,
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

    #[test]
    fn stop_retains_worker_and_drains_only_the_accepted_prefix() {
        let anchor = Instant::now();
        let (mut input, mut source) = Input::fixture(Some(anchor));
        let messages = [
            (10, [0x92, 60, 90]),
            (10, [0xb2, 64, 127]),
            (25, [0x82, 60, 30]),
        ];
        for (ms, bytes) in messages {
            source.data(ms, bytes);
        }
        input.stop();
        assert!(input.stopping());
        assert!(input.worker.is_some());
        assert_eq!(
            input.poll_closed(),
            None,
            "a blocked owner must stay retained"
        );
        source.data(30, [0x92, 67, 100]);
        assert_eq!(input.poll(), Ok(Some(Event::Started(anchor))));
        for (ms, bytes) in messages {
            assert_eq!(input.poll(), Ok(Some(Event::Data { ms, bytes })));
        }
        assert_eq!(input.poll(), Ok(None));
        source.finish();
        assert_eq!(input.stop_and_join(), Some(Ok(())));
        assert_eq!(input.poll_closed(), None);
        assert_eq!(input.stop_and_join(), None);
    }

    #[test]
    fn cancellation_does_not_replace_a_pending_gap_with_normal_stop() {
        let anchor = Instant::now();
        let (mut input, mut source) = Input::fixture(Some(anchor));
        source.data(20, [0x90, 64, 110]);
        source.invalid();
        input.stop();
        assert_eq!(input.state.load(Acquire), INVALID);
        assert_eq!(input.poll(), Ok(Some(Event::Started(anchor))));
        assert_eq!(
            input.poll(),
            Ok(Some(Event::Data {
                ms: 20,
                bytes: [0x90, 64, 110]
            }))
        );
        assert_eq!(
            input.poll(),
            Err(Failure::Input("Ошибка сообщения MIDI".into()))
        );
        assert_eq!(input.poll(), Ok(None), "the same failure is delivered once");
        source.finish();
        assert_eq!(
            input.stop_and_join(),
            Some(Ok(())),
            "already reported errors are not duplicated"
        );
    }

    #[test]
    fn late_open_failure_and_worker_panic_survive_cancellation() {
        let (mut input, mut source) = Input::fixture(None);
        input.stop();
        assert_eq!(input.poll(), Ok(None));
        assert_eq!(input.poll_closed(), None);
        source.fail("Ошибка открытия после отмены");
        assert_eq!(
            input.stop_and_join(),
            Some(Err(Failure::Input("Ошибка открытия после отмены".into())))
        );

        let (mut input, mut source) = Input::fixture(None);
        input.stop();
        source.panic();
        assert_eq!(input.stop_and_join(), Some(Err(Failure::Panicked)));
        assert_eq!(input.poll_closed(), None);
    }

    #[test]
    fn full_queue_preserves_all_events_and_reports_overflow_after_them() {
        let anchor = Instant::now();
        let (mut input, mut source) = Input::fixture(Some(anchor));
        for ms in 0..2048 {
            source.data(ms, [0xb0, 64, (ms % 128) as u8]);
        }
        source.data(2048, [0x90, 67, 100]);
        input.stop();
        assert_eq!(input.poll(), Ok(Some(Event::Started(anchor))));
        for ms in 0..2048 {
            assert_eq!(
                input.poll(),
                Ok(Some(Event::Data {
                    ms,
                    bytes: [0xb0, 64, (ms % 128) as u8]
                }))
            );
        }
        assert_eq!(
            input.poll(),
            Err(Failure::Input("Переполнение очереди MIDI".into()))
        );
        source.finish();
        assert_eq!(input.stop_and_join(), Some(Ok(())));
    }
}
