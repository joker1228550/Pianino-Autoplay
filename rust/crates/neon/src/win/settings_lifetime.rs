//! Deferred destruction for the modeless preparation settings. The native
//! window can disappear inside a synchronous control callback while its Panel
//! is borrowed. Record that event without touching Panel, then release owned
//! state only after the outer message pump has regained control.
use super::Handle;
use std::cell::Cell;

#[link(name = "user32")]
unsafe extern "system" {
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn IsWindow(hwnd: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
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
        }
    }

    pub fn can_open(&self) -> bool {
        self.entry.get().is_none() && !self.draining.get()
    }

    pub fn adopt(&self, hwnd: Handle, owner: Handle) -> Result<Identity, &'static str> {
        if hwnd == 0 || owner == 0 || hwnd == owner || !self.can_open() {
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

    fn wake(identity: Identity) {
        // The owner wake carries no pointer or reusable child-window token.
        // The outer pump also drains after any dispatch if posting fails.
        unsafe { PostMessageW(identity.owner, super::modal_owner::WAKE, 0, 0) };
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
        Self::wake(entry.identity);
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
        Self::wake(entry.identity);
    }

    /// Err means a callback still borrows Panel; preserve retirement until
    /// the next outer drain. A successful take is dropped outside that borrow.
    pub fn drain<P>(&self, take: impl FnOnce(Identity) -> Result<Option<P>, ()>) {
        if self.draining.replace(true) {
            return;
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
        let Some(entry) = self
            .entry
            .get()
            .filter(|entry| entry.phase == Phase::Retired)
        else {
            return;
        };
        let Ok(panel) = take(entry.identity) else {
            return;
        };
        if self.entry.get() == Some(entry) {
            self.entry.set(None);
        }
        drop(panel);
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
        lifetime.drain::<()>(|_| Err(()));
        assert!(!lifetime.can_open());
        assert!(!lifetime.live(first));
        lifetime.drain::<()>(|identity| {
            assert_eq!(identity, first);
            assert!(!lifetime.can_open());
            Ok(None)
        });
        let second = lifetime.adopt(20, 10).unwrap();
        assert_ne!(first.serial, second.serial);
        assert!(!lifetime.live(first));
        assert!(lifetime.live(second));
        assert!(!lifetime.open_for(21));
    }
}
