//! Close simple owner-modal settings on the outer Studio pump, never
//! inside a synchronous BUTTON / UI Automation callback. The owner remains
//! disabled until child destruction has returned. No pointer crosses a
//! queued message; only the retained current HWND pair owns this operation.
use super::Handle;
use std::cell::Cell;

pub(super) const WAKE: u32 = 0x81e3;

#[link(name = "user32")]
unsafe extern "system" {
    fn IsWindow(hwnd: Handle) -> i32;
    fn IsWindowEnabled(hwnd: Handle) -> i32;
    fn EnableWindow(hwnd: Handle, enabled: i32) -> i32;
    fn DestroyWindow(hwnd: Handle) -> i32;
    fn PostMessageW(hwnd: Handle, message: u32, wp: usize, lp: isize) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn SetFocus(hwnd: Handle) -> Handle;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Open,
    Closing,
    Destroying,
    Destroyed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Modal {
    owner: Handle,
    panel: Handle,
    phase: Phase,
}

#[derive(Default)]
struct State(Option<Modal>);

impl State {
    fn claim(&mut self, owner: Handle, panel: Handle) -> bool {
        if owner == 0 || panel == 0 || owner == panel || self.0.is_some() {
            return false;
        }
        self.0 = Some(Modal {
            owner,
            panel,
            phase: Phase::Open,
        });
        true
    }

    fn request(&mut self, panel: Handle) -> Option<Handle> {
        let modal = self.0.as_mut().filter(|m| m.panel == panel)?;
        if modal.phase != Phase::Open {
            return None;
        }
        modal.phase = Phase::Closing;
        Some(modal.owner)
    }

    fn begin(&mut self) -> Option<Modal> {
        let modal = self.0.as_mut()?;
        if modal.phase != Phase::Closing {
            return None;
        }
        modal.phase = Phase::Destroying;
        Some(*modal)
    }

    fn destroyed(&mut self, panel: Handle) -> Option<Handle> {
        let modal = self.0.as_mut().filter(|m| m.panel == panel)?;
        modal.phase = Phase::Destroyed;
        Some(modal.owner)
    }

    fn failed(&mut self, panel: Handle) {
        if let Some(modal) = self
            .0
            .as_mut()
            .filter(|m| m.panel == panel && m.phase == Phase::Destroying)
        {
            modal.phase = Phase::Open;
        }
    }

    fn restored(&mut self, owner: Handle) {
        if self
            .0
            .is_some_and(|m| m.owner == owner && m.phase == Phase::Destroyed)
        {
            self.0 = None;
        }
    }
}

thread_local! {
    static CURRENT: Cell<Option<Modal>> = const { Cell::new(None) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    static LAYOUT: Cell<bool> = const { Cell::new(false) };
}

pub(super) struct LayoutGuard;

impl LayoutGuard {
    pub(super) fn enter() -> Option<Self> {
        if LAYOUT.replace(true) {
            None
        } else {
            Some(Self)
        }
    }
}

impl Drop for LayoutGuard {
    fn drop(&mut self) {
        LAYOUT.set(false);
    }
}

pub(super) fn layout_active() -> bool {
    LAYOUT.get()
}

fn change<T>(f: impl FnOnce(&mut State) -> T) -> T {
    CURRENT.with(|cell| {
        let mut state = State(cell.get());
        let result = f(&mut state);
        cell.set(state.0);
        result
    })
}

pub(super) fn claim(owner: Handle, panel: Handle) -> bool {
    if unsafe { IsWindow(owner) == 0 || IsWindowEnabled(owner) == 0 || IsWindow(panel) == 0 } {
        return false;
    }
    change(|state| state.claim(owner, panel))
}

pub(super) fn open_for(panel: Handle) -> bool {
    CURRENT
        .get()
        .is_some_and(|m| m.panel == panel && m.phase == Phase::Open)
}

pub(super) fn owns(panel: Handle) -> bool {
    CURRENT.get().is_some_and(|m| m.panel == panel)
}

pub(super) fn request(panel: Handle) {
    if let Some(owner) = change(|state| state.request(panel)) {
        // The outer pump also drains after any dispatch, even if posting
        // fails. No caller can re-enter DestroyWindow here.
        unsafe { PostMessageW(owner, WAKE, 0, 0) };
    }
}

pub(super) fn detached(panel: Handle) {
    if let Some(owner) = change(|state| state.destroyed(panel)) {
        unsafe { PostMessageW(owner, WAKE, 0, 0) };
    }
}

pub(super) fn close_guard() -> bool {
    CURRENT.get().is_none() && !DRAINING.get()
}

pub(super) fn owner_destroyed(owner: Handle) {
    if CURRENT.get().is_some_and(|m| m.owner == owner) {
        CURRENT.set(None);
    }
}

pub(super) fn drain() {
    if LAYOUT.get() || DRAINING.replace(true) {
        return;
    }
    if let Some(modal) = change(State::begin) {
        // No App / Panel borrow and no synchronous client callback.
        let destroyed = unsafe { IsWindow(modal.panel) == 0 || DestroyWindow(modal.panel) != 0 };
        if destroyed {
            change(|state| state.destroyed(modal.panel));
        } else {
            change(|state| state.failed(modal.panel));
        }
    }
    if let Some(modal) = CURRENT.get().filter(|m| m.phase == Phase::Destroyed) {
        // A forced external destruction may have arrived during a panel
        // borrow. Reap the retired record before allowing another open.
        if !super::legacy_timing::reap(modal.panel) || !super::playback_settings::reap(modal.panel)
        {
            DRAINING.set(false);
            return;
        }
        if !super::assist_settings::reap(modal.panel) || !super::practice_history::reap(modal.panel)
        {
            // A native control may have destroyed either page while its
            // callback still owns Panel. Keep the modal identity and owner
            // disability until the retained state and its fonts can be reaped.
            DRAINING.set(false);
            return;
        }
        if !super::updates::reap(modal.panel) {
            // Updates can be destroyed while a native control still borrows
            // its page or a layout font. Preserve owner disability and the
            // original modal identity until that callback has unwound.
            DRAINING.set(false);
            return;
        }
        if unsafe { IsWindow(modal.owner) != 0 } {
            unsafe {
                EnableWindow(modal.owner, 1);
                SetForegroundWindow(modal.owner);
                SetFocus(modal.owner);
            }
        }
        change(|state| state.restored(modal.owner));
    }
    DRAINING.set(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_layout_is_refused_without_releasing_the_original_guard() {
        let first = LayoutGuard::enter().unwrap();
        assert!(LayoutGuard::enter().is_none());
        assert!(LayoutGuard::enter().is_none());
        drop(first);
        assert!(LayoutGuard::enter().is_some());
    }

    #[test]
    fn one_owned_modal_and_one_deferred_close_until_owner_restored() {
        let mut s = State::default();
        assert!(s.claim(10, 20));
        assert!(!s.claim(10, 21));
        assert_eq!(s.request(21), None);
        assert_eq!(s.request(20), Some(10));
        assert_eq!(s.request(20), None);
        assert_eq!(s.begin().unwrap().phase, Phase::Destroying);
        assert!(s.begin().is_none());
        assert_eq!(s.destroyed(21), None);
        s.restored(10);
        assert!(s.0.is_some());
        assert_eq!(s.destroyed(20), Some(10));
        assert!(!s.claim(10, 21));
        s.restored(11);
        assert!(s.0.is_some());
        s.restored(10);
        assert!(s.0.is_none());
        assert!(s.claim(10, 21));
        assert_eq!(s.request(20), None);
    }

    #[test]
    fn failed_destroy_can_retry_and_external_destruction_requires_restoration() {
        let mut s = State::default();
        assert!(s.claim(10, 20));
        s.request(20);
        s.begin();
        s.failed(21);
        assert_eq!(s.0.unwrap().phase, Phase::Destroying);
        s.failed(20);
        assert_eq!(s.0.unwrap().phase, Phase::Open);
        assert_eq!(s.request(20), Some(10));
        s.begin();
        s.destroyed(20);
        s.failed(20);
        assert_eq!(s.0.unwrap().phase, Phase::Destroyed);
        s.restored(10);
        assert!(s.claim(10, 21));
        assert_eq!(s.destroyed(21), Some(10));
        assert!(s.begin().is_none());
        s.restored(10);
        assert!(s.0.is_none());
    }
}
