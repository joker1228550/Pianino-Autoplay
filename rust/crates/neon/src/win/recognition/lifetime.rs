//! The native queue may be destroyed or receive Stop from inside a control
//! callback. Keep its identity and requests outside the borrowed Panel. The
//! outer pump alone retires owned state, including the shared layout font.
use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Close {
    #[default]
    None,
    Guarded,
    Forced,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Audio {
    #[default]
    None,
    Pause,
    Stop,
}

thread_local! {
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    static OWNER: Cell<Handle> = const { Cell::new(0) };
    static RETIRED: Cell<bool> = const { Cell::new(false) };
    static OPENING: Cell<bool> = const { Cell::new(false) };
    static LAYOUT: Cell<bool> = const { Cell::new(false) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    static CLOSE: Cell<Close> = const { Cell::new(Close::None) };
    static AUDIO: Cell<Audio> = const { Cell::new(Audio::None) };
    static NEXT_LAYOUT: Cell<Option<(u32, [i32; 4])>> = const { Cell::new(None) };
    static HANDOFF_RETRY: Cell<bool> = const { Cell::new(false) };
}

struct DrainGuard;
impl Drop for DrainGuard {
    fn drop(&mut self) {
        DRAINING.set(false);
    }
}

pub(super) struct OpeningGuard;
impl OpeningGuard {
    pub(super) fn enter() -> Self {
        OPENING.set(true);
        Self
    }
}
impl Drop for OpeningGuard {
    fn drop(&mut self) {
        OPENING.set(false);
        drain();
    }
}

pub(super) struct LayoutGuard;
impl LayoutGuard {
    pub(super) fn enter(hwnd: Handle) -> Option<Self> {
        if retired(hwnd) || LAYOUT.replace(true) {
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

fn wake() {
    // Works for both the hosted and the standalone queue. The message carries
    // no pointer, HWND authority, result path or playback permission.
    unsafe { PostThreadMessageW(GetCurrentThreadId(), modal_owner::WAKE, 0, 0) };
}

pub(super) fn can_open() -> bool {
    WINDOW.get() == 0 && !OPENING.get() && !DRAINING.get()
}

pub(super) fn adopt(hwnd: Handle, owner: Handle) {
    debug_assert_ne!(hwnd, 0);
    debug_assert_eq!(WINDOW.get(), 0);
    WINDOW.set(hwnd);
    OWNER.set(owner);
    RETIRED.set(false);
    CLOSE.set(Close::None);
    AUDIO.set(Audio::None);
    NEXT_LAYOUT.set(None);
    HANDOFF_RETRY.set(false);
}

pub(super) fn open_window() -> Option<Handle> {
    let hwnd = WINDOW.get();
    (hwnd != 0 && !RETIRED.get() && !closing() && unsafe { IsWindow(hwnd) != 0 }).then_some(hwnd)
}

pub(super) fn retired(hwnd: Handle) -> bool {
    hwnd != 0 && WINDOW.get() == hwnd && RETIRED.get()
}

pub(super) fn closing() -> bool {
    CLOSE.get() != Close::None || RETIRED.get()
}

pub(super) fn request_close(hwnd: Handle, forced: bool) {
    if hwnd == 0 || WINDOW.get() != hwnd || RETIRED.get() {
        return;
    }
    if forced || CLOSE.get() != Close::Forced {
        CLOSE.set(if forced {
            Close::Forced
        } else {
            Close::Guarded
        });
    }
    wake();
}

pub(super) fn destroyed(hwnd: Handle) {
    if WINDOW.get() == hwnd {
        RETIRED.set(true);
        CLOSE.set(Close::Forced);
        NEXT_LAYOUT.set(None);
        HANDOFF_RETRY.set(false);
        wake();
    }
}

pub(super) fn request_layout(hwnd: Handle, dpi: u32, rect: [i32; 4]) {
    if open_window() == Some(hwnd) {
        NEXT_LAYOUT.set(Some((dpi, rect)));
        wake();
    }
}

fn request_audio(owner: Handle, audio: Audio) {
    if WINDOW.get() == 0 || OWNER.get() != owner || RETIRED.get() {
        return;
    }
    if audio == Audio::Stop || AUDIO.get() != Audio::Stop {
        AUDIO.set(audio);
    }
    wake();
    drain();
}

pub(super) fn pause_for_focus(hwnd: Handle) {
    if WINDOW.get() == hwnd {
        request_audio(OWNER.get(), Audio::Pause);
    }
}

pub(super) fn stop_audition(owner: Handle) {
    request_audio(owner, Audio::Stop);
}

pub(super) fn stop_window(hwnd: Handle) {
    if WINDOW.get() == hwnd {
        request_audio(OWNER.get(), Audio::Stop);
    }
}

pub(super) fn pause_audition(owner: Handle) {
    request_audio(owner, Audio::Pause);
}

pub(super) fn apply_audio(panel: &mut Panel) -> bool {
    if WINDOW.get() != panel.hwnd || RETIRED.get() {
        return false;
    }
    match AUDIO.replace(Audio::None) {
        Audio::None => false,
        Audio::Pause => {
            if let Some(listening) = &mut panel.listening {
                listening.player.pause_for_focus();
            }
            true
        }
        Audio::Stop => {
            panel.audition_epoch = panel.audition_epoch.wrapping_add(1);
            if let Some(listening) = &mut panel.listening {
                listening.player.action(2);
            }
            notice(
                panel.hwnd,
                "Прослушивание остановлено. Распознавание продолжается независимо.",
            );
            true
        }
    }
}

pub(super) fn retry_handoff() {
    HANDOFF_RETRY.set(true);
    wake();
}

fn reap() {
    if !RETIRED.get() || OPENING.get() || LAYOUT.get() {
        return;
    }
    let hwnd = WINDOW.get();
    let taken = PANEL.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        if slot.as_ref().is_some_and(|panel| panel.hwnd != hwnd) {
            return None;
        }
        Some(slot.take())
    });
    let Some(panel) = taken else {
        return;
    };
    let standalone = OWNER.get() == 0;
    // The HWND is already dead, all native child callbacks and active layout
    // have unwound, and no Panel borrow spans destruction of Player or HFONT.
    options::close();
    HANDOFF.with(|pending| pending.take());
    drop(panel);
    WINDOW.set(0);
    OWNER.set(0);
    RETIRED.set(false);
    CLOSE.set(Close::None);
    AUDIO.set(Audio::None);
    NEXT_LAYOUT.set(None);
    HANDOFF_RETRY.set(false);
    if standalone {
        unsafe { PostQuitMessage(0) };
    }
}

pub(super) fn close_all() {
    request_close(WINDOW.get(), true);
    drain();
}

pub(super) fn drain() {
    if OPENING.get()
        || LAYOUT.get()
        || DRAINING.get()
        || !PANEL.with(|slot| slot.try_borrow_mut().is_ok())
        || !HANDOFF.with(|slot| slot.try_borrow_mut().is_ok())
    {
        return;
    }
    DRAINING.set(true);
    let _guard = DrainGuard;
    reap();
    let hwnd = WINDOW.get();
    if hwnd == 0 {
        return;
    }
    PANEL.with(|slot| {
        if let Some(panel) = slot.borrow_mut().as_mut()
            && apply_audio(panel)
        {
            panel.update(hwnd);
        }
    });
    if !RETIRED.get() {
        let close = CLOSE.replace(Close::None);
        if close != Close::None {
            if close == Close::Guarded && !model_manager::close_guard() {
                notice(hwnd, "Дождитесь завершения операции с моделями.");
            } else {
                let busy = PANEL.with(|slot| {
                    slot.borrow().as_ref().is_some_and(|panel| {
                        if let Some(cancel) = panel.pending.as_ref().and_then(|p| p.cancel.as_ref())
                        {
                            cancel.request();
                        }
                        panel.worker.is_some() || panel.pending.is_some()
                    })
                });
                if close == Close::Guarded && busy {
                    // Preserve the ordinary close guard: cancellation is
                    // requested, but completion does not silently close later.
                    notice(
                        hwnd,
                        "Дождитесь команды или отмените распознавание перед закрытием.",
                    );
                } else {
                    model_manager::close_all();
                    options::close();
                    unsafe { DestroyWindow(hwnd) };
                }
            }
        }
    }
    if !RETIRED.get()
        && let Some((dpi, [left, top, right, bottom])) = NEXT_LAYOUT.take()
    {
        unsafe { SetWindowPos(hwnd, 0, left, top, right - left, bottom - top, 0x14) };
        if !RETIRED.get() {
            let dpi = resize_client(hwnd, dpi);
            layout(hwnd, dpi);
        }
    }
    if !RETIRED.get() && HANDOFF_RETRY.get() {
        let owner = HANDOFF.with(|slot| slot.borrow().as_ref().map(|transfer| transfer.owner));
        if owner.is_none_or(|owner| unsafe { PostMessageW(owner, TRANSFER, 0, 0) } != 0) {
            HANDOFF_RETRY.set(false);
        }
    }
    reap();
}

impl Drop for Panel {
    fn drop(&mut self) {
        if let Some(cancel) = self
            .pending
            .as_ref()
            .and_then(|pending| pending.cancel.as_ref())
        {
            cancel.request();
        }
        self.listening.take();
        if self.font != 0 {
            unsafe { DeleteObject(self.font) };
        }
    }
}
