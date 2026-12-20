//! Explicit cancellable loopback core, shared by native UI and console.
use super::{
    AUTO_CONVERT_PCM, Apartment, Com, Guid, Hr, Object, QueryFrames, RATE, SHARED,
    SRC_DEFAULT_QUALITY, Unknown, Wasapi, Wave, check,
};
use crate::loopback::{Recording, SILENT, Take};
use std::{
    io::{self, IsTerminal},
    ptr,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const LOOPBACK: u32 = 0x0002_0000;
const IID: Guid = Guid(
    0xc8adbd64,
    0xe71e,
    0x48a0,
    [0xa4, 0xde, 0x18, 0x5c, 0x39, 0x5c, 0xd3, 0x17],
);
const FORMAT: Wave = Wave {
    tag: 1,
    channels: 2,
    rate: RATE,
    bytes_per_second: RATE * 4,
    block_align: 4,
    bits: 16,
    extra: 0,
};

type ReadPacket =
    unsafe extern "system" fn(Object, *mut *mut u8, *mut u32, *mut u32, *mut u64, *mut u64) -> Hr;

// Windows SDK Audioclient.h, IAudioCaptureClient.
#[repr(C)]
struct Capture {
    _unknown: Unknown,
    read: ReadPacket,
    release: unsafe extern "system" fn(Object, u32) -> Hr,
    _next: QueryFrames,
}

struct Running<'a> {
    client: &'a Com<super::Client>,
    active: bool,
}
impl Running<'_> {
    fn stop(&mut self) -> Result<(), String> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        // SAFETY: this guard never outlives the worker's client/apartment.
        unsafe {
            check(
                (self.client.table().stop)(self.client.raw()),
                "Stop(loopback)",
            )
        }
    }
}
impl Drop for Running<'_> {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn packet(service: &Com<Capture>, take: &mut Take) -> Result<bool, String> {
    let mut p = ptr::null_mut();
    let (mut n, mut flags, mut pos, mut qpc) = (0, 0, 0, 0);
    let v = service.table();
    let this = service.raw();
    // SAFETY: each out-parameter has the SDK type. BUFFER_EMPTY yields no
    // packet. No fallible return occurs before releasing acquired data.
    let hr = unsafe { (v.read)(this, &mut p, &mut n, &mut flags, &mut pos, &mut qpc) };
    if hr == 0x0889_0001 {
        return Ok(false);
    }
    check(hr, "GetBuffer(capture)")?;
    let silent = flags & SILENT != 0;
    let result = if n == 0 || n > RATE || (!silent && p.is_null()) {
        Err("WASAPI · повреждённый пакет")
    } else {
        let bytes = if silent {
            &[][..]
        } else {
            // SAFETY: the initialized stereo PCM16 stream supplies n frames
            // of four bytes each, owned by WASAPI until ReleaseBuffer.
            unsafe { std::slice::from_raw_parts(p, n as usize * 4) }
        };
        take.push(pos, qpc, n as usize, flags, bytes)
    };
    // SAFETY: pair one successful GetBuffer with one ReleaseBuffer.
    unsafe { check((v.release)(this, n), "ReleaseBuffer(capture)")? };
    result.map(|()| true).map_err(String::from)
}

/// The caller owns an explicit user-confirmed request. CI never opens an
/// audio device, including when this library is linked without cfg(test).
pub fn permitted() -> bool {
    !cfg!(test) && std::env::var_os("CI").is_none() && std::env::var_os("GITHUB_ACTIONS").is_none()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Termination {
    Finished,
    Stopped,
    Cancelled,
    DeviceError,
    NoPackets,
}

pub struct Captured {
    pub recording: Option<Recording>,
    pub termination: Termination,
    pub started_qpc: u64,
    pub ended_qpc: u64,
}

/// All COM objects stay on this worker thread. The capture never falls back
/// to a default device or microphone. Its prepare callback is called only
/// after explicit selection, device initialization and a cancellable countdown.
pub fn record(
    id: &str,
    endpoint: &str,
    seconds: u32,
    control: &crate::loopback::control::Control,
    mut progress: impl FnMut(crate::loopback::control::Progress),
    prepare: impl FnOnce() -> Result<(), String>,
) -> Result<Captured, String> {
    use crate::loopback::{
        control::{Progress, Signal},
        qpc,
    };
    if !permitted() {
        return Err("Настоящий захват звука в автоматическом стенде запрещён.".into());
    }
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || endpoint.is_empty()
        || endpoint.len() > 32767
        || endpoint.chars().any(char::is_control)
    {
        return Err("Некорректный запрос записи.".into());
    }
    let mut take = Take::new(seconds)?;
    if control.signal() != Signal::Continue {
        return Err("Запись отменена до начала.".into());
    }
    let outputs = Wasapi::active_endpoints()?;
    let endpoint_name = &outputs
        .iter()
        .find(|(id, _)| id == endpoint)
        .ok_or("Выбранный выход недоступен. Выберите его заново.")?
        .1;
    if endpoint_name.len() > 1024 {
        return Err("Слишком длинное имя звукового выхода.".into());
    }
    let _apartment = Apartment::enter()?;
    let (client, _) = Wasapi::activate(Some(endpoint))?;
    let v = client.table();
    let this = client.raw();
    let flags = LOOPBACK | AUTO_CONVERT_PCM | SRC_DEFAULT_QUALITY;
    // SAFETY: exact stereo PCM16 shared render loopback; no microphone.
    let service = unsafe {
        check(
            (v.initialize)(this, SHARED, flags, 1_000_000, 0, &FORMAT, ptr::null()),
            "Initialize(loopback)",
        )?;
        Com::<Capture>::receive("GetService(capture)", |out| (v.service)(this, &IID, out))?
    };
    for second in (1..=3).rev() {
        progress(Progress::Countdown(second));
        for _ in 0..20 {
            if control.signal() != Signal::Continue {
                return Err("Запись отменена до начала.".into());
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
    if control.signal() != Signal::Continue {
        return Err("Запись отменена до начала.".into());
    }
    prepare()?;
    if control.signal() != Signal::Continue {
        return Err("Запись отменена до начала.".into());
    }
    let started_qpc = qpc::now().unwrap_or(0);
    // SAFETY: service and client live on the current apartment until stopped.
    unsafe {
        check((v.start)(this), "Start(loopback)")?;
    }
    let mut running = Running {
        client: &client,
        active: true,
    };
    let start = Instant::now();
    let mut last_progress = start;
    let mut termination = Termination::Finished;
    while start.elapsed() < Duration::from_secs(u64::from(seconds)) && !take.full() {
        match control.signal() {
            Signal::Stop => {
                termination = Termination::Stopped;
                break;
            }
            Signal::Cancel => {
                termination = Termination::Cancelled;
                break;
            }
            Signal::Continue => {}
        }
        match packet(&service, &mut take) {
            Ok(true) => {}
            Ok(false) => thread::sleep(Duration::from_millis(3)),
            Err(_) => {
                termination = Termination::DeviceError;
                break;
            }
        }
        if last_progress.elapsed() >= Duration::from_millis(100) {
            progress(Progress::Recording {
                frames: take.frames() as u64,
                packets: take.packets() as u32,
            });
            last_progress = Instant::now();
        }
    }
    // SAFETY: each packet was released before this Stop. COM is not shared.
    if running.stop().is_err() {
        termination = Termination::DeviceError;
    }
    drop(running);
    let ended_qpc = qpc::now().unwrap_or(0);
    drop(service);
    drop(client);
    progress(Progress::Finishing);
    let mut recording = if take.frames() == 0 {
        if termination == Termination::Finished {
            termination = Termination::NoPackets;
        }
        None
    } else {
        Some(take.finish(
            id,
            endpoint,
            matches!(termination, Termination::Stopped | Termination::Cancelled),
            matches!(
                termination,
                Termination::DeviceError | Termination::Cancelled
            ),
        )?)
    };
    if let Some(recording) = recording.as_mut() {
        recording.describe_endpoint(endpoint_name)?;
    }
    Ok(Captured {
        recording,
        termination,
        started_qpc,
        ended_qpc,
    })
}

fn input() -> Result<String, String> {
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line.trim().to_owned())
}

/// Existing local console route retains its own explicit terminal consent.
pub fn interactive(
    id: &str,
    seconds: u32,
    prepare: impl FnOnce() -> Result<(), String>,
) -> Result<Recording, String> {
    use crate::loopback::control::{Control, Progress};
    if !permitted() || !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err("Запись разрешена только в интерактивной локальной консоли.".into());
    }
    let outputs = Wasapi::active_endpoints()?;
    for (i, (_, name)) in outputs.iter().enumerate() {
        eprintln!("{} · {name}", i + 1);
    }
    eprintln!("Выберите номер выхода или Enter для отмены.");
    let index = input()?
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1));
    let (endpoint, label) = index
        .and_then(|i| outputs.get(i))
        .ok_or("Выход не выбран.")?;
    eprintln!("Будет записан общий звук «{label}» до {seconds} с, включая другие приложения.");
    eprintln!(
        "Микрофон напрямую не захватывается. Сохранение локально. Введите RECORD для согласия."
    );
    if input()? != "RECORD" {
        return Err("Запись отменена.".into());
    }
    let control = Arc::new(Control::default());
    let stop = Arc::clone(&control);
    eprintln!("Enter останавливает запись или отменяет отсчёт.");
    thread::spawn(move || {
        let _ = input();
        stop.stop();
    });
    let captured = record(
        id,
        endpoint,
        seconds,
        &control,
        |event| match event {
            Progress::Countdown(n) => eprintln!("{n}…"),
            Progress::Recording { .. } => {}
            Progress::Finishing => eprintln!("Запись остановлена."),
        },
        prepare,
    )?;
    captured
        .recording
        .ok_or_else(|| "Нет звуковых пакетов. WAV не создан.".into())
}

#[repr(C)]
struct Security {
    length: u32,
    descriptor: Object,
    inherit: i32,
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut Object,
        size: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateDirectoryW(path: *const u16, security: *const Security) -> i32;
    fn LocalFree(mem: Object) -> Object;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(
        root: *const u16,
        volume: *mut u16,
        length: u32,
        serial: *mut u32,
        max_component: *mut u32,
        flags: *mut u32,
        fs: *mut u16,
        fs_length: u32,
    ) -> i32;
}

/// Create only a new directory on a fixed ACL-capable drive. The protected
/// DACL grants full access to OWNER RIGHTS and propagates to its files.
pub fn create_private(path: &std::path::Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Component, Prefix};
    let drive = match path.components().next() {
        Some(Component::Prefix(p)) if path.is_absolute() => match p.kind() {
            Prefix::Disk(b) | Prefix::VerbatimDisk(b) => b,
            _ => return Err("Требуется локальный диск.".into()),
        },
        _ => return Err("Требуется абсолютный путь.".into()),
    };
    let root = [u16::from(drive), 58, 92, 0];
    let name: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    if name[..name.len() - 1].contains(&0) {
        return Err("Недопустимый путь.".into());
    }
    let acl: Vec<_> = "D:P(A;OICI;FA;;;OW)\0".encode_utf16().collect();
    let mut flags = 0;
    let mut descriptor = ptr::null_mut();
    // SAFETY: NUL-terminated inputs, live scalar outputs, all unused optional
    // buffers null. The local descriptor is freed after CreateDirectoryW.
    unsafe {
        let ok = GetVolumeInformationW(
            root.as_ptr(),
            ptr::null_mut(),
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut flags,
            ptr::null_mut(),
            0,
        );
        if ok == 0 || flags & 8 == 0 || GetDriveTypeW(root.as_ptr()) != 3 {
            return Err("Выберите локальный диск с поддержкой прав доступа.".into());
        }
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error().to_string());
        }
        let attrs = Security {
            length: std::mem::size_of::<Security>() as u32,
            descriptor,
            inherit: 0,
        };
        let ok = CreateDirectoryW(name.as_ptr(), &attrs);
        let error = io::Error::last_os_error();
        LocalFree(descriptor);
        if ok == 0 {
            return Err(error.to_string());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_abi_and_test_interlock() {
        let slot = std::mem::size_of::<Object>();
        assert_eq!(std::mem::offset_of!(Capture, read), 3 * slot);
        assert_eq!(std::mem::offset_of!(Capture, release), 4 * slot);
        assert_eq!(std::mem::offset_of!(Capture, _next), 5 * slot);
        assert!(interactive("", 1, || panic!()).is_err());
    }
}
