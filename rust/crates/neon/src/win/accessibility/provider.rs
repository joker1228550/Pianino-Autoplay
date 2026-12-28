//! COM objects contain an immutable identity and an Arc to owned snapshots.
//! No App reference or GDI object crosses this ABI. AddRef/Release are atomic;
//! UseComThreading confines all other callbacks to the owner STA.
use super::*;
mod text;
use crate::accessibility::{Bounds, Node, Role, Ticket};
use ffi::*;
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
pub(super) const SIMPLE_SLOT: usize = 0;
const FRAGMENT_SLOT: usize = 1;
const ROOT_SLOT: usize = 2;
const INVOKE_SLOT: usize = 3;
const TOGGLE_SLOT: usize = 4;
const VALUE_SLOT: usize = 5;
const RANGE_SLOT: usize = 6;
const SELECTION_SLOT: usize = 7;
const ITEM_SLOT: usize = 8;
const SCROLL_SLOT: usize = 9;
const SCROLL_ITEM_SLOT: usize = 10;
const TEXT_SLOT: usize = 11;

pub struct Object {
    interfaces: [Interface; 12],
    references: AtomicU32,
    disconnecting: AtomicBool,
    bridge: Arc<Bridge>,
    ticket: Ticket,
    mask: u16,
    #[cfg(feature = "t34-native-trace")]
    trace_id: u64,
}
fn protect(f: impl FnOnce() -> Hr) -> Hr {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or(FAILURE)
}
fn object(p: *mut Interface) -> Option<&'static Object> {
    // SAFETY: COM passes one of the interfaces allocated in Object. Its caller
    // holds a reference for the entire call. No application allocation is read.
    unsafe { p.as_ref()?.object.cast::<Object>().as_ref() }
}
// UIA needs the old immutable runtime identity during disconnect,
// AFTER the ticket is revoked. All data and actions still use live().
fn identity(p: *mut Interface) -> Result<&'static Object, Hr> {
    let o = object(p).ok_or(POINTER)?;
    if unsafe { ffi::GetCurrentThreadId() } != o.bridge.thread {
        return Err(WRONG_THREAD);
    }
    if o.disconnecting.load(Ordering::Acquire) || o.bridge.lock().resolve(&o.ticket).is_some() {
        Ok(o)
    } else {
        Err(UNAVAILABLE)
    }
}

fn on_owner_thread(p: *mut Interface) -> Result<&'static Object, Hr> {
    let o = object(p).ok_or(POINTER)?;
    // SAFETY: a scalar thread query has no ownership side effects.
    if unsafe { ffi::GetCurrentThreadId() } != o.bridge.thread {
        return Err(WRONG_THREAD);
    }
    Ok(o)
}

// Read only the requested field. The caller cannot retain a scene reference;
// native operations and text ranges continue to use the original live path.
fn read_node<T>(p: *mut Interface, read: impl FnOnce(&Node) -> Result<T, Hr>) -> Result<T, Hr> {
    let o = on_owner_thread(p)?;
    let state = o.bridge.lock();
    read(state.resolve(&o.ticket).ok_or(UNAVAILABLE)?)
}

fn current(p: *mut Interface) -> Result<&'static Object, Hr> {
    let o = on_owner_thread(p)?;
    if o.bridge.lock().resolve(&o.ticket).is_none() {
        return Err(UNAVAILABLE);
    }
    Ok(o)
}

fn live(p: *mut Interface) -> Result<(&'static Object, Node), Hr> {
    let o = on_owner_thread(p)?;
    let mut node = o
        .bridge
        .lock()
        .resolve(&o.ticket)
        .cloned()
        .ok_or(UNAVAILABLE)?;
    if o.bridge.hwnd != 0 {
        // Native modal dialogs disable the owner even while its App borrow is
        // suspended inside the dialog's nested message loop.
        node.enabled &= unsafe { ffi::IsWindowEnabled(o.bridge.hwnd) } != 0;
        node.focused &= unsafe { ffi::GetFocus() } == o.bridge.hwnd;
        node.focused &= unsafe { ffi::GetForegroundWindow() } == o.bridge.hwnd;
        node.offscreen |= unsafe {
            ffi::IsIconic(o.bridge.hwnd) != 0 || ffi::IsWindowVisible(o.bridge.hwnd) == 0
        };
    }
    Ok((o, node))
}
pub(super) fn create(bridge: Arc<Bridge>, ticket: Ticket, node: &Node) -> *mut Object {
    let tables: [*const c_void; 12] = [
        (&SIMPLE_VT as *const SimpleVtable).cast(),
        (&FRAGMENT_VT as *const FragmentVtable).cast(),
        (&ROOT_VT as *const RootVtable).cast(),
        (&INVOKE_VT as *const InvokeVtable).cast(),
        (&TOGGLE_VT as *const ToggleVtable).cast(),
        (&VALUE_VT as *const ValueVtable).cast(),
        (&RANGE_VT as *const RangeVtable).cast(),
        (&SELECTION_VT as *const SelectionVtable).cast(),
        (&ITEM_VT as *const SelectionItemVtable).cast(),
        (&SCROLL_VT as *const ScrollVtable).cast(),
        (&SCROLL_ITEM_VT as *const ScrollItemVtable).cast(),
        (&text::TEXT_VT as *const TextVtable).cast(),
    ];
    let mask = node.provider_mask();
    if let Some(trace) = &bridge.ci_lifetime {
        trace.created.fetch_add(1, Ordering::Relaxed);
    }
    let mut value = Box::new(Object {
        interfaces: std::array::from_fn(|i| Interface {
            vtable: tables[i],
            object: null_mut(),
        }),
        references: AtomicU32::new(1),
        disconnecting: AtomicBool::new(false),
        bridge,
        ticket,
        mask,
        #[cfg(feature = "t34-native-trace")]
        trace_id: native_trace::new_object_id(),
    });
    let ptr = &mut *value as *mut Object;
    for entry in &mut value.interfaces {
        entry.object = ptr.cast();
    }
    Box::into_raw(value)
}
pub(super) fn is_live(ptr: *mut Object, state: &Published) -> bool {
    // SAFETY: registry owns a strong reference until the check ends.
    unsafe { ptr.as_ref() }.is_some_and(|object| state.resolve(&object.ticket).is_some())
}

#[cfg(feature = "t34-native-trace")]
fn trace_context_from(object: &Object, argument: i64) -> native_trace::Context {
    native_trace::Context {
        object: object.trace_id,
        serial: object.ticket.serial,
        hwnd: object.bridge.hwnd,
        owner_tid: object.bridge.thread,
        argument,
    }
}

#[cfg(feature = "t34-native-trace")]
pub(super) fn trace_context(p: *mut Interface, argument: i64) -> native_trace::Context {
    object(p).map_or_else(native_trace::Context::default, |o| {
        trace_context_from(o, argument)
    })
}

pub(super) fn interface(ptr: *mut Object, slot: usize) -> *mut Interface {
    // SAFETY: the registry holds one owning COM reference until retirement.
    unsafe { std::ptr::addr_of_mut!((*ptr).interfaces[slot]) }
}
pub(super) fn retain(ptr: *mut Object, slot: usize) -> *mut Interface {
    let p = interface(ptr, slot);
    add(p);
    p
}
pub(super) fn disconnect_owner(ptr: *mut Object) {
    // SAFETY: the registry holds a strong reference throughout the call.
    // The STA pump has unwound; no App or state lock is held.
    let Some(o) = (unsafe { ptr.as_ref() }) else {
        return;
    };
    o.disconnecting.store(true, Ordering::Release);
    #[cfg(feature = "t34-native-trace")]
    let trace = native_trace::Span::begin(native_trace::Site::Disconnect, trace_context_from(o, 0));
    let result = unsafe { UiaDisconnectProvider(interface(ptr, SIMPLE_SLOT)) };
    #[cfg(feature = "t34-native-trace")]
    trace.finish(i64::from(result), -1, 0);
    o.disconnecting.store(false, Ordering::Release);
    if let Some(trace) = &o.bridge.ci_lifetime {
        if result < 0 {
            trace.disconnect_failed.fetch_add(1, Ordering::Relaxed);
            trace.last_disconnect_error.store(result, Ordering::Relaxed);
        } else {
            trace.disconnected.fetch_add(1, Ordering::Relaxed);
        }
    }
    release_owner(ptr);
}

pub(super) fn release_owner(ptr: *mut Object) {
    release(interface(ptr, 0));
}
pub(super) fn release_interface(ptr: *mut Interface) {
    release(ptr);
}
extern "system" fn add(p: *mut Interface) -> u32 {
    let Some(o) = object(p) else {
        return 0;
    };
    #[cfg(feature = "t34-native-trace")]
    let trace = native_trace::Span::begin(native_trace::Site::AddRef, trace_context_from(o, 0));
    let previous = o.references.fetch_add(1, Ordering::Relaxed);
    let current = previous + 1;
    #[cfg(feature = "t34-native-trace")]
    trace.finish(i64::from(current), i64::from(previous), 0);
    current
}
extern "system" fn release(p: *mut Interface) -> u32 {
    let Some(o) = object(p) else {
        return 0;
    };
    // All diagnostic scalar context is copied while the caller's reference is
    // still live. A final Release below can destroy both Object and Bridge.
    #[cfg(feature = "t34-native-trace")]
    let trace = native_trace::Span::begin(native_trace::Site::Release, trace_context_from(o, 0));
    let previous = o.references.fetch_sub(1, Ordering::Release);
    let left = previous - 1;
    if left == 0 {
        std::sync::atomic::fence(Ordering::Acquire);
        if let Some(trace) = &o.bridge.ci_lifetime {
            trace.dropped.fetch_add(1, Ordering::Relaxed);
        }
        // SAFETY: this was the final strong COM reference. All fields contain
        // owned data; destruction needs neither the window nor the STA.
        unsafe {
            drop(Box::from_raw((*p).object.cast::<Object>()));
        }
    }
    #[cfg(feature = "t34-native-trace")]
    trace.finish(i64::from(left), i64::from(previous), 0);
    left
}
extern "system" fn query(p: *mut Interface, id: *const Guid, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if out.is_null() || id.is_null() {
            return POINTER;
        }
        // SAFETY: validated COM output and GUID pointers are valid for this call.
        unsafe {
            *out = null_mut();
        }
        let Some(o) = object(p) else {
            return POINTER;
        };
        #[cfg(feature = "t34-native-trace")]
        let trace = native_trace::Span::begin(native_trace::Site::Query, trace_context_from(o, 0));
        let id = unsafe { *id };
        let slot = if id == UNKNOWN || id == SIMPLE {
            0
        } else if id == FRAGMENT {
            1
        } else if id == ROOT {
            2
        } else if id == INVOKE {
            3
        } else if id == TOGGLE {
            4
        } else if id == VALUE {
            5
        } else if id == RANGE {
            6
        } else if id == SELECTION {
            7
        } else if id == SELECTION_ITEM {
            8
        } else if id == SCROLL {
            9
        } else if id == SCROLL_ITEM {
            10
        } else if id == TEXT {
            11
        } else {
            #[cfg(feature = "t34-native-trace")]
            trace.finish(i64::from(NO_INTERFACE), -1, 0);
            return NO_INTERFACE;
        };
        if o.mask & (1 << slot) == 0 {
            #[cfg(feature = "t34-native-trace")]
            trace.finish(i64::from(NO_INTERFACE), -1, 0);
            return NO_INTERFACE;
        }
        let target = (&o.interfaces[slot] as *const Interface).cast_mut();
        add(target);
        unsafe {
            *out = target.cast();
        }
        #[cfg(feature = "t34-native-trace")]
        trace.finish(i64::from(OK), -1, 1);
        OK
    })
}
const fn unknown() -> UnknownVtable {
    UnknownVtable {
        query,
        add,
        release,
    }
}
fn write<T>(out: *mut T, value: T) -> Hr {
    if out.is_null() {
        POINTER
    } else {
        // SAFETY: every caller uses the declared COM [out] parameter type.
        unsafe {
            out.write(value);
        }
        OK
    }
}
extern "system" fn options(p: *mut Interface, out: *mut i32) -> Hr {
    protect(|| match identity(p) {
        Ok(_) => write(out, 2 | 0x20),
        Err(e) => e,
    })
}
extern "system" fn pattern(p: *mut Interface, pattern: i32, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let o = match on_owner_thread(p) {
            Ok(o) => o,
            Err(e) => return e,
        };
        if o.bridge.lock().resolve(&o.ticket).is_none() {
            return UNAVAILABLE;
        }
        let slot = match pattern {
            10000 => INVOKE_SLOT,
            10001 => SELECTION_SLOT,
            10002 => VALUE_SLOT,
            10003 => RANGE_SLOT,
            10004 => SCROLL_SLOT,
            10010 => ITEM_SLOT,
            10015 => TOGGLE_SLOT,
            10017 => SCROLL_ITEM_SLOT,
            10014 => TEXT_SLOT,
            _ => return OK,
        };
        if o.mask & (1 << slot) != 0 {
            let target = (&o.interfaces[slot] as *const Interface).cast_mut();
            add(target);
            write(out, target);
        }
        OK
    })
}
pub(super) fn property_value(node: &Node, property: i32, hwnd: Handle) -> Result<Variant, Hr> {
    let value = match property {
        30002 => Variant::integer(std::process::id() as i32),
        30003 => Variant::integer(node.role.control_type()),
        30005 => Variant::string(&node.name)?,
        30007 => Variant::string(&node.shortcut)?,
        30008 => Variant::boolean(node.focused),
        30009 => Variant::boolean(node.focusable),
        30010 => Variant::boolean(node.enabled),
        30011 => Variant::string(&node.id)?,
        30012 => Variant::string("Pianino.Semantic")?,
        30013 => Variant::string(&node.help)?,
        30016 | 30017 => Variant::boolean(true),
        30019 => Variant::boolean(false),
        30020 => Variant::integer(if node.id == "pianino.studio" {
            hwnd as i32
        } else {
            0
        }),
        30022 => Variant::boolean(node.offscreen),
        30024 => Variant::string("Pianino.Win32")?,
        30031 => Variant::boolean(node.invoke),
        30033 => Variant::boolean(node.range.is_some()),
        30034 => Variant::boolean(node.scroll.is_some()),
        30035 => Variant::boolean(node.scroll_item),
        30036 => Variant::boolean(node.selected.is_some()),
        30037 => Variant::boolean(node.role == Role::List),
        30040 => Variant::boolean(node.text.is_some()),
        30041 => Variant::boolean(node.toggle.is_some()),
        30043 => Variant::boolean(node.value.is_some()),
        30045 if node.value.is_some() => Variant::string(node.value.as_deref().unwrap())?,
        30046 | 30048 => Variant::boolean(node.read_only),
        30047 | 30049..=30052 if node.range.is_some() => {
            let r = node.range.unwrap();
            Variant::number(match property {
                30047 => r.value,
                30049 => r.min,
                30050 => r.max,
                30051 => r.step * 5.,
                _ => r.step,
            })
        }
        30053..=30058 if node.scroll.is_some() => {
            let scroll = node.scroll.unwrap();
            match property {
                30053 => Variant::number(-1.),
                30054 => Variant::number(100.),
                30055 => Variant::number(scroll.percent()),
                30056 => Variant::number(scroll.view_size()),
                30057 => Variant::boolean(false),
                _ => Variant::boolean(scroll.scrollable()),
            }
        }
        30060 => Variant::boolean(node.multiple),
        30061 => Variant::boolean(node.selection_required),
        30079 if node.selected.is_some() => Variant::boolean(node.selected.unwrap()),
        30086 if node.toggle.is_some() => Variant::integer(i32::from(node.toggle.unwrap())),
        _ => Variant::default(),
    };
    Ok(value)
}
extern "system" fn property(p: *mut Interface, id: i32, out: *mut Variant) -> Hr {
    protect(|| {
        if write(out, Variant::default()) < 0 {
            return POINTER;
        }
        // Only immutable window identity is exposed during cleanup.
        if id == 30020 {
            let o = match identity(p) {
                Ok(v) => v,
                Err(e) => return e,
            };
            return write(
                out,
                Variant::integer(if o.ticket.id == "pianino.studio" {
                    o.bridge.hwnd as i32
                } else {
                    0
                }),
            );
        }
        let o = match on_owner_thread(p) {
            Ok(o) => o,
            Err(e) => return e,
        };
        let state = o.bridge.lock();
        let Some(node) = state.resolve(&o.ticket) else {
            return UNAVAILABLE;
        };
        // Read only the requested property, rather than cloning all text,
        // help, ranges and document data on every UIA query.
        let value = if o.bridge.hwnd == 0 {
            property_value(node, id, o.bridge.hwnd)
        } else {
            let hwnd = o.bridge.hwnd;
            match id {
                30008 => Ok(Variant::boolean(
                    node.focused
                        && unsafe { ffi::GetFocus() == hwnd && ffi::GetForegroundWindow() == hwnd },
                )),
                30010 => Ok(Variant::boolean(
                    node.enabled && unsafe { ffi::IsWindowEnabled(hwnd) != 0 },
                )),
                30022 => Ok(Variant::boolean(
                    node.offscreen
                        || unsafe { ffi::IsIconic(hwnd) != 0 || ffi::IsWindowVisible(hwnd) == 0 },
                )),
                _ => property_value(node, id, hwnd),
            }
        };
        match value {
            Ok(v) => write(out, v),
            Err(e) => e,
        }
    })
}
extern "system" fn host(p: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let o = match identity(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if o.ticket.id == "pianino.studio" {
            #[cfg(feature = "t34-native-trace")]
            let trace =
                native_trace::Span::begin(native_trace::Site::Host, trace_context_from(o, 0));
            // SAFETY: original owner HWND; UIA owns the returned ref.
            let result = unsafe { UiaHostProviderFromHwnd(o.bridge.hwnd, out) };
            #[cfg(feature = "t34-native-trace")]
            trace.finish(
                i64::from(result),
                -1,
                i64::from(unsafe { !(*out).is_null() }),
            );
            result
        } else {
            OK
        }
    })
}
extern "system" fn navigate(p: *mut Interface, direction: i32, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        if !(0..=4).contains(&direction) {
            return INVALID_ARGUMENT;
        }
        let o = match on_owner_thread(p) {
            Ok(o) => o,
            Err(e) => return e,
        };
        if o.bridge.lock().resolve(&o.ticket).is_none() {
            return UNAVAILABLE;
        }
        write(
            out,
            super::reference_from(&o.bridge, FRAGMENT_SLOT, |state| {
                state.related_node(&o.ticket, direction as usize)
            }),
        )
    })
}
extern "system" fn runtime_id(p: *mut Interface, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let o = match identity(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if o.ticket.id == "pianino.studio" {
            return OK;
        }
        // SAFETY: the created VT_I4 array copies these two local scalar elements.
        unsafe {
            let array = SafeArrayCreateVector(3, 0, 2);
            if array.is_null() {
                return OUT_OF_MEMORY;
            }
            for (i, value) in [3, o.ticket.serial as i32].iter().enumerate() {
                let hr = SafeArrayPutElement(array, &(i as i32), (value as *const i32).cast());
                if hr < 0 {
                    SafeArrayDestroy(array);
                    return hr;
                }
            }
            write(out, array)
        }
    })
}
extern "system" fn bounds(p: *mut Interface, out: *mut Bounds) -> Hr {
    protect(|| {
        let o = match on_owner_thread(p) {
            Ok(o) => o,
            Err(e) => return e,
        };
        let state = o.bridge.lock();
        match state.resolve(&o.ticket) {
            Some(n) => write(out, n.bounds),
            None => UNAVAILABLE,
        }
    })
}
extern "system" fn embedded(p: *mut Interface, out: *mut *mut c_void) -> Hr {
    protect(|| match current(p) {
        Ok(_) => write(out, null_mut()),
        Err(e) => e,
    })
}
extern "system" fn fragment_root(p: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match identity(p) {
            Ok(o) => write(
                out,
                super::reference_from(&o.bridge, ROOT_SLOT, |state| {
                    state.lookup_node("pianino.studio")
                }),
            ),
            Err(e) => e,
        }
    })
}
extern "system" fn point(p: *mut Interface, x: f64, y: f64, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let o = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        write(
            out,
            super::reference_from(&o.bridge, FRAGMENT_SLOT, |state| {
                state.resolve(&o.ticket)?;
                let n = state
                    .scene()
                    .nodes
                    .iter()
                    .filter(|n| !n.offscreen && n.bounds.contains(x, y))
                    .min_by(|a, b| {
                        (!a.focusable).cmp(&(!b.focusable)).then_with(|| {
                            (a.bounds.width * a.bounds.height)
                                .total_cmp(&(b.bounds.width * b.bounds.height))
                        })
                    })?;
                state.lookup_node(&n.id)
            }),
        )
    })
}
extern "system" fn get_focus(p: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let o = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        if unsafe {
            ffi::GetFocus() != o.bridge.hwnd || ffi::GetForegroundWindow() != o.bridge.hwnd
        } {
            return OK;
        }
        write(
            out,
            super::reference_from(&o.bridge, FRAGMENT_SLOT, |state| {
                state.resolve(&o.ticket)?;
                state.lookup_node(state.scene().focus()?)
            }),
        )
    })
}
fn operation(p: *mut Interface, op: actions::Operation) -> Hr {
    protect(|| {
        let (o, node) = match live(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        o.bridge.record_callback(&o.ticket, &op);
        let hr = actions::allowed(&node, &op);
        if hr < 0 {
            return hr;
        }
        super::request(&o.bridge, o.ticket.clone(), op)
    })
}
extern "system" fn set_focus(p: *mut Interface) -> Hr {
    operation(p, actions::Operation::Focus)
}
extern "system" fn invoke(p: *mut Interface) -> Hr {
    operation(p, actions::Operation::Invoke)
}
extern "system" fn toggle(p: *mut Interface) -> Hr {
    operation(p, actions::Operation::Toggle)
}
extern "system" fn select(p: *mut Interface) -> Hr {
    operation(p, actions::Operation::Select(0))
}
extern "system" fn select_add(p: *mut Interface) -> Hr {
    operation(p, actions::Operation::Select(1))
}
extern "system" fn select_remove(p: *mut Interface) -> Hr {
    operation(p, actions::Operation::Select(2))
}
extern "system" fn set_range(p: *mut Interface, value: f64) -> Hr {
    operation(p, actions::Operation::Range(value))
}
extern "system" fn scroll(p: *mut Interface, horizontal: i32, vertical: i32) -> Hr {
    operation(p, actions::Operation::ScrollAmount(horizontal, vertical))
}
extern "system" fn scroll_percent(p: *mut Interface, horizontal: f64, vertical: f64) -> Hr {
    operation(p, actions::Operation::ScrollPercent(horizontal, vertical))
}
extern "system" fn scroll_into_view(p: *mut Interface) -> Hr {
    operation(p, actions::Operation::ScrollIntoView)
}
extern "system" fn set_value(p: *mut Interface, value: *const u16) -> Hr {
    protect(|| {
        if value.is_null() {
            return POINTER;
        }
        let mut units = Vec::new();
        // SAFETY: IValueProvider supplies a NUL-terminated LPCWSTR. Bound all
        // accepted text before allocation/dispatch; the pointer is never retained.
        unsafe {
            for i in 0..=1120 {
                let unit = *value.add(i);
                if unit == 0 {
                    let Ok(text) = String::from_utf16(&units) else {
                        return INVALID_ARGUMENT;
                    };
                    return operation(p, actions::Operation::Value(text));
                }
                units.push(unit);
            }
        }
        INVALID_ARGUMENT
    })
}
extern "system" fn get_value(p: *mut Interface, out: *mut *mut u16) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        match read_node(p, |n| {
            Variant::string(n.value.as_deref().ok_or(NOT_SUPPORTED)?)
        }) {
            Ok(v) => unsafe { write(out, v.data.pointer.cast()) },
            Err(e) => e,
        }
    })
}
macro_rules! int_property {
    ($name:ident,$value:expr) => {
        extern "system" fn $name(p: *mut Interface, out: *mut i32) -> Hr {
            protect(|| match read_node(p, |node| Ok(($value)(node))) {
                Ok(value) => write(out, value),
                Err(e) => e,
            })
        }
    };
}
int_property!(toggle_state, |n: &Node| i32::from(
    n.toggle.unwrap_or(false)
));
int_property!(read_only, |n: &Node| i32::from(n.read_only));
int_property!(multiple, |n: &Node| i32::from(n.multiple));
int_property!(required, |n: &Node| i32::from(n.selection_required));
int_property!(is_selected, |n: &Node| i32::from(
    n.selected.unwrap_or(false)
));
int_property!(scroll_horizontal, |_: &Node| 0);
int_property!(scroll_vertical, |n: &Node| i32::from(
    n.scroll.is_some_and(|s| s.scrollable())
));
macro_rules! number_property {
    ($name:ident,$value:expr) => {
        extern "system" fn $name(p: *mut Interface, out: *mut f64) -> Hr {
            protect(
                || match read_node(p, |node| node.range.map($value).ok_or(NOT_SUPPORTED)) {
                    Ok(value) => write(out, value),
                    Err(e) => e,
                },
            )
        }
    };
}
number_property!(range_value, |r: crate::accessibility::Range| r.value);
number_property!(range_min, |r: crate::accessibility::Range| r.min);
number_property!(range_max, |r: crate::accessibility::Range| r.max);
number_property!(range_large, |r: crate::accessibility::Range| r.step * 5.);
number_property!(range_small, |r: crate::accessibility::Range| r.step);
macro_rules! scroll_property {
    ($name:ident,$value:expr) => {
        extern "system" fn $name(p: *mut Interface, out: *mut f64) -> Hr {
            protect(
                || match read_node(p, |node| node.scroll.map($value).ok_or(NOT_SUPPORTED)) {
                    Ok(value) => write(out, value),
                    Err(e) => e,
                },
            )
        }
    };
}
scroll_property!(
    scroll_horizontal_percent,
    |_: crate::accessibility::Scroll| -1.
);
scroll_property!(
    scroll_vertical_percent,
    |s: crate::accessibility::Scroll| s.percent()
);
scroll_property!(scroll_horizontal_size, |_: crate::accessibility::Scroll| {
    100.
});
scroll_property!(scroll_vertical_size, |s: crate::accessibility::Scroll| s
    .view_size());
extern "system" fn selection(p: *mut Interface, out: *mut *mut c_void) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let o = match on_owner_thread(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        let Some(tickets) = o.bridge.lock().selected_children(&o.ticket) else {
            return UNAVAILABLE;
        };
        // SAFETY: VT_UNKNOWN SAFEARRAY takes its own AddRef for each inserted
        // interface. Release our temporary references after each insertion.
        unsafe {
            let array = SafeArrayCreateVector(13, 0, tickets.len() as u32);
            if array.is_null() {
                return OUT_OF_MEMORY;
            }
            for (index, ticket) in tickets.iter().enumerate() {
                let value = super::reference(&o.bridge, ticket, SIMPLE_SLOT);
                if value.is_null() {
                    SafeArrayDestroy(array);
                    return UNAVAILABLE;
                }
                let hr = SafeArrayPutElement(array, &(index as i32), value.cast());
                release(value);
                if hr < 0 {
                    SafeArrayDestroy(array);
                    return hr;
                }
            }
            write(out, array)
        }
    })
}
extern "system" fn selection_container(p: *mut Interface, out: *mut *mut Interface) -> Hr {
    protect(|| {
        if write(out, null_mut()) < 0 {
            return POINTER;
        }
        let o = match current(p) {
            Ok(v) => v,
            Err(e) => return e,
        };
        write(
            out,
            super::reference_from(&o.bridge, SIMPLE_SLOT, |state| {
                state.related_node(&o.ticket, 0)
            }),
        )
    })
}

static SIMPLE_VT: SimpleVtable = SimpleVtable {
    unknown: unknown(),
    options,
    pattern,
    property,
    host,
};
static FRAGMENT_VT: FragmentVtable = FragmentVtable {
    unknown: unknown(),
    navigate,
    runtime_id,
    bounds,
    embedded,
    focus: set_focus,
    root: fragment_root,
};
static ROOT_VT: RootVtable = RootVtable {
    unknown: unknown(),
    point,
    focus: get_focus,
};
static INVOKE_VT: InvokeVtable = InvokeVtable {
    unknown: unknown(),
    invoke,
};
static TOGGLE_VT: ToggleVtable = ToggleVtable {
    unknown: unknown(),
    toggle,
    state: toggle_state,
};
static VALUE_VT: ValueVtable = ValueVtable {
    unknown: unknown(),
    set: set_value,
    get: get_value,
    read_only,
};
static RANGE_VT: RangeVtable = RangeVtable {
    unknown: unknown(),
    set: set_range,
    value: range_value,
    read_only,
    max: range_max,
    min: range_min,
    large: range_large,
    small: range_small,
};
static SELECTION_VT: SelectionVtable = SelectionVtable {
    unknown: unknown(),
    get: selection,
    multiple,
    required,
};
static ITEM_VT: SelectionItemVtable = SelectionItemVtable {
    unknown: unknown(),
    select,
    add: select_add,
    remove: select_remove,
    selected: is_selected,
    container: selection_container,
};
static SCROLL_VT: ScrollVtable = ScrollVtable {
    unknown: unknown(),
    scroll,
    percent: scroll_percent,
    horizontal_percent: scroll_horizontal_percent,
    vertical_percent: scroll_vertical_percent,
    horizontal_size: scroll_horizontal_size,
    vertical_size: scroll_vertical_size,
    horizontal: scroll_horizontal,
    vertical: scroll_vertical,
};
static SCROLL_ITEM_VT: ScrollItemVtable = ScrollItemVtable {
    unknown: unknown(),
    into_view: scroll_into_view,
};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automation_abi_layout_matches_win64() {
        assert_eq!(std::mem::size_of::<Guid>(), 16);
        assert_eq!(std::mem::size_of::<Bounds>(), 32);
        assert_eq!(
            std::mem::size_of::<Variant>(),
            if cfg!(target_pointer_width = "64") {
                24
            } else {
                16
            }
        );
        assert_eq!(
            std::mem::size_of::<SimpleVtable>(),
            std::mem::size_of::<usize>() * 7
        );
        assert_eq!(
            std::mem::size_of::<FragmentVtable>(),
            std::mem::size_of::<usize>() * 9
        );
        assert_eq!(
            std::mem::size_of::<RootVtable>(),
            std::mem::size_of::<usize>() * 5
        );
        assert_eq!(
            std::mem::size_of::<ScrollVtable>(),
            std::mem::size_of::<usize>() * 11
        );
        assert_eq!(
            std::mem::size_of::<ScrollItemVtable>(),
            std::mem::size_of::<usize>() * 4
        );
    }
    fn fixture() -> (Arc<Bridge>, Ticket, Node) {
        let node = Node::button(
            "home.open",
            "Открыть композицию",
            Bounds {
                x: 10.,
                y: 20.,
                width: 100.,
                height: 30.,
            },
        );
        fixture_node(node)
    }
    fn fixture_node(node: Node) -> (Arc<Bridge>, Ticket, Node) {
        let mut state = Published::default();
        assert!(state.publish(crate::accessibility::Scene {
            context: "home".into(),
            nodes: vec![
                Node::new("pianino.studio", "Студия", Role::Pane, Bounds::default()),
                node.clone()
            ]
        }));
        let ticket = state.ticket(&node.id).unwrap();
        (
            Arc::new(Bridge {
                hwnd: 0,
                thread: unsafe { ffi::GetCurrentThreadId() },
                state: Mutex::new(state),
                ci_callbacks: None,
                ci_lifetime: None,
            }),
            ticket,
            node,
        )
    }
    #[test]
    fn native_scalar_reads_keep_exact_values_and_refuse_stale_owner() {
        let mut node = Node::new("read.value", "Value", Role::Slider, Bounds::default());
        node.help = "h".repeat(32_768);
        node.identity = "i".repeat(32_768);
        node.range = Some(crate::accessibility::Range {
            value: 4.,
            min: 0.,
            max: 10.,
            step: 1.,
        });
        let (bridge, ticket, node) = fixture_node(node);
        let p = create(bridge.clone(), ticket, &node);
        let simple = interface(p, SIMPLE_SLOT);
        let mut number = -1.;
        let mut flag = -1;
        assert_eq!(range_value(simple, &mut number), OK);
        assert_eq!(number, 4.);
        assert_eq!(read_only(simple, &mut flag), OK);
        assert_eq!(flag, 0);
        let mut next = bridge.lock().scene().clone();
        next.nodes[1].range.as_mut().unwrap().value = 7.;
        next.nodes[1].read_only = true;
        assert!(bridge.lock().publish(next));
        assert_eq!(range_value(simple, &mut number), OK);
        assert_eq!(number, 7.);
        assert_eq!(read_only(simple, &mut flag), OK);
        assert_eq!(flag, 1);
        bridge.lock().close();
        assert_eq!(range_value(simple, &mut number), UNAVAILABLE);
        assert_eq!(read_only(simple, &mut flag), UNAVAILABLE);
        release_owner(p);
    }

    #[test]
    #[ignore = "explicit native scalar callback component comparison"]
    fn measured_scalar_reads_without_node_copy() {
        use std::{hint::black_box, time::Instant};
        let mut node = Node::new("read.large", "Value", Role::Slider, Bounds::default());
        node.help = "h".repeat(32_768);
        node.identity = "i".repeat(32_768);
        node.value = Some("v".repeat(128_000));
        node.range = Some(crate::accessibility::Range {
            value: 4.,
            min: 0.,
            max: 10.,
            step: 1.,
        });
        let (bridge, ticket, node) = fixture_node(node);
        let p = create(bridge, ticket, &node);
        let simple = interface(p, SIMPLE_SLOT);
        for round in 0..5 {
            let reference = || {
                let start = Instant::now();
                for _ in 0..10_000 {
                    let (_, node) = live(simple).unwrap();
                    assert_eq!(black_box(node).range.unwrap().value, 4.);
                }
                start.elapsed().as_nanos()
            };
            let candidate = || {
                let start = Instant::now();
                for _ in 0..10_000 {
                    let mut value = 0.;
                    assert_eq!(range_value(simple, &mut value), OK);
                    assert_eq!(black_box(value), 4.);
                }
                start.elapsed().as_nanos()
            };
            let (a, b) = if round % 2 == 0 {
                (reference(), candidate())
            } else {
                let b = candidate();
                (reference(), b)
            };
            eprintln!(
                "PN_UIA_SCALAR_PAIR round={round} reference_ns={a} borrowed_ns={b} exact=true"
            );
        }
        release_owner(p);
    }

    #[test]
    fn native_pattern_change_revokes_old_com_provider() {
        let (bridge, ticket, node) = fixture();
        let old = create(bridge.clone(), ticket.clone(), &node);
        let old_simple = interface(old, SIMPLE_SLOT);
        let mut out = null_mut();
        assert_eq!(pattern(old_simple, 10015, &mut out), OK);
        assert!(out.is_null());
        let mut changed = node.clone();
        changed.toggle = Some(false);
        let new_ticket = {
            let mut state = bridge.lock();
            let mut scene = state.scene().clone();
            scene.nodes[1] = changed.clone();
            assert!(state.publish(scene));
            state.ticket(&changed.id).unwrap()
        };
        assert_ne!(ticket, new_ticket);
        assert_eq!(pattern(old_simple, 10015, &mut out), UNAVAILABLE);
        assert!(out.is_null());
        let current = create(bridge.clone(), new_ticket, &changed);
        assert_eq!(
            pattern(interface(current, SIMPLE_SLOT), 10015, &mut out),
            OK
        );
        assert!(!out.is_null());
        release_interface(out);
        release_owner(current);
        release_owner(old);
    }

    #[test]
    fn ci_versions_trace_records_real_callbacks_and_excludes_stale_objects() {
        let mut node = Node::new(
            "versions.item.test",
            "Версия",
            Role::ListItem,
            Bounds::default(),
        );
        node.selected = Some(false);
        node.focusable = true;
        let (mut bridge, ticket, node) = fixture_node(node);
        Arc::get_mut(&mut bridge).unwrap().ci_callbacks =
            Some(Mutex::new(CallbackTrace::default()));
        let p = create(bridge.clone(), ticket.clone(), &node);
        let item = interface(p, ITEM_SLOT);
        assert_eq!(set_focus(interface(p, FRAGMENT_SLOT)), UNAVAILABLE);
        assert_eq!((ITEM_VT.select)(item), UNAVAILABLE);
        assert_eq!((ITEM_VT.add)(item), UNAVAILABLE);
        assert_eq!((ITEM_VT.remove)(item), UNAVAILABLE);
        let trace = bridge.ci_callbacks.as_ref().unwrap();
        {
            let read = trace.lock().unwrap();
            assert_eq!(read.counts, [1; 4]);
            assert_eq!(read.metric(735), 4);
            assert_eq!(read.metric(736), ticket.serial as isize);
            assert_eq!(read.metric(737), 0);
        }
        bridge.lock().close();
        assert_eq!((ITEM_VT.add)(item), UNAVAILABLE);
        assert_eq!(set_focus(interface(p, FRAGMENT_SLOT)), UNAVAILABLE);
        assert_eq!(trace.lock().unwrap().counts, [1; 4]);
        for _ in 0..1024 {
            trace.lock().unwrap().record(1, ticket.serial);
        }
        assert_eq!(trace.lock().unwrap().counts.iter().sum::<u32>(), 1024);
        assert_eq!(trace.lock().unwrap().metric(737), 1);
        release_owner(p);
    }
    #[test]
    fn required_selection_is_typed_dynamic_and_matches_both_native_properties() {
        let mut node = Node::new("versions.list", "Версии", Role::List, Bounds::default());
        node.selection_required = true;
        let (bridge, ticket, node) = fixture_node(node);
        let p = create(bridge.clone(), ticket, &node);
        let simple = interface(p, SIMPLE_SLOT);
        let mut required_value = -1;
        assert_eq!(required(simple, &mut required_value), OK);
        assert_eq!(required_value, 1);
        let value = property_value(&node, 30061, 0).unwrap();
        assert_eq!(value.vt, 11);
        assert_eq!(unsafe { value.data.boolean }, -1);
        let mut next = bridge.lock().scene().clone();
        next.nodes[1].selection_required = false;
        bridge.lock().publish(next.clone());
        assert_eq!(required(simple, &mut required_value), OK);
        assert_eq!(required_value, 0);
        assert_eq!(
            unsafe {
                property_value(&next.nodes[1], 30061, 0)
                    .unwrap()
                    .data
                    .boolean
            },
            0
        );
        bridge.lock().close();
        assert_eq!(required(simple, &mut required_value), UNAVAILABLE);
        release_owner(p);
    }
    #[test]
    fn scroll_interfaces_properties_and_stale_callbacks_match_native_contract() {
        let mut node = Node::new("source.notes", "Ноты", Role::List, Bounds::default());
        node.scroll = Some(crate::accessibility::Scroll::new(4, 4, 12));
        let (bridge, ticket, node) = fixture_node(node);
        let p = create(bridge.clone(), ticket, &node);
        let simple = interface(p, SIMPLE_SLOT);
        let mut pattern_pointer = null_mut();
        assert_eq!(pattern(simple, 10004, &mut pattern_pointer), OK);
        assert_eq!(pattern_pointer, interface(p, SCROLL_SLOT));
        let mut identity = null_mut();
        assert_eq!(query(pattern_pointer, &UNKNOWN, &mut identity), OK);
        assert_eq!(identity, simple.cast());
        release_interface(identity.cast());
        release_interface(pattern_pointer);
        let mut queried = null_mut();
        assert_eq!(query(simple, &SCROLL, &mut queried), OK);
        assert_eq!(queried, interface(p, SCROLL_SLOT).cast());
        release_interface(queried.cast());
        let mut number = 0.;
        assert_eq!(scroll_vertical_percent(simple, &mut number), OK);
        assert_eq!(number, 50.);
        for (property, expected) in [
            (30053, -1.),
            (30054, 100.),
            (30055, 50.),
            (30056, 100. / 3.),
        ] {
            let value = property_value(&node, property, 0).unwrap();
            assert_eq!(value.vt, 5);
            assert!((unsafe { value.data.number } - expected).abs() < 0.000001);
        }
        assert_eq!(scroll_percent(simple, -1., f64::NAN), INVALID_ARGUMENT);
        assert_eq!(scroll_percent(simple, 0., 50.), INVALID_OPERATION);
        assert_eq!(scroll(simple, 2, 9), INVALID_ARGUMENT);
        assert_eq!(scroll(simple, 3, 2), INVALID_OPERATION);
        let mut next = bridge.lock().scene().clone();
        next.context = "replacement-source".into();
        bridge.lock().publish(next);
        assert_eq!(scroll_vertical_percent(simple, &mut number), UNAVAILABLE);
        assert_eq!(scroll_percent(simple, -1., 50.), UNAVAILABLE);
        assert_eq!(scroll(simple, 2, 3), UNAVAILABLE);
        release_owner(p);

        let mut node = Node::button("source.note.0.0", "Нота", Bounds::default());
        node.scroll_item = true;
        node.offscreen = true;
        let (bridge, ticket, node) = fixture_node(node);
        let p = create(bridge.clone(), ticket, &node);
        let simple = interface(p, SIMPLE_SLOT);
        assert_eq!(pattern(simple, 10017, &mut pattern_pointer), OK);
        assert_eq!(pattern_pointer, interface(p, SCROLL_ITEM_SLOT));
        assert_eq!(query(simple, &SCROLL_ITEM, &mut queried), OK);
        release_interface(queried.cast());
        assert_eq!(
            actions::allowed(&node, &actions::Operation::ScrollIntoView),
            OK
        );
        assert_eq!(
            actions::allowed(&node, &actions::Operation::Focus),
            NOT_SUPPORTED
        );
        bridge.lock().close();
        assert_eq!(scroll_into_view(pattern_pointer), UNAVAILABLE);
        release_interface(pattern_pointer);
        release_owner(p);
    }
    #[test]
    fn all_interfaces_share_one_com_identity_and_retained_object_fails_after_close() {
        let (bridge, ticket, node) = fixture();
        let p = create(bridge.clone(), ticket, &node);
        let simple = interface(p, 0);
        let invoke = interface(p, INVOKE_SLOT);
        let (mut first, mut second) = (null_mut(), null_mut());
        assert_eq!(query(simple, &UNKNOWN, &mut first), OK);
        assert_eq!(query(invoke, &UNKNOWN, &mut second), OK);
        assert_eq!(first, second);
        release_interface(first.cast());
        release_interface(second.cast());
        let mut value = Variant::default();
        assert_eq!(property(simple, 30005, &mut value), OK);
        assert_eq!(value.vt, 8);
        unsafe {
            VariantClear(&mut value);
        }
        bridge.lock().close();
        assert_eq!(property(simple, 30005, &mut value), UNAVAILABLE);
        assert_eq!(invoke_action_for_test(invoke), UNAVAILABLE);
        release_owner(p);
    }
    fn invoke_action_for_test(p: *mut Interface) -> Hr {
        invoke(p)
    }
    #[test]
    fn retirement_identity_is_scoped_and_never_authorizes_actions() {
        let (bridge, ticket, node) = fixture();
        let p = create(bridge.clone(), ticket, &node);
        let simple = interface(p, SIMPLE_SLOT);
        let fragment = interface(p, FRAGMENT_SLOT);
        let mut before = null_mut();
        assert_eq!(runtime_id(fragment, &mut before), OK);
        assert!(!before.is_null());
        let mut flags = 0;
        assert_eq!(options(simple, &mut flags), OK);
        assert_eq!(flags, 2 | 0x20);
        bridge.lock().close();
        let mut after = null_mut();
        assert_eq!(runtime_id(fragment, &mut after), UNAVAILABLE);
        assert!(after.is_null());
        let o = unsafe { p.as_ref().unwrap() };
        o.disconnecting.store(true, Ordering::Release);
        assert_eq!(options(simple, &mut flags), OK);
        assert_eq!(runtime_id(fragment, &mut after), OK);
        assert!(!after.is_null());
        let mut window = Variant::default();
        assert_eq!(property(simple, 30020, &mut window), OK);
        assert_eq!(property(simple, 30005, &mut window), UNAVAILABLE);
        assert_eq!(invoke(interface(p, INVOKE_SLOT)), UNAVAILABLE);
        let mut rectangle = Bounds::default();
        assert_eq!(bounds(fragment, &mut rectangle), UNAVAILABLE);
        unsafe {
            SafeArrayDestroy(before);
            SafeArrayDestroy(after);
        }
        o.disconnecting.store(false, Ordering::Release);
        assert_eq!(options(simple, &mut flags), UNAVAILABLE);
        release_owner(p);
    }

    #[test]
    fn disabled_and_out_of_range_calls_never_enter_application_dispatch() {
        let (bridge, ticket, mut node) = fixture();
        node.enabled = false;
        let mut scene = bridge.lock().scene().clone();
        scene.nodes[1] = node.clone();
        assert!(bridge.lock().publish(scene));
        let p = create(bridge.clone(), ticket, &node);
        assert_eq!(invoke(interface(p, INVOKE_SLOT)), NOT_ENABLED);
        release_owner(p);
        let mut node = Node::new("volume", "Громкость", Role::Slider, Bounds::default());
        node.range = Some(crate::accessibility::Range {
            value: 50.,
            min: 0.,
            max: 100.,
            step: 1.,
        });
        assert_eq!(
            actions::allowed(&node, &actions::Operation::Range(f64::NAN)),
            INVALID_ARGUMENT
        );
        assert_eq!(
            actions::allowed(&node, &actions::Operation::Range(101.)),
            INVALID_ARGUMENT
        );
        assert_eq!(
            actions::allowed(&node, &actions::Operation::Value("text".into())),
            INVALID_OPERATION
        );
    }
    #[test]
    fn focus_cannot_report_success_without_a_native_owner_window() {
        let (bridge, ticket, node) = fixture();
        let p = create(bridge, ticket, &node);
        assert_eq!(set_focus(interface(p, FRAGMENT_SLOT)), UNAVAILABLE);
        release_owner(p);
    }
}
