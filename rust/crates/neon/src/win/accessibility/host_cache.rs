//! Explicit CI-only host-provider lifetime comparison. The documented
//! UiaHostProviderFromHwnd object is returned only from the root's host
//! accessor; it is never used as our own semantic provider or for events.
//! The ordinary product route continues to call the original API.
use super::{Bridge, Handle, RUNTIME, Ticket, ffi::*};
use std::{
    cell::RefCell,
    ptr::{NonNull, null_mut},
    rc::Rc,
    sync::{Arc, OnceLock, Weak, atomic::Ordering::Relaxed},
};

struct NativeRef(NonNull<Interface>);

impl NativeRef {
    fn unknown(&self) -> &UnknownVtable {
        // SAFETY: a native IRawElementProviderSimple starts with its
        // IUnknown-compatible vtable pointer. Do not read the private
        // second word of our own Interface layout on a foreign object.
        unsafe { &*self.0.as_ptr().cast::<*const UnknownVtable>().read() }
    }

    fn retained(&self) -> *mut Interface {
        (self.unknown().add)(self.0.as_ptr());
        self.0.as_ptr()
    }
}

impl Drop for NativeRef {
    fn drop(&mut self) {
        (self.unknown().release)(self.0.as_ptr());
    }
}

struct Entry {
    owner: Weak<Bridge>,
    hwnd: Handle,
    serial: u32,
    provider: Rc<NativeRef>,
}

impl Entry {
    fn matches(&self, bridge: &Arc<Bridge>, ticket: &Ticket) -> bool {
        self.hwnd == bridge.hwnd
            && self.serial == ticket.serial
            && self.owner.ptr_eq(&Arc::downgrade(bridge))
    }
}

thread_local! {
    // Rc makes the owned native COM reference STA-local. Normal and
    // exceptional owner teardown explicitly empty this slot before COM exit.
    static HOST: RefCell<Option<Entry>> = const { RefCell::new(None) };
}

pub(super) fn enabled(bridge: &Bridge) -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    bridge.ci_lifetime.is_some()
        && *ENABLED.get_or_init(|| std::env::var("PIANINO_CI_UIA_HOST_CACHE").as_deref() == Ok("1"))
}

pub(super) fn entries() -> usize {
    HOST.with(|slot| usize::from(slot.borrow().is_some()))
}

pub(super) fn clear() {
    let previous = HOST.with(|slot| slot.borrow_mut().take());
    // Native Release can reenter. Never invoke COM while borrowing HOST.
    drop(previous);
}

pub(super) fn clear_window(hwnd: Handle) {
    let previous = HOST.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_some_and(|entry| entry.hwnd == hwnd) {
            slot.take()
        } else {
            None
        }
    });
    drop(previous);
}

fn current(bridge: &Arc<Bridge>, ticket: &Ticket) -> bool {
    ticket.id == "pianino.studio"
        && RUNTIME.with(|slot| {
            slot.try_borrow().ok().is_some_and(|slot| {
                slot.as_ref()
                    .is_some_and(|r| Arc::ptr_eq(&r.bridge, bridge))
            })
        })
        && bridge.lock().resolve(ticket).is_some()
}

fn lookup(bridge: &Arc<Bridge>, ticket: &Ticket) -> Option<Rc<NativeRef>> {
    HOST.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|entry| entry.matches(bridge, ticket))
            .map(|entry| entry.provider.clone())
    })
}

fn install(bridge: &Arc<Bridge>, ticket: &Ticket, provider: Rc<NativeRef>) -> bool {
    let (changed, previous) = HOST.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|entry| entry.matches(bridge, ticket))
        {
            // A reentrant factory may already have installed a reference.
            return (false, None);
        }
        (
            true,
            slot.replace(Entry {
                owner: Arc::downgrade(bridge),
                hwnd: bridge.hwnd,
                serial: ticket.serial,
                provider,
            }),
        )
    });
    drop(previous);
    changed
}

pub(super) fn get(bridge: &Arc<Bridge>, ticket: &Ticket, out: *mut *mut Interface) -> Hr {
    let trace = bridge.ci_lifetime.as_ref();
    if let Some(trace) = trace {
        trace.host_calls.fetch_add(1, Relaxed);
    }
    let cache = enabled(bridge) && current(bridge, ticket);
    if cache && let Some(provider) = lookup(bridge, ticket) {
        if let Some(trace) = trace {
            trace.host_hits.fetch_add(1, Relaxed);
        }
        let owned = provider.retained();
        // SAFETY: provider::host already validated and zeroed out. Each
        // returned interface has its own actual native AddRef.
        unsafe { out.write(owned) };
        return OK;
    }
    if let Some(trace) = trace {
        trace.host_factories.fetch_add(1, Relaxed);
    }
    if !cache {
        // Includes a revoked root's identity-only disconnect callback:
        // preserve the former API behavior, never retain it in HOST.
        return unsafe { UiaHostProviderFromHwnd(bridge.hwnd, out) };
    }
    let mut native = null_mut();
    let result = unsafe { UiaHostProviderFromHwnd(bridge.hwnd, &mut native) };
    if result < 0 {
        return result;
    }
    let Some(native) = NonNull::new(native) else {
        return result;
    };
    let provider = Rc::new(NativeRef(native));
    // Revalidate after the potentially reentrant native factory. No
    // cached reference survives revocation of its owning root ticket.
    if !current(bridge, ticket) {
        return UNAVAILABLE;
    }
    if install(bridge, ticket, provider.clone())
        && let Some(trace) = trace
    {
        trace.host_installs.fetch_add(1, Relaxed);
    }
    let owned = provider.retained();
    unsafe { out.write(owned) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, ffi::c_void, sync::Mutex};

    #[repr(C)]
    struct Fake {
        vtable: *const UnknownVtable,
        refs: Cell<u32>,
    }

    extern "system" fn query(_: *mut Interface, _: *const Guid, _: *mut *mut c_void) -> Hr {
        NO_INTERFACE
    }

    extern "system" fn add(p: *mut Interface) -> u32 {
        let fake = unsafe { &*p.cast::<Fake>() };
        let n = fake.refs.get() + 1;
        fake.refs.set(n);
        n
    }

    extern "system" fn release(p: *mut Interface) -> u32 {
        let fake = unsafe { &*p.cast::<Fake>() };
        let n = fake.refs.get() - 1;
        fake.refs.set(n);
        n
    }

    static VT: UnknownVtable = UnknownVtable {
        query,
        add,
        release,
    };

    fn owner(hwnd: Handle) -> Arc<Bridge> {
        Arc::new(Bridge {
            hwnd,
            thread: 1,
            state: Mutex::new(crate::accessibility::Published::default()),
            property_interest: Mutex::new(super::super::subscriptions::Interest::default()),
            ci_callbacks: None,
            ci_lifetime: None,
        })
    }

    #[test]
    fn native_host_references_are_generation_bound_and_exactly_balanced() {
        clear();
        let bridge = owner(17);
        let other = owner(17);
        let root = Ticket {
            id: "pianino.studio".into(),
            serial: 1,
        };
        let later = Ticket {
            serial: 2,
            ..root.clone()
        };
        let mut fake = Fake {
            vtable: &VT,
            refs: Cell::new(1),
        };
        let ptr = NonNull::new((&mut fake as *mut Fake).cast()).unwrap();
        let native = Rc::new(NativeRef(ptr));
        assert!(install(&bridge, &root, native.clone()));
        assert!(!install(&bridge, &root, native.clone()));
        assert_eq!(entries(), 1);
        assert!(lookup(&other, &root).is_none());
        assert!(lookup(&bridge, &later).is_none());
        let held = lookup(&bridge, &root).unwrap();
        for _ in 0..1000 {
            let returned = held.retained();
            assert_eq!(fake.refs.get(), 2);
            assert_eq!(release(returned), 1);
        }
        clear_window(99);
        assert_eq!(entries(), 1);
        clear_window(17);
        assert_eq!(entries(), 0);
        assert!(lookup(&bridge, &root).is_none());
        drop(native);
        assert_eq!(fake.refs.get(), 1);
        drop(held);
        assert_eq!(fake.refs.get(), 0);
        clear();
        assert_eq!(fake.refs.get(), 0);
    }
}
