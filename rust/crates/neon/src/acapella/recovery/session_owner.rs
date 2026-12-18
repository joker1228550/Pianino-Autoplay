//! One P09 output owner across profile roots in the Windows logon session.
//! No endpoint, input or profile inspection occurs while acquiring this.
use std::{cell::Cell, ffi::c_void, marker::PhantomData, ptr::NonNull, rc::Rc};

const NAME: &str = "Local\\PianinoStudio.P09.OutputOwner.v1";
const BUSY: &str = "P09 уже используется в другом сеансе. Остановите его перед запуском.";
const UNAVAILABLE: &str = "Не удалось проверить единственного владельца P09.";

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attributes: *const c_void, initial_owner: i32, name: *const u16) -> Handle;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn ReleaseMutex(handle: Handle) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

thread_local! {
    // Windows mutex acquisition is recursive on its owning thread. A
    // worker must not acquire a second P09 lease, even for another profile.
    static HELD: Cell<bool> = const { Cell::new(false) };
}

struct ThreadClaim(PhantomData<Rc<()>>);

impl ThreadClaim {
    fn acquire() -> Result<Self, &'static str> {
        if HELD.with(|held| held.replace(true)) {
            Err(BUSY)
        } else {
            Ok(Self(PhantomData))
        }
    }
}

impl Drop for ThreadClaim {
    fn drop(&mut self) {
        HELD.with(|held| held.set(false));
    }
}

struct MutexHandle(NonNull<c_void>);

impl MutexHandle {
    fn open(name: &str) -> Result<Self, &'static str> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: live NUL-terminated name, default security, non-inherited
        // handle, no implicit ownership when an existing object is opened.
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        NonNull::new(handle).map(Self).ok_or(UNAVAILABLE)
    }
}

impl Drop for MutexHandle {
    fn drop(&mut self) {
        // SAFETY: exactly this wrapper owns the live kernel handle.
        unsafe { CloseHandle(self.0.as_ptr()) };
    }
}

pub(super) struct SessionOwner {
    handle: MutexHandle,
    abandoned: bool,
    // !Send/!Sync: both mutex release and recursion tracking belong to
    // the acquiring worker thread, including every failed-start path.
    _thread: ThreadClaim,
}

impl SessionOwner {
    pub(super) fn acquire() -> Result<Self, &'static str> {
        Self::named(NAME)
    }

    fn named(name: &str) -> Result<Self, &'static str> {
        let thread = ThreadClaim::acquire()?;
        let handle = MutexHandle::open(name)?;
        // SAFETY: handle stays live throughout this nonblocking wait.
        let result = unsafe { WaitForSingleObject(handle.0.as_ptr(), 0) };
        match result {
            0 | 0x80 => Ok(Self {
                handle,
                abandoned: result == 0x80,
                _thread: thread,
            }),
            258 => Err(BUSY),
            _ => Err(UNAVAILABLE),
        }
    }

    pub(super) fn abandoned(&self) -> bool {
        self.abandoned
    }

    #[cfg(test)]
    pub(super) fn for_test(name: &str) -> Result<Self, &'static str> {
        Self::named(name)
    }
}

impl Drop for SessionOwner {
    fn drop(&mut self) {
        // SAFETY: this non-Send guard represents exactly one successful
        // wait on the current thread, including WAIT_ABANDONED ownership.
        unsafe { ReleaseMutex(self.handle.0.as_ptr()) };
    }
}

#[cfg(test)]
pub(super) struct Retained {
    _handle: MutexHandle,
}

#[cfg(test)]
pub(super) fn retain_for_test(name: &str) -> Result<Retained, &'static str> {
    // Preserve the named object's lifetime while a disposable child exits
    // without Drop. This handle never waits for or owns the mutex itself.
    MutexHandle::open(name).map(|handle| Retained { _handle: handle })
}
