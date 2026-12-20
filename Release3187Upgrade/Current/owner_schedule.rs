//! Test-only scheduling of one real Owner Grant; never compiled into Studio.
//! Unnamed events are explicitly inherited by the separate Setup process,
//! retained as owned handles and immediately made non-inheritable. The
//! controller compares duplicates from this process with its original objects.
mod state;

use std::{
    ffi::c_void,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{Mutex, OnceLock},
    time::Instant,
};

type Handle = *mut c_void;
static GATE: OnceLock<Mutex<Option<Gate>>> = OnceLock::new();

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetHandleInformation(handle: Handle, flags: *mut u32) -> i32;
    fn SetHandleInformation(handle: Handle, mask: u32, flags: u32) -> i32;
    fn SetEvent(event: Handle) -> i32;
    fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
}
// Generate the import library; the supported SDK runner may omit kernelbase.lib.
#[link(name = "kernelbase", kind = "raw-dylib")]
unsafe extern "system" {
    fn CompareObjectHandles(first: Handle, second: Handle) -> i32;
}

pub enum Decision {
    Send,
    Hold,
    Released(String),
}

pub struct Gate {
    held: OwnedHandle,
    release: OwnedHandle,
    generation: u128,
    state: state::State,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn waiting(handle: &OwnedHandle) -> io::Result<bool> {
    match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
        0 => Ok(false),
        258 => Ok(true),
        _ => Err(io::Error::last_os_error()),
    }
}

fn inherited(value: usize) -> io::Result<OwnedHandle> {
    if value == 0 || value == usize::MAX {
        return Err(invalid());
    }
    let mut flags = 0;
    let raw = value as Handle;
    if unsafe { GetHandleInformation(raw, &mut flags) } == 0 || flags & 1 == 0 {
        return Err(invalid());
    }
    // The caller explicitly transferred this inherited event handle once.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    if unsafe { SetHandleInformation(raw, 1, 0) } == 0 || !waiting(&handle)? {
        return Err(invalid());
    }
    Ok(handle)
}

pub fn install(held: &str, release: &str, generation: &str) -> io::Result<()> {
    let held = held.parse::<usize>().map_err(|_| invalid())?;
    let release = release.parse::<usize>().map_err(|_| invalid())?;
    if held == release || generation.len() != 32 {
        return Err(invalid());
    }
    let generation = u128::from_str_radix(generation, 16).map_err(|_| invalid())?;
    if generation == 0 {
        return Err(invalid());
    }
    let held = inherited(held)?;
    let release = inherited(release)?;
    if unsafe { CompareObjectHandles(held.as_raw_handle(), release.as_raw_handle()) } != 0 {
        return Err(invalid());
    }
    GATE.set(Mutex::new(Some(Gate {
        held,
        release,
        generation,
        state: state::State::Ready,
    })))
    .map_err(|_| invalid())
}

pub fn take() -> io::Result<Gate> {
    GATE.get()
        .ok_or_else(invalid)?
        .lock()
        .map_err(|_| invalid())?
        .take()
        .ok_or_else(invalid)
}

impl Gate {
    pub fn arm(&mut self, request: u64) -> io::Result<Option<String>> {
        if matches!(self.state, state::State::Ready)
            && (!waiting(&self.held)? || !waiting(&self.release)?)
        {
            self.state = state::State::Failed;
            return Err(invalid());
        }
        let held = self
            .state
            .arm(request, Instant::now())
            .map_err(|_| invalid())?;
        Ok(held.then(|| {
            format!(
                "SCHEDULE_HOLD {:032x} {request} {} {}",
                self.generation,
                self.held.as_raw_handle() as usize,
                self.release.as_raw_handle() as usize
            )
        }))
    }

    pub fn signal_held(&self) -> io::Result<()> {
        if !matches!(self.state, state::State::Held { .. })
            || unsafe { SetEvent(self.held.as_raw_handle()) } == 0
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn poll(&mut self) -> io::Result<Decision> {
        let signalled = if matches!(self.state, state::State::Held { .. }) {
            !waiting(&self.release)?
        } else {
            false
        };
        match self.state.poll(signalled, Instant::now()) {
            Ok(state::Decision::Send) => Ok(Decision::Send),
            Ok(state::Decision::Hold) => Ok(Decision::Hold),
            Ok(state::Decision::Released {
                request,
                elapsed_us,
            }) => Ok(Decision::Released(format!(
                "SCHEDULE_RELEASE {:032x} {request} {elapsed_us}",
                self.generation
            ))),
            Err(state::Error::Timeout) => Err(io::ErrorKind::TimedOut.into()),
            Err(state::Error::Invalid) => Err(invalid()),
        }
    }
}
