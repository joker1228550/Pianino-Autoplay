//! Deferred destruction for the modeless preparation settings. The native
//! window can disappear inside a synchronous control callback while its Panel
//! is borrowed. Record that event without touching Panel, then release owned
//! state only after the outer message pump has regained control. Opening,
//! layout and retirement belong to one generation, including deferred DPI.
use super::Handle;
use std::cell::Cell;

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn PostThreadMessageW(thread: u32, message: u32, wp: usize, lp: isize) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Identity {
    pub hwnd: Handle,
    pub owner: Handle,
    pub serial: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Open,
    Closing,
    Destroying,
    Retired,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    identity: Identity,
    phase: Phase,
}

pub(super) struct Lifetime {
    entry: Cell<Option<Entry>>,
    next_serial: Cell<usize>,
    draining: Cell<bool>,
    opening: Cell<bool>,
    layout: Cell<bool>,
    pending_layout: Cell<Option<Identity>>,
}

struct DrainGuard<'a>(&'a Cell<bool>);
impl Drop for DrainGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl Lifetime {
    pub const fn new() -> Self {
        Self {
            entry: Cell::new(None),
            next_serial: Cell::new(0),
            draining: Cell::new(false),
            opening: Cell::new(false),
            layout: Cell::new(false),
            pending_layout: Cell::new(None),
        }
    }

    pub fn can_open(&self) -> bool {
        self.entry.get().is_none() && !self.busy()
    }

    pub fn busy(&self) -> bool {
        self.draining.get() || self.opening.get() || self.layout.get()
    }

    pub fn begin_open(&self) -> Result<(), &'static str> {
        if !self.can_open() {
            return Err("Дождитесь завершения изменения настроек.");
        }
        self.opening.set(true);
        Ok(())
    }

    pub fn end_open(&self) {
        self.opening.set(false);
    }

    pub fn adopt(&self, hwnd: Handle, owner: Handle) -> Result<Identity, &'static str> {
        if hwnd == 0
            || owner == 0
            || hwnd == owner
            || self.entry.get().is_some()
            || self.draining.get()
            || self.layout.get()
        {
            return Err("Дождитесь закрытия предыдущего окна настроек.");
        }
        let serial = self
            .next_serial
            .get()
            .checked_add(1)
            .ok_or("Исчерпан идентификатор окна настроек.")?;
        let identity = Identity {
            hwnd,
            owner,
            serial,
        };
        self.next_serial.set(serial);
        self.entry.set(Some(Entry {
            identity,
            phase: Phase::Open,
        }));
        Ok(identity)
    }

    pub fn open_for(&self, hwnd: Handle) -> bool {
        self.entry
            .get()
            .is_some_and(|entry| entry.identity.hwnd == hwnd && entry.phase == Phase::Open)
    }

    pub fn identity(&self, hwnd: Handle) -> Option<Identity> {
        self.entry
            .get()
            .filter(|entry| entry.identity.hwnd == hwnd)
            .map(|entry| entry.identity)
    }

    pub fn defer_layout(&self, identity: Identity) {
        if self.open_for(identity.hwnd) && self.live(identity) {
            self.pending_layout.set(Some(identity));
            Self::wake();
        }
    }

    pub fn begin_layout(&self, identity: Identity) -> bool {
        if !self.open_for(identity.hwnd) || !self.live(identity) {
            return false;
        }
        if self.layout.replace(true) {
            self.defer_layout(identity);
            return false;
        }
        self.pending_layout.set(None);
        true
    }

    pub fn end_layout(&self) {
        self.layout.set(false);
    }

    pub fn live(&self, identity: Identity) -> bool {
        self.entry.get().is_some_and(|entry| {
            entry.identity == identity && matches!(entry.phase, Phase::Open | Phase::Closing)
        })
    }

    pub fn owns(&self, hwnd: Handle) -> bool {
        self.entry
            .get()
            .is_some_and(|entry| entry.identity.hwnd == hwnd)
    }

    fn wake() {
        // A thread wake survives owner destruction and carries no pointer or
        // reusable child HWND. Final cleanup also drains after WM_QUIT.
        unsafe { PostThreadMessageW(GetCurrentThreadId(), super::modal_owner::WAKE, 0, 0) };
    }

    pub fn request_close(&self, hwnd: Handle) {
        let Some(mut entry) = self
            .entry
            .get()
            .filter(|entry| entry.identity.hwnd == hwnd && entry.phase == Phase::Open)
        else {
            return;
        };
        entry.phase = Phase::Closing;
        self.entry.set(Some(entry));
        Self::wake();
    }

    pub fn request_close_current(&self) {
        if let Some(entry) = self.entry.get() {
            self.request_close(entry.identity.hwnd);
        }
    }

    pub fn destroyed(&self, hwnd: Handle) {
        let Some(mut entry) = self.entry.get().filter(|entry| entry.identity.hwnd == hwnd) else {
            return;
        };
        entry.phase = Phase::Retired;
        self.entry.set(Some(entry));
        Self::wake();
    }

    pub fn destroying(&self, hwnd: Handle) {
        if let Some(mut entry) = self
            .entry
            .get()
            .filter(|entry| entry.identity.hwnd == hwnd && entry.phase != Phase::Retired)
        {
            entry.phase = Phase::Destroying;
            self.entry.set(Some(entry));
        }
    }

    /// Err means a callback still borrows Panel; preserve retirement until
    /// the next outer drain. A successful take is dropped outside that borrow.
    pub fn drain<P>(
        &self,
        take: impl FnOnce(Identity) -> Result<Option<P>, ()>,
    ) -> Option<Identity> {
        if self.opening.get() || self.layout.get() || self.draining.replace(true) {
            return None;
        }
        let _guard = DrainGuard(&self.draining);
        if let Some(mut entry) = self
            .entry
            .get()
            .filter(|entry| entry.phase == Phase::Closing)
        {
            entry.phase = Phase::Destroying;
            self.entry.set(Some(entry));
            // Called only by the outer pump or final application cleanup.
            let destroyed = unsafe {
                IsWindow(entry.identity.hwnd) == 0 || DestroyWindow(entry.identity.hwnd) != 0
            };
            if destroyed {
                self.destroyed(entry.identity.hwnd);
            } else if self.entry.get() == Some(entry) {
                entry.phase = Phase::Open;
                self.entry.set(Some(entry));
            }
        }
        if let Some(entry) = self
            .entry
            .get()
            .filter(|entry| entry.phase == Phase::Retired)
        {
            let Ok(panel) = take(entry.identity) else {
                return None;
            };
            if self.entry.get() == Some(entry) {
                self.entry.set(None);
            }
            if self.pending_layout.get() == Some(entry.identity) {
                self.pending_layout.set(None);
            }
            drop(panel);
        }
        self.pending_layout
            .take()
            .filter(|identity| self.open_for(identity.hwnd) && self.live(*identity))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retirement_waits_for_borrow_and_never_adopts_over_a_live_generation() {
        let lifetime = Lifetime::new();
        let first = lifetime.adopt(20, 10).unwrap();
        assert!(lifetime.adopt(21, 10).is_err());
        assert!(lifetime.live(first));
        // No native call is needed for the pure retirement state contract.
        lifetime.entry.set(Some(Entry {
            identity: first,
            phase: Phase::Retired,
        }));
        assert!(lifetime.drain::<()>(|_| Err(())).is_none());
        assert!(!lifetime.can_open());
        assert!(!lifetime.live(first));
        assert!(
            lifetime
                .drain::<()>(|identity| {
                    assert_eq!(identity, first);
                    assert!(!lifetime.can_open());
                    Ok(None)
                })
                .is_none()
        );
        let second = lifetime.adopt(20, 10).unwrap();
        assert_ne!(first.serial, second.serial);
        assert!(!lifetime.live(first));
        assert!(lifetime.live(second));
        assert!(!lifetime.open_for(21));
    }

    #[test]
    fn opening_and_layout_keep_retirement_and_pending_dpi_in_their_generation() {
        let lifetime = Lifetime::new();
        lifetime.begin_open().unwrap();
        assert!(lifetime.begin_open().is_err());
        let first = lifetime.adopt(20, 10).unwrap();
        lifetime.pending_layout.set(Some(first));
        // No native destruction is performed by these pure state cases.
        lifetime.entry.set(Some(Entry {
            identity: first,
            phase: Phase::Retired,
        }));
        assert!(
            lifetime
                .drain::<()>(|_| panic!("opening reaped its own panel"))
                .is_none()
        );
        lifetime.end_open();
        assert!(lifetime.drain::<()>(|_| Ok(None)).is_none());
        assert!(lifetime.can_open());
        let next = lifetime.adopt(20, 10).unwrap();
        assert_ne!(next.serial, first.serial);
        assert!(lifetime.begin_layout(next));
        lifetime.pending_layout.set(Some(next));
        assert!(
            lifetime
                .drain::<()>(|_| panic!("layout reaped its own panel"))
                .is_none()
        );
        lifetime.end_layout();
        assert_eq!(lifetime.drain::<()>(|_| Ok(None)), Some(next));
        assert!(lifetime.drain::<()>(|_| Ok(None)).is_none());
        lifetime.pending_layout.set(Some(first));
        assert!(lifetime.drain::<()>(|_| Ok(None)).is_none());
    }
}
