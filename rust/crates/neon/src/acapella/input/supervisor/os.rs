use std::{ffi::c_void, sync::Arc};

type Raw = *mut c_void;
pub(in crate::acapella::input) const TIMEOUT: u32 = 258;
const SYNCHRONIZE: u32 = 0x0010_0000;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> Raw;
    fn GetProcessId(process: Raw) -> u32;
    fn DuplicateHandle(
        source_process: Raw,
        source: Raw,
        target_process: Raw,
        target: *mut Raw,
        access: u32,
        inherit: i32,
        options: u32,
    ) -> i32;
    fn CloseHandle(handle: Raw) -> i32;
    fn CreateEventW(attributes: *const c_void, manual: i32, initial: i32, name: *const u16) -> Raw;
    fn SetEvent(handle: Raw) -> i32;
    fn WaitForSingleObject(handle: Raw, timeout: u32) -> u32;
    fn WaitForMultipleObjects(count: u32, handles: *const Raw, all: i32, timeout: u32) -> u32;
    fn GetFileType(handle: Raw) -> u32;
}

/// Only process/event handles; no mutex ownership or borrowed pipe handle.
/// Closing occurs after the last Arc and after all waits using it return.
pub(in crate::acapella::input) struct Handle(usize);

impl Handle {
    pub fn raw(&self) -> usize {
        self.0
    }

    pub fn received(raw: u64) -> Option<Self> {
        let raw = usize::try_from(raw).ok()?;
        (raw != 0 && raw <= isize::MAX as usize).then_some(Self(raw))
    }

    pub fn event(manual: bool) -> Result<Arc<Self>, String> {
        // SAFETY: unnamed, initially nonsignaled, non-inherited event.
        let raw = unsafe { CreateEventW(std::ptr::null(), i32::from(manual), 0, std::ptr::null()) };
        Self::received(raw as u64)
            .map(Arc::new)
            .ok_or_else(|| "Не удалось создать сигнал владельца P09.".into())
    }

    pub fn signal(&self) -> bool {
        // SAFETY: only created/duplicated event handles call this method.
        unsafe { SetEvent(self.0 as Raw) != 0 }
    }

    pub fn wait(&self, timeout: u32) -> u32 {
        // SAFETY: self retains the owned process/event throughout the wait.
        unsafe { WaitForSingleObject(self.0 as Raw, timeout) }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: one owner for this non-inherited kernel handle.
        unsafe { CloseHandle(self.0 as Raw) };
    }
}

pub(in crate::acapella::input) fn wait(handles: &[&Handle], timeout: u32) -> u32 {
    if handles.is_empty() || handles.len() > 4 {
        return u32::MAX;
    }
    let mut raw = [std::ptr::null_mut(); 4];
    for (destination, handle) in raw.iter_mut().zip(handles) {
        *destination = handle.0 as Raw;
    }
    // SAFETY: every referenced handle is retained by the caller until this
    // wait returns; at most four distinct handles are supplied.
    unsafe { WaitForMultipleObjects(handles.len() as u32, raw.as_ptr(), 0, timeout) }
}

pub(in crate::acapella::input) fn process_id(handle: usize) -> u32 {
    // SAFETY: queries identity only; non-process/invalid handles return 0.
    unsafe { GetProcessId(handle as Raw) }
}

pub(in crate::acapella::input) fn duplicate(
    source: usize,
    child: usize,
    access: u32,
) -> Result<u64, String> {
    let mut result = std::ptr::null_mut();
    // SAFETY: both process handles and the source are retained by the
    // launcher. Result belongs only to the child and is never inherited.
    let ok = unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            source as Raw,
            child as Raw,
            &mut result,
            access,
            0,
            0,
        )
    };
    if ok == 0 || result.is_null() {
        Err("Не удалось передать собственные дескрипторы владельцу P09.".into())
    } else {
        Ok(result as u64)
    }
}

pub(in crate::acapella::input) fn duplicate_parent(child: usize) -> Result<u64, String> {
    // SAFETY: pseudo handle denotes this exact launcher, not a PID lookup.
    let current = unsafe { GetCurrentProcess() };
    duplicate(
        current as usize,
        child,
        SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
    )
}

pub(in crate::acapella::input) fn duplicate_process(
    source: usize,
    child: usize,
) -> Result<u64, String> {
    duplicate(
        source,
        child,
        SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
    )
}

pub(in crate::acapella::input) fn duplicate_event(
    source: usize,
    child: usize,
) -> Result<u64, String> {
    duplicate(source, child, SYNCHRONIZE)
}

pub(in crate::acapella::input) fn is_pipe(handle: usize) -> bool {
    // SAFETY: borrowed standard handle is only queried, never closed here.
    unsafe { GetFileType(handle as Raw) == 3 }
}
