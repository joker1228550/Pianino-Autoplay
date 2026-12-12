//! Shared WASAPI render stream for one dedicated Windows 10/11 worker.
//!
//! The application supplies 44,100 mono PCM16 frames per second. The shared
//! audio engine handles channel mapping and rate conversion. Padding is in
//! client frames, never endpoint frames. No COM callback enters Rust.
//!
//! ABI references: Windows SDK mmdeviceapi.h and audioclient.h.
//! https://learn.microsoft.com/windows/win32/coreaudio/rendering-a-stream
//! https://learn.microsoft.com/windows/win32/coreaudio/audclnt-streamflags-xxx-constants

use super::Sink;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr::{self, NonNull};

type Object = *mut c_void;
type Hr = i32;
type Control = unsafe extern "system" fn(Object) -> Hr;
type QueryFrames = unsafe extern "system" fn(Object, *mut u32) -> Hr;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const ENUM_CLASS: Guid = Guid(
    0xbcde0395,
    0xe52f,
    0x467c,
    [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e],
);
const ENUM_IID: Guid = Guid(
    0xa95664d2,
    0x9614,
    0x4f35,
    [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6],
);
const CLIENT_IID: Guid = Guid(
    0x1cb9ad4c,
    0xdbfa,
    0x4c32,
    [0xb1, 0x78, 0xc2, 0xf5, 0x68, 0xa7, 0x03, 0xb2],
);
const RENDER_IID: Guid = Guid(
    0xf294acfc,
    0x3146,
    0x4483,
    [0xa7, 0xbf, 0xad, 0xdc, 0xa7, 0xc2, 0x60, 0xe2],
);

const CLSCTX_INPROC_SERVER: u32 = 1;
const COINIT_MULTITHREADED: u32 = 0;
const RENDER: i32 = 0;
const MULTIMEDIA: i32 = 1;
const SHARED: i32 = 0;
const AUTO_CONVERT_PCM: u32 = 0x8000_0000;
const SRC_DEFAULT_QUALITY: u32 = 0x0800_0000;
const RATE: u32 = 44_100;
const MAX_FRAMES: u32 = RATE / 4;

// WAVEFORMATEX is byte-packed. Never borrow individual packed fields.
#[repr(C, packed)]
struct Wave {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_second: u32,
    block_align: u16,
    bits: u16,
    extra: u16,
}

const SOURCE: Wave = Wave {
    tag: 1,
    channels: 1,
    rate: RATE,
    bytes_per_second: RATE * 2,
    block_align: 2,
    bits: 16,
    extra: 0,
};

// Each table contains only the prefix through the final method we call.
// Unused slots retain the pointer width and cannot be invoked.
#[repr(C)]
struct Unknown {
    _query_interface: *const c_void,
    _add_ref: *const c_void,
    release: unsafe extern "system" fn(Object) -> u32,
}

#[repr(C)]
struct Enumerator {
    _unknown: Unknown,
    _enumerate: *const c_void,
    default_endpoint: unsafe extern "system" fn(Object, i32, i32, *mut Object) -> Hr,
}

#[repr(C)]
struct Device {
    _unknown: Unknown,
    activate: unsafe extern "system" fn(Object, *const Guid, u32, *const c_void, *mut Object) -> Hr,
    _property_store: *const c_void,
    get_id: unsafe extern "system" fn(Object, *mut *mut u16) -> Hr,
}

#[repr(C)]
struct Client {
    _unknown: Unknown,
    initialize:
        unsafe extern "system" fn(Object, i32, u32, i64, i64, *const Wave, *const Guid) -> Hr,
    buffer_size: QueryFrames,
    _latency: *const c_void,
    padding: QueryFrames,
    _is_format_supported: *const c_void,
    mix_format: unsafe extern "system" fn(Object, *mut *mut Wave) -> Hr,
    periods: unsafe extern "system" fn(Object, *mut i64, *mut i64) -> Hr,
    start: Control,
    stop: Control,
    reset: Control,
    _event: *const c_void,
    service: unsafe extern "system" fn(Object, *const Guid, *mut Object) -> Hr,
}

#[repr(C)]
struct Render {
    _unknown: Unknown,
    buffer: unsafe extern "system" fn(Object, u32, *mut *mut u8) -> Hr,
    release_buffer: unsafe extern "system" fn(Object, u32, u32) -> Hr,
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: Object, flags: u32) -> Hr;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Object,
        context: u32,
        iid: *const Guid,
        result: *mut Object,
    ) -> Hr;
    fn CoTaskMemFree(block: Object);
}

fn check(hr: Hr, operation: &str) -> Result<(), String> {
    if hr >= 0 {
        return Ok(());
    }
    let reason = match hr as u32 {
        0x8007_0490 => "нет устройства вывода по умолчанию",
        0x8889_0004 => "аудиоустройство отключено или изменено",
        0x8889_0008 => "формат звука не поддерживается",
        0x8889_000a => "аудиоустройство занято",
        0x8889_0010 => "служба звука Windows остановлена",
        _ => "ошибка звукового выхода",
    };
    Err(format!("WASAPI · {reason} · {operation} (0x{hr:08X})"))
}

// Raw pointers make the apartment guard and owned references !Send and !Sync.
struct Apartment(PhantomData<*mut ()>);

impl Apartment {
    fn enter() -> Result<Self, String> {
        // SAFETY: null reserved parameter. Both S_OK and S_FALSE require a
        // matching CoUninitialize on this exact thread. Failure owns nothing.
        let hr = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_MULTITHREADED) };
        check(hr, "CoInitializeEx")?;
        Ok(Self(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: never moved across threads. All COM references drop first.
        unsafe { CoUninitialize() };
    }
}

// Own exactly one reference. No AddRef or cloning, even on partial setup.
struct Com<V>(NonNull<c_void>, PhantomData<V>);

impl<V> Com<V> {
    /// The out-parameter must receive an owned COM interface with exactly
    /// vtable prefix V and IUnknown at offset zero, on the current apartment.
    unsafe fn receive(name: &str, call: impl FnOnce(*mut Object) -> Hr) -> Result<Self, String> {
        let mut result = ptr::null_mut();
        check(call(&mut result), name)?;
        let ptr = NonNull::new(result).ok_or_else(|| format!("WASAPI · {name} · NULL"))?;
        Ok(Self(ptr, PhantomData))
    }

    fn raw(&self) -> Object {
        self.0.as_ptr()
    }

    fn table(&self) -> &V {
        // SAFETY: receive guarantees a valid, immutable vtable prefix whose
        // lifetime is at least that of this owning COM reference.
        unsafe { &**self.raw().cast::<*const V>() }
    }
}

impl<V> Drop for Com<V> {
    fn drop(&mut self) {
        // SAFETY: IUnknown is the common prefix. Release once and never read
        // the object afterwards, since it may immediately destroy itself.
        unsafe {
            let table = *self.raw().cast::<*const Unknown>();
            ((*table).release)(self.raw());
        }
    }
}

/// One endpoint, fixed until explicitly reopened by the caller.
pub struct Wasapi {
    // Rust drops fields in declaration order after Drop::drop. Render must
    // be released before Client, then the apartment guard is released last.
    render: Com<Render>,
    client: Com<Client>,
    capacity: usize,
    description: String,
    endpoint_id: String,
    running: bool,
    _apartment: Apartment,
}

impl Wasapi {
    pub fn open() -> Result<Self, String> {
        let apartment = Apartment::enter()?;
        // SAFETY: the SDK class, interface IDs and typed table prefixes are
        // paired below. Every result pointer is fresh and writes one COM
        // reference. All arguments are live until the respective calls return.
        let (client, endpoint_id) = unsafe {
            let enumerator = Com::<Enumerator>::receive("CoCreateInstance", |out| {
                CoCreateInstance(
                    &ENUM_CLASS,
                    ptr::null_mut(),
                    CLSCTX_INPROC_SERVER,
                    &ENUM_IID,
                    out,
                )
            })?;
            let endpoint = Com::<Device>::receive("GetDefaultAudioEndpoint", |out| {
                (enumerator.table().default_endpoint)(enumerator.raw(), RENDER, MULTIMEDIA, out)
            })?;
            // IMMDevice::GetId returns a NUL-terminated UTF-16 string.
            // Keep it private to the local profile, never in the probe log.
            let mut raw = ptr::null_mut();
            check((endpoint.table().get_id)(endpoint.raw(), &mut raw), "GetId")?;
            if raw.is_null() {
                return Err("WASAPI · GetId · NULL".into());
            }
            let mut n = 0;
            while n < 4096 && *raw.add(n) != 0 {
                n += 1;
            }
            let id = String::from_utf16(std::slice::from_raw_parts(raw, n));
            CoTaskMemFree(raw.cast());
            let id = id.map_err(|_| "WASAPI · неверный идентификатор выхода")?;
            if n == 0 || n >= 4096 {
                return Err("WASAPI · неверная длина идентификатора выхода".into());
            }
            let client = Com::<Client>::receive("Activate", |out| {
                (endpoint.table().activate)(
                    endpoint.raw(),
                    &CLIENT_IID,
                    CLSCTX_INPROC_SERVER,
                    ptr::null(),
                    out,
                )
            })?;
            (client, id)
        };

        let v = client.table();
        let this = client.raw();
        let mut mix = ptr::null_mut();
        let (rate, channels, bits) = unsafe {
            // SAFETY: GetMixFormat returns a CoTaskMem-owned WAVEFORMATEX or
            // WAVEFORMATEXTENSIBLE. Read only its packed prefix and free it
            // before any later operation that might fail.
            check((v.mix_format)(this, &mut mix), "GetMixFormat")?;
            if mix.is_null() {
                return Err("WASAPI · GetMixFormat · NULL".into());
            }
            let info = ((*mix).rate, (*mix).channels, (*mix).bits);
            CoTaskMemFree(mix.cast());
            info
        };

        let mut period = 0;
        let mut minimum = 0;
        // SAFETY: both outputs point to full-sized REFERENCE_TIME values.
        unsafe {
            check(
                (v.periods)(this, &mut period, &mut minimum),
                "GetDevicePeriod",
            )?;
        }
        if period <= 0 || rate == 0 || channels == 0 {
            return Err("WASAPI · неверный период или формат устройства".into());
        }
        // REFERENCE_TIME units are 100 ns. Request four engine periods
        // within 40..100 ms. The endpoint controls the actual buffer length.
        let duration = period.saturating_mul(4).clamp(400_000, 1_000_000);
        let mut frames = 0;
        // SAFETY: input is mono PCM16 with valid block alignment and no extra
        // bytes. Periodicity must be zero in shared mode. No session override.
        unsafe {
            check(
                (v.initialize)(
                    this,
                    SHARED,
                    AUTO_CONVERT_PCM | SRC_DEFAULT_QUALITY,
                    duration,
                    0,
                    &SOURCE,
                    ptr::null(),
                ),
                "Initialize",
            )?;
            check((v.buffer_size)(this, &mut frames), "GetBufferSize")?;
        }
        if !(1..=MAX_FRAMES).contains(&frames) {
            return Err(format!("WASAPI · недопустимый размер буфера ({frames})"));
        }
        // SAFETY: the service IID requests IAudioRenderClient from a live,
        // initialized rendering client. The service drops before its owner.
        let render = unsafe {
            Com::<Render>::receive("GetService", |out| (v.service)(this, &RENDER_IID, out))?
        };
        let description = format!(
            "WASAPI · {rate} Гц · {channels} кан. · {bits} бит · буфер {frames} кадров при {RATE} Гц · период {:.2} мс",
            period as f64 / 10_000.0
        );
        Ok(Self {
            render,
            client,
            capacity: frames as usize,
            description,
            endpoint_id,
            running: false,
            _apartment: apartment,
        })
    }

    /// Stable endpoint and negotiated stream parameters for local profile matching.
    pub fn profile_key(&self) -> (String, u32) {
        (
            format!("{} | {}", self.endpoint_id, self.description),
            self.capacity as u32,
        )
    }

    pub fn description(&self) -> String {
        self.description.clone()
    }
}

impl Sink for Wasapi {
    fn capacity(&self) -> usize {
        self.capacity
    }

    fn padding(&self) -> Result<usize, String> {
        let mut frames = 0;
        // SAFETY: initialized client and valid UINT32 out-parameter.
        unsafe {
            check(
                (self.client.table().padding)(self.client.raw(), &mut frames),
                "GetCurrentPadding",
            )?;
        }
        if frames as usize > self.capacity {
            return Err("WASAPI · очередь превышает ёмкость буфера".into());
        }
        Ok(frames as usize)
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        if pcm.is_empty() {
            return Ok(());
        }
        if pcm.len() > self.capacity - self.padding()? {
            return Err("WASAPI · недостаточно места в буфере".into());
        }
        let frames = pcm.len() as u32;
        let mut dst = ptr::null_mut();
        let v = self.render.table();
        let this = self.render.raw();
        // SAFETY: the sole producer runs on this thread. The queue can
        // only drain between padding and GetBuffer. Successful acquisition
        // grants exclusive access to frames * 2 bytes until ReleaseBuffer.
        // The input slice is separate Rust memory, and a byte copy does not
        // require endpoint alignment. No fallible work or user code occurs
        // between acquisition and the corresponding release.
        unsafe {
            check((v.buffer)(this, frames, &mut dst), "GetBuffer")?;
            if dst.is_null() {
                (v.release_buffer)(this, 0, 0);
                return Err("WASAPI · GetBuffer · NULL".into());
            }
            ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), dst, std::mem::size_of_val(pcm));
            check((v.release_buffer)(this, frames, 0), "ReleaseBuffer")
        }
    }

    fn start(&mut self) -> Result<(), String> {
        if !self.running {
            // SAFETY: the initialized client remains on its owning thread.
            unsafe { check((self.client.table().start)(self.client.raw()), "Start")? };
            self.running = true;
        }
        Ok(())
    }

    fn pause(&mut self) -> Result<(), String> {
        if self.running {
            // SAFETY: Stop suspends the stream clock and retains queued PCM.
            unsafe { check((self.client.table().stop)(self.client.raw()), "Stop")? };
            self.running = false;
        }
        Ok(())
    }

    fn reset(&mut self) -> Result<(), String> {
        self.pause()?;
        // SAFETY: client is stopped with no outstanding packet. Reset flushes
        // this stream only and cannot affect any other application's stream.
        unsafe { check((self.client.table().reset)(self.client.raw()), "Reset") }
    }
}

impl Drop for Wasapi {
    fn drop(&mut self) {
        // Best effort on a disconnected device. Drop never tries another output.
        // SAFETY: service and client are both still valid owned COM references.
        unsafe {
            let v = self.client.table();
            (v.stop)(self.client.raw());
            (v.reset)(self.client.raw());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn wasapi_sdk_layout() {
        let slot = size_of::<Object>();
        assert_eq!(size_of::<Wave>(), 18);
        assert_eq!(size_of::<Guid>(), 16);
        assert_eq!(offset_of!(Enumerator, default_endpoint), slot * 4);
        assert_eq!(offset_of!(Device, activate), slot * 3);
        assert_eq!(offset_of!(Device, get_id), slot * 5);
        assert_eq!(offset_of!(Client, initialize), slot * 3);
        assert_eq!(offset_of!(Client, padding), slot * 6);
        assert_eq!(offset_of!(Client, mix_format), slot * 8);
        assert_eq!(offset_of!(Client, periods), slot * 9);
        assert_eq!(offset_of!(Client, start), slot * 10);
        assert_eq!(offset_of!(Client, reset), slot * 12);
        assert_eq!(offset_of!(Client, service), slot * 14);
        assert_eq!(offset_of!(Render, buffer), slot * 3);
        assert_eq!(offset_of!(Render, release_buffer), slot * 4);
    }

    #[test]
    fn wasapi_endpoint_probe() {
        std::thread::spawn(|| match Wasapi::open() {
            Ok(mut stream) => {
                let n = stream.capacity().min(128);
                stream.submit(&[0_i16; 128][..n]).unwrap();
                assert_eq!(stream.padding().unwrap(), n);
                stream.reset().unwrap();
                assert_eq!(stream.padding().unwrap(), 0);
                eprintln!("WASAPI_PROBE=BUFFER_RESET_OK {}", stream.description());
            }
            Err(error) => {
                // A headless runner may have no default output or audio service.
                // Do not hide ABI, format or setup failures as missing hardware.
                assert!(
                    error.contains("0x80070490")
                        || error.contains("0x88890010")
                        || error.contains("0x80070426")
                        || error.contains("0x800706BA"),
                    "{error}"
                );
                eprintln!("WASAPI_PROBE=UNAVAILABLE {error}");
            }
        })
        .join()
        .unwrap();
    }
}
