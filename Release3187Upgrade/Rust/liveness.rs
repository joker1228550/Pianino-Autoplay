//! A one-way check for an abandoned trial. Never terminate a process,
//! never infer readiness, and treat a reused live PID as still waiting.
use std::ffi::c_void;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn WaitForSingleObject(handle: *mut c_void, timeout: u32) -> u32;
}

pub fn exited(pid: u32) -> io::Result<bool> {
    if pid == 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const ERROR_INVALID_PARAMETER: i32 = 87;
    // SAFETY: integer arguments only. The returned handle is local to this
    // call, not inherited, and never shared or closed during the wait.
    let raw = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
    if raw.is_null() {
        let err = io::Error::last_os_error();
        return match err.raw_os_error() {
            Some(ERROR_INVALID_PARAMETER) => Ok(true), // PID no longer exists.
            _ => Err(err),
        };
    }
    // SAFETY: OpenProcess supplied an owned non-null kernel handle. The
    // guard closes it once on every return path, after the zero-time poll.
    let _guard = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: the guard owns the handle and remains live through the call.
    match unsafe { WaitForSingleObject(raw, 0) } {
        0 => Ok(true),
        258 => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

#[test]
fn this_process_is_alive_and_zero_is_not_an_attempt() {
    assert!(!exited(std::process::id()).unwrap());
    assert!(exited(0).is_err());
}
