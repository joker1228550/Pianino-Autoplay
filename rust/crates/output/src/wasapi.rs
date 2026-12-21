//! Shared WASAPI render stream for one dedicated Windows 10/11 worker.
//!
//! The application supplies 44,100 mono PCM16 frames per second. The shared
//! audio engine handles channel mapping and rate conversion. Padding is in
//! client frames, never endpoint frames. No COM callback enters Rust.
//!
//! ABI references: Windows SDK mmdeviceapi.h and audioclient.h.
//! https://learn.microsoft.com/windows/win32/coreaudio/rendering-a-stream
//! https://learn.microsoft.com/windows/win32/coreaudio/audclnt-streamflags-xxx-constants

pub mod capture;
pub mod media;

use super::{DeviceClock, Sink, latency::BufferProfile};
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
const CLOCK_IID: Guid = Guid(
    0xcd63314f,
    0x3fba,
    0x4a1b,
    [0x81, 0x2c, 0xef, 0x96, 0x35, 0x87, 0x28, 0xe7],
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
const DEVICE_STATE_ACTIVE: u32 = 1;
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
    enumerate: unsafe extern "system" fn(Object, i32, u32, *mut Object) -> Hr,
    default_endpoint: unsafe extern "system" fn(Object, i32, i32, *mut Object) -> Hr,
}

#[repr(C)]
struct Collection {
    _unknown: Unknown,
    count: QueryFrames,
    item: unsafe extern "system" fn(Object, u32, *mut Object) -> Hr,
}

#[repr(C)]
struct Clock {
    _unknown: Unknown,
    frequency: unsafe extern "system" fn(Object, *mut u64) -> Hr,
    position: unsafe extern "system" fn(Object, *mut u64, *mut u64) -> Hr,
}

#[repr(C)]
struct Device {
    _unknown: Unknown,
    activate: unsafe extern "system" fn(Object, *const Guid, u32, *const c_void, *mut Object) -> Hr,
    property_store: unsafe extern "system" fn(Object, u32, *mut Object) -> Hr,
    get_id: unsafe extern "system" fn(Object, *mut *mut u16) -> Hr,
}

#[repr(C)]
struct PropertyStore {
    _unknown: Unknown,
    _count: *const c_void,
    _at: *const c_void,
    value: unsafe extern "system" fn(Object, *const PropertyKey, *mut Variant) -> Hr,
}

#[repr(C)]
struct PropertyKey {
    format: Guid,
    id: u32,
}

// PKEY_Device_FriendlyName from functiondiscoverykeys_devpkey.h.
const FRIENDLY_NAME: PropertyKey = PropertyKey {
    format: Guid(
        0xa45c254e,
        0xdf1c,
        0x4efd,
        [0x80, 0x20, 0x67, 0xd1, 0x46, 0xa8, 0x50, 0xe0],
    ),
    id: 14,
};

// PROPVARIANT (PropIdl.h). Its largest data arm holds a count and a
// pointer. Only the VT_LPWSTR arm is inspected, never union padding.
#[repr(C, align(8))]
struct Variant {
    kind: u16,
    _reserved: [u16; 3],
    data: [std::mem::MaybeUninit<*mut u16>; 2],
}

impl Drop for Variant {
    fn drop(&mut self) {
        // SAFETY: initialized as VT_EMPTY and populated only by GetValue.
        unsafe { PropVariantClear(self) };
    }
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
    fn PropVariantClear(value: *mut Variant) -> Hr;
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

fn enumerator() -> Result<Com<Enumerator>, String> {
    // SAFETY: called on the initialized apartment with the matching IID.
    unsafe {
        Com::receive("CoCreateInstance", |out| {
            CoCreateInstance(
                &ENUM_CLASS,
                ptr::null_mut(),
                CLSCTX_INPROC_SERVER,
                &ENUM_IID,
                out,
            )
        })
    }
}

fn device_id(endpoint: &Com<Device>) -> Result<String, String> {
    let mut raw = ptr::null_mut();
    // SAFETY: GetId returns an owned NUL-terminated UTF-16 string. Bound
    // the scan and free the original before checking decoding errors.
    unsafe {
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
        if n == 0 || n >= 4096 {
            return Err("WASAPI · неверная длина идентификатора выхода".into());
        }
        id.map_err(|_| "WASAPI · неверный идентификатор выхода".into())
    }
}

fn friendly_name(device: &Com<Device>) -> Option<String> {
    const STGM_READ: u32 = 0;
    const VT_LPWSTR: u16 = 31;
    // SAFETY: IMMDevice returns one owned, read-only IPropertyStore.
    let store = unsafe {
        Com::<PropertyStore>::receive("OpenPropertyStore", |out| {
            (device.table().property_store)(device.raw(), STGM_READ, out)
        })
        .ok()?
    };
    let mut value = Variant {
        kind: 0,
        _reserved: [0; 3],
        data: [std::mem::MaybeUninit::new(ptr::null_mut()); 2],
    };
    // SAFETY: writable PROPVARIANT with the Windows SDK layout. On a
    // successful VT_LPWSTR read the first slot holds a terminated string
    // owned by value. Copy before its destructor clears the property.
    unsafe {
        let hr = (store.table().value)(store.raw(), &FRIENDLY_NAME, &mut value);
        if hr < 0 || value.kind != VT_LPWSTR {
            return None;
        }
        let p = value.data[0].assume_init();
        if p.is_null() {
            return None;
        }
        for n in 0..4096 {
            if *p.add(n) == 0 {
                return String::from_utf16(std::slice::from_raw_parts(p, n)).ok();
            }
        }
    }
    None
}

fn endpoint_label(name: Option<String>, ordinal: usize) -> String {
    match name {
        Some(s) if !s.trim().is_empty() && !s.chars().any(char::is_control) => s,
        _ => format!("Звуковой выход {ordinal}"),
    }
}

fn visit_outputs(
    source: &Com<Enumerator>,
    mut visit: impl FnMut(Com<Device>, String) -> bool,
) -> Result<(), String> {
    // SAFETY: EnumAudioEndpoints returns an owned IMMDeviceCollection.
    let devices = unsafe {
        Com::<Collection>::receive("EnumAudioEndpoints", |out| {
            (source.table().enumerate)(source.raw(), RENDER, DEVICE_STATE_ACTIVE, out)
        })?
    };
    let mut count = 0;
    let v = devices.table();
    let this = devices.raw();
    // SAFETY: valid UINT out-parameter on a live collection.
    unsafe { check((v.count)(this, &mut count), "GetCount")? };
    for i in 0..count {
        // SAFETY: Item returns one owned IMMDevice at this index.
        let device = unsafe { Com::<Device>::receive("Item", |out| (v.item)(this, i, out))? };
        let id = device_id(&device)?;
        if visit(device, id) {
            break;
        }
    }
    Ok(())
}

/// One endpoint, fixed until explicitly reopened by the caller.
pub struct Wasapi {
    // Rust drops fields in declaration order after Drop::drop. Render must
    // be released before Client, then the apartment guard is released last.
    render: Com<Render>,
    clock: Com<Clock>,
    client: Com<Client>,
    capacity: usize,
    source_channels: usize,
    description: String,
    endpoint_id: String,
    profile: BufferProfile,
    shared_period: i64,
    running: bool,
    _apartment: Apartment,
}

impl Wasapi {
    pub fn open() -> Result<Self, String> {
        Self::open_selected(None, 1, BufferProfile::Stable)
    }

    pub fn open_stereo() -> Result<Self, String> {
        Self::open_stereo_profile(BufferProfile::Stable)
    }

    pub fn open_stereo_profile(profile: BufferProfile) -> Result<Self, String> {
        Self::open_selected(None, 2, profile)
    }

    /// Enumerate on a control worker only. Keep IDs local to device settings.
    pub fn active_endpoint_ids() -> Result<Vec<String>, String> {
        let _apartment = Apartment::enter()?;
        let enumerator = enumerator()?;
        let mut ids = Vec::new();
        visit_outputs(&enumerator, |_, id| {
            ids.push(id);
            false
        })?;
        Ok(ids)
    }

    /// Local UI only. Use the ID for selection, since labels can repeat.
    /// An unreadable property never changes the selected endpoint.
    pub fn active_endpoints() -> Result<Vec<(String, String)>, String> {
        let _apartment = Apartment::enter()?;
        let enumerator = enumerator()?;
        let mut outputs = Vec::new();
        visit_outputs(&enumerator, |device, id| {
            let label = endpoint_label(friendly_name(&device), outputs.len() + 1);
            outputs.push((id, label));
            false
        })?;
        Ok(outputs)
    }

    /// Exact renderer selection. Never reopen on the default if it disappeared.
    pub fn open_endpoint(id: &str) -> Result<Self, String> {
        Self::open_endpoint_channels(id, 1, BufferProfile::Stable)
    }

    pub fn open_endpoint_stereo(id: &str) -> Result<Self, String> {
        Self::open_endpoint_stereo_profile(id, BufferProfile::Stable)
    }

    pub fn open_endpoint_stereo_profile(id: &str, profile: BufferProfile) -> Result<Self, String> {
        Self::open_endpoint_channels(id, 2, profile)
    }

    fn open_endpoint_channels(
        id: &str,
        channels: u16,
        profile: BufferProfile,
    ) -> Result<Self, String> {
        if id.is_empty() || id.contains('\0') || id.encode_utf16().take(4096).count() >= 4096 {
            return Err("WASAPI · неверный идентификатор выхода".into());
        }
        Self::open_selected(Some(id), channels, profile)
    }

    pub fn endpoint_id(&self) -> &str {
        &self.endpoint_id
    }

    fn activate(selected: Option<&str>) -> Result<(Com<Client>, String), String> {
        let enumerator = enumerator()?;
        let (endpoint, id) = if let Some(wanted) = selected {
            let mut found = None;
            visit_outputs(&enumerator, |device, id| {
                if id == wanted {
                    found = Some((device, id));
                    return true;
                }
                false
            })?;
            found.ok_or("WASAPI · выбранный выход недоступен")?
        } else {
            let get = enumerator.table().default_endpoint;
            // SAFETY: the live enumerator returns an owned IMMDevice.
            let device = unsafe {
                Com::<Device>::receive("GetDefaultAudioEndpoint", |out| {
                    get(enumerator.raw(), RENDER, MULTIMEDIA, out)
                })?
            };
            let id = device_id(&device)?;
            (device, id)
        };
        // SAFETY: the endpoint is active and CLIENT_IID requests IAudioClient.
        let client = unsafe {
            Com::<Client>::receive("Activate", |out| {
                (endpoint.table().activate)(
                    endpoint.raw(),
                    &CLIENT_IID,
                    CLSCTX_INPROC_SERVER,
                    ptr::null(),
                    out,
                )
            })?
        };
        Ok((client, id))
    }

    fn open_selected(
        selected: Option<&str>,
        source_channels: u16,
        profile: BufferProfile,
    ) -> Result<Self, String> {
        let apartment = Apartment::enter()?;
        let (client, endpoint_id) = Self::activate(selected)?;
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
        let mut exclusive_minimum = 0;
        // SAFETY: both outputs point to full-sized REFERENCE_TIME values.
        unsafe {
            check(
                (v.periods)(this, &mut period, &mut exclusive_minimum),
                "GetDevicePeriod",
            )?;
        }
        if period <= 0 || rate == 0 || channels == 0 {
            return Err("WASAPI · неверный период или формат устройства".into());
        }
        // GetDevicePeriod reports a shared period and an exclusive minimum.
        // Only the shared period participates in this shared-mode policy.
        let duration = profile
            .shared_duration(period)
            .ok_or("WASAPI · неверный общий период")?;
        let mut frames = 0;
        let source = Wave {
            channels: source_channels,
            bytes_per_second: RATE * 2 * u32::from(source_channels),
            block_align: 2 * source_channels,
            ..SOURCE
        };
        // SAFETY: input is PCM16 with valid channel/block alignment and no extra
        // bytes. Periodicity must be zero in shared mode. No session override.
        unsafe {
            check(
                (v.initialize)(
                    this,
                    SHARED,
                    AUTO_CONVERT_PCM | SRC_DEFAULT_QUALITY,
                    duration,
                    0,
                    &source,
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
        // SAFETY: CLOCK_IID requests IAudioClock on this rendering client.
        let clock = unsafe {
            Com::<Clock>::receive("GetService(clock)", |out| {
                (v.service)(this, &CLOCK_IID, out)
            })?
        };
        let mut description = format!(
            "WASAPI · {rate} Гц · {channels} кан. · {bits} бит · буфер {frames} кадров при {RATE} Гц · период {:.2} мс",
            period as f64 / 10_000.0
        );
        if source_channels == 2 {
            description.push_str(" · источник 2 кан.");
        }
        Ok(Self {
            render,
            clock,
            client,
            capacity: frames as usize,
            source_channels: usize::from(source_channels),
            description,
            endpoint_id,
            profile,
            shared_period: period,
            running: false,
            _apartment: apartment,
        })
    }

    /// Stable endpoint and negotiated stream parameters for local profile matching.
    pub fn profile_key(&self) -> (String, u32) {
        (
            self.profile.identity(&self.endpoint_id, &self.description),
            self.capacity as u32,
        )
    }

    pub fn description(&self) -> String {
        self.description.clone()
    }

    /// Actual initialized stream values, with no endpoint identifier and no
    /// implication that software buffering measures physical latency.
    pub fn buffer_summary(&self) -> String {
        format!(
            "{} · буфер {} кадров / {:.2} мс · период {:.2} мс",
            self.profile.label(),
            self.capacity,
            self.capacity as f64 * 1000.0 / f64::from(RATE),
            self.shared_period as f64 / 10_000.0
        )
    }
}

impl Sink for Wasapi {
    fn channels(&self) -> usize {
        self.source_channels
    }

    fn capacity(&self) -> usize {
        self.capacity
    }

    fn poll_interval(&self) -> std::time::Duration {
        self.profile
            .poll_interval(self.shared_period, self.capacity as u32, RATE)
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

    fn clock(&self) -> Result<Option<DeviceClock>, String> {
        let v = self.clock.table();
        let this = self.clock.raw();
        let mut position = 0;
        let mut frequency = 0;
        // SAFETY: both UINT64 outputs are live, the optional QPC output
        // is null. Retry one imprecise S_FALSE reading without waiting.
        unsafe {
            check((v.frequency)(this, &mut frequency), "GetFrequency")?;
            for _ in 0..2 {
                let hr = (v.position)(this, &mut position, ptr::null_mut());
                check(hr, "GetPosition")?;
                if hr == 0 {
                    return Ok(Some(DeviceClock {
                        position,
                        frequency,
                    }));
                }
            }
        }
        Err("WASAPI · нет точного показания часов".into())
    }

    fn submit(&mut self, pcm: &[i16]) -> Result<(), String> {
        if pcm.is_empty() {
            return Ok(());
        }
        let queued = self.padding()?;
        self.submit_observed(pcm, queued)
    }

    fn submit_observed(&mut self, pcm: &[i16], queued: usize) -> Result<(), String> {
        if !pcm.len().is_multiple_of(self.source_channels)
            || self
                .capacity
                .checked_sub(queued)
                .is_none_or(|room| pcm.len() / self.source_channels > room)
        {
            return Err("WASAPI · недостаточно места в буфере".into());
        }
        if pcm.is_empty() {
            return Ok(());
        }
        let frames = (pcm.len() / self.source_channels) as u32;
        let mut dst = ptr::null_mut();
        let v = self.render.table();
        let this = self.render.raw();
        // SAFETY: the sole producer runs on this thread. The bound includes
        // every acknowledged packet since the actual padding observation.
        // Consumption only lowers actual padding. GetBuffer must still
        // succeed before any write. Successful acquisition
        // grants exclusive access to frames * channels * 2 bytes until ReleaseBuffer.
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

    fn submit_bounded(&mut self, pcm: &[i16], queued_upper: usize) -> Result<(), String> {
        // Shared-mode stream, immutable capacity, and one render owner.
        // Retain the exact GetBuffer/ReleaseBuffer checks.
        self.submit_observed(pcm, queued_upper)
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
        assert_eq!(offset_of!(Enumerator, enumerate), slot * 3);
        assert_eq!(offset_of!(Enumerator, default_endpoint), slot * 4);
        assert_eq!(offset_of!(Collection, count), slot * 3);
        assert_eq!(offset_of!(Collection, item), slot * 4);
        assert_eq!(offset_of!(Clock, frequency), slot * 3);
        assert_eq!(offset_of!(Clock, position), slot * 4);
        assert_eq!(offset_of!(Device, activate), slot * 3);
        assert_eq!(offset_of!(Device, property_store), slot * 4);
        assert_eq!(offset_of!(Device, get_id), slot * 5);
        assert_eq!(offset_of!(PropertyStore, value), slot * 5);
        assert_eq!(size_of::<PropertyKey>(), 20);
        assert_eq!(offset_of!(Variant, data), 8);
        assert_eq!(size_of::<Variant>(), 8 + 2 * slot);
        assert_eq!(std::mem::align_of::<Variant>(), 8);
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
    fn missing_or_malformed_labels_fall_back_without_exposing_an_id() {
        for name in [None, Some("  ".into()), Some("a\nb".into())] {
            assert_eq!(endpoint_label(name, 2), "Звуковой выход 2");
        }
        assert_eq!(endpoint_label(Some("Тест".into()), 2), "Тест");
    }

    #[test]
    fn exact_open_rejects_invalid_ids_before_accessing_com() {
        for id in ["", "invalid\0suffix", &"x".repeat(4096)] {
            assert!(Wasapi::open_endpoint(id).is_err());
        }
    }

    #[test]
    fn wasapi_endpoint_probe() {
        std::thread::spawn(|| match Wasapi::open() {
            Ok(mut stream) => {
                assert!(stream.clock().unwrap().unwrap().frequency > 0);
                let id = stream.endpoint_id().to_owned();
                let ids = Wasapi::active_endpoint_ids().unwrap();
                assert!(ids.contains(&id));
                let devices = Wasapi::active_endpoints().unwrap();
                let listed = devices.iter().find(|(key, _)| key == &id).unwrap();
                assert!(!listed.1.is_empty());
                let n = stream.capacity().min(128);
                stream.submit(&[0_i16; 128][..n]).unwrap();
                assert_eq!(stream.padding().unwrap(), n);
                let capacity = stream.capacity();
                assert!(stream.submit_observed(&[0], capacity).is_err());
                assert!(stream.submit_observed(&[], capacity + 1).is_err());
                let extra = (capacity - n).min(128);
                let queued = stream.padding().unwrap();
                stream
                    .submit_observed(&[0_i16; 128][..extra], queued)
                    .unwrap();
                assert_eq!(stream.padding().unwrap(), n + extra);
                stream.reset().unwrap();
                assert_eq!(stream.padding().unwrap(), 0);
                eprintln!("WASAPI_PROBE=BUFFER_RESET_OK {}", stream.description());
                drop(stream);
                let selected = Wasapi::open_endpoint(&id).unwrap();
                assert!(selected.endpoint_id() == id);
                assert!(Wasapi::open_endpoint("pianino-absent-test-output").is_err());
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
