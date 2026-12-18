//! Small apartment-bound COM ownership helpers. No interface is Send or Sync.
use super::ffi::{self, Guid, Hr, Raw, Unknown};
use std::{marker::PhantomData, ptr::null_mut, rc::Rc};

pub struct Com<T> {
    ptr: *mut *const T,
    _thread: PhantomData<Rc<()>>,
}
impl<T> Com<T> {
    // The caller supplies the exact interface described by T, with one owned ref.
    pub unsafe fn owned(raw: Raw) -> Option<Self> {
        (!raw.is_null()).then_some(Self {
            ptr: raw.cast(),
            _thread: PhantomData,
        })
    }
    // Callback parameters are borrowed by COM; retain before storing them.
    pub unsafe fn retain(raw: Raw) -> Option<Self> {
        let result = unsafe { Self::owned(raw) }?;
        unsafe { (result.unknown().add_ref)(raw) };
        Some(result)
    }
    pub fn raw(&self) -> Raw {
        self.ptr.cast()
    }
    pub fn table(&self) -> &T {
        // SAFETY: construction is restricted to the matching live interface.
        unsafe { &**self.ptr }
    }
    fn unknown(&self) -> &Unknown {
        unsafe { &**self.ptr.cast::<*const Unknown>() }
    }
    pub fn query<U>(&self, iid: &Guid) -> Option<Com<U>> {
        let mut raw = null_mut();
        let hr = unsafe { (self.unknown().query)(self.raw(), iid, &mut raw) };
        if hr >= 0 {
            unsafe { Com::owned(raw) }
        } else {
            None
        }
    }
}
impl<T> Clone for Com<T> {
    fn clone(&self) -> Self {
        unsafe { (self.unknown().add_ref)(self.raw()) };
        Self {
            ptr: self.ptr,
            _thread: PhantomData,
        }
    }
}
impl<T> Drop for Com<T> {
    fn drop(&mut self) {
        unsafe { (self.unknown().release)(self.raw()) };
    }
}

pub unsafe fn receive<T>(call: impl FnOnce(*mut Raw) -> Hr) -> Result<Com<T>, String> {
    let mut raw = null_mut();
    let hr = call(&mut raw);
    if hr < 0 {
        return Err(error("WebView2 не вернул требуемый интерфейс", hr));
    }
    unsafe { Com::owned(raw) }.ok_or_else(|| "WebView2 вернул пустой интерфейс.".into())
}

pub fn error(label: &str, hr: Hr) -> String {
    format!("{label} (0x{:08X}).", hr as u32)
}
pub fn checked(hr: Hr, label: &str) -> Result<(), String> {
    if hr < 0 {
        Err(error(label, hr))
    } else {
        Ok(())
    }
}

/// Copy a borrowed COM UTF-16 string only after finding a terminator inside
/// the declared bound. Never accept a truncated URL, HTML or message.
pub unsafe fn text(raw: *const u16, limit: usize) -> Result<String, String> {
    if raw.is_null() {
        return Err("WebView2 не вернул строку.".into());
    }
    let mut len = 0;
    while len <= limit {
        if unsafe { *raw.add(len) } == 0 {
            return String::from_utf16(unsafe { std::slice::from_raw_parts(raw, len) })
                .map_err(|_| "WebView2 вернул некорректный UTF-16.".into());
        }
        len += 1;
    }
    Err("Ответ браузера превышает допустимый размер.".into())
}

pub fn string(limit: usize, call: impl FnOnce(*mut *mut u16) -> Hr) -> Result<String, String> {
    let mut raw = null_mut();
    let hr = call(&mut raw);
    let result = if hr < 0 {
        Err(error("WebView2 не вернул строку", hr))
    } else {
        unsafe { text(raw, limit) }
    };
    if !raw.is_null() {
        unsafe { ffi::CoTaskMemFree(raw.cast()) };
    }
    result
}

pub fn return_string(value: &str, out: *mut *mut u16) -> Hr {
    if out.is_null() {
        return ffi::E_POINTER;
    }
    let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let ptr = unsafe { ffi::CoTaskMemAlloc(units.len() * 2) }.cast::<u16>();
    unsafe { *out = ptr };
    if ptr.is_null() {
        return 0x8007000eu32 as i32;
    }
    unsafe { std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len()) };
    ffi::S_OK
}
