//! Windows Imaging Component. Every interface stays in the worker apartment.
//! The immutable source lives through CopyPixels. No filename, metadata,
//! color profile, or caller-supplied encoder is passed on to the output.
use super::{ENCODE, Format, INVALID, Size};
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};

type Raw = *mut c_void;
type Hr = i32;
#[derive(Clone, Copy, Eq, PartialEq)]
#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const fn guid(id: u128) -> Guid {
    Guid(
        (id >> 96) as u32,
        (id >> 80) as u16,
        (id >> 64) as u16,
        (id as u64).to_be_bytes(),
    )
}

// CLSIDs/IIDs and vtable prefixes from wincodec.h and objidl.h.
const BMP: Guid = guid(0x6b462062_7cbf_400d_9fdb_813dd10f2778);
const GIF: Guid = guid(0x381dda3c_9ce9_4834_a23e_1f98f8fc52be);
const JPEG: Guid = guid(0x9456a480_e88b_43ea_9e73_0b2d9b71b1ca);
const PNG: Guid = guid(0x389ea17b_5078_4cde_b6ef_25c15175c751);
const DECODER: Guid = guid(0x9edde9e7_8dee_47ea_99df_e6faf2ed44bf);
const FACTORY: Guid = guid(0xcacaf262_9370_4615_a13b_9f5539da4c0a);
const IMAGING: Guid = guid(0xec5ec8a9_c395_4314_9c77_54d7a935ff70);
const PNG_OUTPUT: Guid = guid(0x27949969_876a_41d7_9447_568f6a35a4dc);
const ENCODER: Guid = guid(0x00000103_a8f2_4877_ba0a_fd2b6645fb94);
const BGRA: Guid = guid(0x6fddc324_4e03_4bfe_b185_3d77768dc90f);
const PBGRA: Guid = guid(0x6fddc324_4e03_4bfe_b185_3d77768dc910);

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: Raw, flags: u32) -> Hr;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Raw,
        context: u32,
        iid: *const Guid,
        out: *mut Raw,
    ) -> Hr;
}
#[link(name = "shlwapi")]
unsafe extern "system" {
    fn SHCreateMemStream(data: *const u8, n: u32) -> Raw;
}
#[link(name = "windowscodecs")]
unsafe extern "system" {
    fn WICConvertBitmapSource(format: *const Guid, source: Raw, out: *mut Raw) -> Hr;
}
#[repr(C)]
struct Unknown {
    _query_add: [usize; 2],
    release: unsafe extern "system" fn(Raw) -> u32,
}
#[repr(C)]
struct Stream {
    _base: Unknown,
    read: unsafe extern "system" fn(Raw, *mut u8, u32, *mut u32) -> Hr,
    _write: usize,
    seek: unsafe extern "system" fn(Raw, i64, u32, *mut u64) -> Hr,
}
#[repr(C)]
struct Factory {
    _base: Unknown,
    _unused: [usize; 8],
    scaler: unsafe extern "system" fn(Raw, *mut Raw) -> Hr,
}
#[repr(C)]
struct Decoder {
    _base: Unknown,
    _capability: usize,
    init: unsafe extern "system" fn(Raw, Raw, u32) -> Hr,
    _info: [usize; 8],
    frame: unsafe extern "system" fn(Raw, u32, *mut Raw) -> Hr,
}
#[repr(C)]
struct Source {
    _base: Unknown,
    size: unsafe extern "system" fn(Raw, *mut u32, *mut u32) -> Hr,
    _properties: [usize; 3],
    copy: unsafe extern "system" fn(Raw, Raw, u32, u32, *mut u8) -> Hr,
}
#[repr(C)]
struct Scaler {
    source: Source,
    init: unsafe extern "system" fn(Raw, Raw, u32, u32, u32) -> Hr,
}
#[repr(C)]
struct Encoder {
    _base: Unknown,
    init: unsafe extern "system" fn(Raw, Raw, u32) -> Hr,
    _info: [usize; 6],
    frame: unsafe extern "system" fn(Raw, *mut Raw, *mut Raw) -> Hr,
    commit: unsafe extern "system" fn(Raw) -> Hr,
}
#[repr(C)]
struct Frame {
    _base: Unknown,
    init: unsafe extern "system" fn(Raw, Raw) -> Hr,
    size: unsafe extern "system" fn(Raw, u32, u32) -> Hr,
    _resolution: usize,
    format: unsafe extern "system" fn(Raw, *mut Guid) -> Hr,
    _options: [usize; 3],
    write: unsafe extern "system" fn(Raw, u32, u32, u32, *mut u8) -> Hr,
    _write_source: usize,
    commit: unsafe extern "system" fn(Raw) -> Hr,
}

struct Apartment(std::marker::PhantomData<Raw>);
impl Apartment {
    fn enter() -> Result<Self, String> {
        // SAFETY: MTA on a dedicated worker. Balance S_OK and S_FALSE only.
        if unsafe { CoInitializeEx(null_mut(), 0) } < 0 {
            return Err("Не удалось запустить обработку обложек Windows.".into());
        }
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: all references are dropped before this thread-local guard.
        unsafe { CoUninitialize() }
    }
}

struct Com<T>(*mut *const T);
impl<T> Com<T> {
    fn raw(&self) -> Raw {
        self.0.cast()
    }
    fn table(&self) -> &T {
        // SAFETY: an owned, non-null interface whose vtable has prefix T.
        unsafe { &**self.0 }
    }
    // Caller guarantees the returned interface matches T and owns one reference.
    unsafe fn receive(call: impl FnOnce(*mut Raw) -> Hr) -> Option<Self> {
        let mut out = null_mut();
        if call(&mut out) >= 0 && !out.is_null() {
            Some(Self(out.cast()))
        } else {
            None
        }
    }
    unsafe fn create(class: &Guid, iid: &Guid) -> Option<Self> {
        // SAFETY: class and IID are fixed SDK constants matched to T by the caller.
        unsafe { Self::receive(|out| CoCreateInstance(class, null_mut(), 1, iid, out)) }
    }
}
impl<T> Drop for Com<T> {
    fn drop(&mut self) {
        // SAFETY: IUnknown occupies the first three slots of every interface.
        unsafe {
            ((**self.0.cast::<*const Unknown>()).release)(self.raw());
        }
    }
}

fn stream(input: &[u8]) -> Option<Com<Stream>> {
    let ptr = if input.is_empty() {
        null()
    } else {
        input.as_ptr()
    };
    // SAFETY: valid input for the declared length. The returned IStream owns its copy.
    let raw = unsafe { SHCreateMemStream(ptr, input.len().try_into().ok()?) };
    if raw.is_null() {
        None
    } else {
        Some(Com(raw.cast()))
    }
}

fn ok(hr: Hr) -> Option<()> {
    (hr >= 0).then_some(())
}

pub(super) fn decode(
    input: &[u8],
    format: Format,
    expected: Size,
    target: Size,
) -> Result<Vec<u32>, String> {
    let _apartment = Apartment::enter()?;
    decoded(input, format, expected, target).ok_or_else(|| INVALID.into())
}

fn decoded(input: &[u8], format: Format, expected: Size, (w, h): Size) -> Option<Vec<u32>> {
    let class = match format {
        Format::Png => PNG,
        Format::Gif => GIF,
        Format::Jpeg => JPEG,
        Format::Bmp => BMP,
    };
    let file = stream(input)?;
    // SAFETY: each CLSID below implements the corresponding typed SDK interface.
    // The decoder retains access to the stream and the scaler to its source
    // until after the synchronous copy. The first frame extends IWICBitmapSource.
    unsafe {
        let decoder = Com::<Decoder>::create(&class, &DECODER)?;
        ok((decoder.table().init)(decoder.raw(), file.raw(), 0))?;
        let frame = Com::<Source>::receive(|out| (decoder.table().frame)(decoder.raw(), 0, out))?;
        let mut size = (0, 0);
        ok((frame.table().size)(frame.raw(), &mut size.0, &mut size.1))?;
        if size != expected || w == 0 || h == 0 || w > 512 || h > 512 {
            return None;
        }
        let color = Com::<Source>::receive(|out| WICConvertBitmapSource(&PBGRA, frame.raw(), out))?;
        let mut pixels = vec![0u32; (w * h) as usize];
        let mut copy = |src: &Source, raw| {
            (src.copy)(
                raw,
                null_mut(),
                4 * w,
                4 * w * h,
                pixels.as_mut_ptr().cast(),
            )
        };
        if size == (w, h) {
            ok(copy(color.table(), color.raw()))?;
        } else {
            let factory = Com::<Factory>::create(&FACTORY, &IMAGING)?;
            let scaler =
                Com::<Scaler>::receive(|out| (factory.table().scaler)(factory.raw(), out))?;
            // Fant area resampling on premultiplied pixels avoids transparent fringes.
            ok((scaler.table().init)(scaler.raw(), color.raw(), w, h, 3))?;
            ok(copy(&scaler.table().source, scaler.raw()))?;
        }
        Some(pixels)
    }
}

pub(super) fn encode(size: Size, mut pixels: Vec<u32>) -> Result<Vec<u8>, String> {
    let _apartment = Apartment::enter()?;
    // PNG encodes straight alpha. Clear RGB in fully transparent pixels.
    for p in &mut pixels {
        let a = *p >> 24;
        if a == 0 {
            *p = 0;
        } else if a < 255 {
            let straight = |n: u32| ((((*p >> n) & 255) * 255 + a / 2) / a).min(255) << n;
            *p = (a << 24) | straight(16) | straight(8) | straight(0);
        }
    }
    encoded(size, &mut pixels).ok_or_else(|| ENCODE.into())
}
fn encoded((w, h): Size, pixels: &mut [u32]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > 512 || h > 512 || pixels.len() != (w * h) as usize {
        return None;
    }
    let file = stream(&[])?;
    // SAFETY: stream, encoder and frame stay live through Commit. WritePixels
    // receives the exact BGRA allocation, whose dimensions were checked above.
    unsafe {
        {
            let encoder = Com::<Encoder>::create(&PNG_OUTPUT, &ENCODER)?;
            ok((encoder.table().init)(encoder.raw(), file.raw(), 2))?;
            let frame = Com::<Frame>::receive(|out| {
                (encoder.table().frame)(encoder.raw(), out, null_mut())
            })?;
            let f = frame.table();
            ok((f.init)(frame.raw(), null_mut()))?;
            ok((f.size)(frame.raw(), w, h))?;
            let mut layout = BGRA;
            ok((f.format)(frame.raw(), &mut layout))?;
            if layout != BGRA {
                return None;
            }
            ok((f.write)(
                frame.raw(),
                h,
                4 * w,
                4 * w * h,
                pixels.as_mut_ptr().cast(),
            ))?;
            ok((f.commit)(frame.raw()))?;
            ok((encoder.table().commit)(encoder.raw()))?;
        }
        let mut len = 0;
        ok((file.table().seek)(file.raw(), 0, 2, &mut len))?;
        if !(1..=2 * 1024 * 1024).contains(&len) {
            return None;
        }
        ok((file.table().seek)(file.raw(), 0, 0, null_mut()))?;
        let mut bytes = vec![0; len as usize];
        let mut read = 0;
        ok((file.table().read)(
            file.raw(),
            bytes.as_mut_ptr(),
            len as u32,
            &mut read,
        ))?;
        (u64::from(read) == len).then_some(bytes)
    }
}
