//! Server-side UI Automation for the custom GDI client. The owner publishes
//! semantic snapshots after App's mutable borrow ends. COM never owns App.
//! Invoke posts an owned command; all writes revalidate the current snapshot.
mod actions;
mod ffi;
mod provider;
mod scene;
use super::*;
use crate::accessibility::{CaptureKind, CapturePolicy, EventValue, PollStamp, Published, Ticket};
use std::{
    collections::{BTreeMap, VecDeque},
    ptr::null_mut,
    sync::{Arc, Mutex, MutexGuard},
};
const WAKE: u32 = 0x81d0;

struct Bridge {
    hwnd: Handle,
    thread: u32,
    state: Mutex<Published>,
    ci_callbacks: Option<Mutex<CallbackTrace>>,
    ci_lifetime: Option<Lifetime>,
}

#[derive(Default)]
struct Lifetime {
    created: std::sync::atomic::AtomicUsize,
    dropped: std::sync::atomic::AtomicUsize,
    disconnected: std::sync::atomic::AtomicUsize,
    disconnect_failed: std::sync::atomic::AtomicUsize,
    last_disconnect_error: std::sync::atomic::AtomicI32,
    idle: std::sync::atomic::AtomicUsize,
    deferred: std::sync::atomic::AtomicUsize,
    wake_only: std::sync::atomic::AtomicUsize,
    batch: std::sync::atomic::AtomicUsize,
    listener: std::sync::atomic::AtomicUsize,
}

impl Lifetime {
    fn count(&self, key: usize) -> isize {
        use std::sync::atomic::Ordering::Relaxed;
        match key {
            984 => self.created.load(Relaxed) as isize,
            985 => self.dropped.load(Relaxed) as isize,
            986 => self.disconnected.load(Relaxed) as isize,
            987 => self.disconnect_failed.load(Relaxed) as isize,
            990 => self.last_disconnect_error.load(Relaxed) as isize,
            1004 => self.idle.load(Relaxed) as isize,
            1005 => self.deferred.load(Relaxed) as isize,
            1006 => self.wake_only.load(Relaxed) as isize,
            1007 => self.batch.load(Relaxed) as isize,
            1008 => self.listener.load(Relaxed) as isize,
            _ => -1,
        }
    }
}

#[derive(Default)]
struct CallbackTrace {
    counts: [u32; 4],
    last_kind: u32,
    last_serial: u32,
    overflow: bool,
}
impl CallbackTrace {
    fn record(&mut self, kind: usize, serial: u32) {
        if self.counts.iter().sum::<u32>() >= 1024 {
            self.overflow = true;
            return;
        }
        self.counts[kind] += 1;
        self.last_kind = kind as u32 + 1;
        self.last_serial = serial;
    }
    fn metric(&self, key: usize) -> isize {
        match key {
            730 => 1,
            731..=734 => self.counts[key - 731] as isize,
            735 => self.last_kind as isize,
            736 => self.last_serial as isize,
            737 => self.overflow as isize,
            _ => -1,
        }
    }
}
impl Bridge {
    fn lock(&self) -> MutexGuard<'_, Published> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn record_callback(&self, ticket: &Ticket, operation: &actions::Operation) {
        let Some(trace) = &self.ci_callbacks else {
            return;
        };
        if !ticket.id.starts_with("versions.item.") {
            return;
        }
        let kind = match operation {
            actions::Operation::Focus => 0,
            actions::Operation::Select(mode @ 0..=2) => *mode as usize + 1,
            _ => return,
        };
        trace
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .record(kind, ticket.serial);
    }
}
#[derive(Clone)]
enum Event {
    Structure,
    Focus(Ticket),
    Property(Ticket, Box<(EventValue, EventValue)>, i32),
    Invoked(Ticket),
    Selected(Ticket, bool),
    Text(Ticket, i32),
}
struct Request {
    ticket: Ticket,
    operation: actions::Operation,
    announced: bool,
}
struct Runtime {
    bridge: Arc<Bridge>,
    frame: scene::Frame,
    objects: BTreeMap<u32, *mut provider::Object>,
    retired: Vec<*mut provider::Object>,
    pending: VecDeque<Request>,
    events: Vec<Event>,
    focus: Option<Ticket>,
    capture: CapturePolicy,
}
thread_local! {static RUNTIME:RefCell<Option<Runtime>>=const{RefCell::new(None)};}
/// A skipped paint/hover/CI read has no new semantic data to publish.
pub struct Frame(Option<scene::Frame>);

/// Read-only diagnostics for --ci. Counts actual live provider callbacks;
/// normal application instances allocate no trace and expose no metric route.
pub(super) fn ci_lifetime_metric(key: usize) -> isize {
    RUNTIME.with(|slot| {
        let Ok(owner) = slot.try_borrow() else {
            return -1;
        };
        let Some(r) = owner.as_ref() else {
            return -1;
        };
        let Some(trace) = &r.bridge.ci_lifetime else {
            return -1;
        };
        match key {
            988 => r.objects.len() as isize,
            989 => r.retired.len() as isize,
            _ => trace.count(key),
        }
    })
}

pub(super) fn ci_callback_metric(key: usize) -> isize {
    RUNTIME.with(|slot| {
        let Ok(owner) = slot.try_borrow() else {
            return -1;
        };
        let Some(trace) = owner.as_ref().and_then(|r| r.bridge.ci_callbacks.as_ref()) else {
            return -1;
        };
        trace.lock().unwrap_or_else(|p| p.into_inner()).metric(key)
    })
}

fn poll_stamp(hwnd: Handle, app: &App) -> PollStamp {
    PollStamp {
        phase: app.state as u8,
        volume: app.player.volume(),
        focused: app.focused,
        // SAFETY: both queries read window ownership on the current UI thread.
        native_focused: unsafe { ffi::GetFocus() == hwnd && ffi::GetForegroundWindow() == hwnd },
        loading: app.loading.active(),
        hud_error: app.hud_error.clone(),
        audition: app
            .audition
            .as_ref()
            .map(|(which, player)| (*which, player.read().0 as u8)),
        source_message: app.book.message,
        source_error: app.book.error,
        source_export_note: app.book.export_note.clone(),
        ready_has_position: app.state == Phase::Ready && app.frame > 0,
        review_revision: app
            .practice
            .as_ref()
            .map(|t| (t.reviews.owner, t.reviews.revision)),
    }
}

pub fn capture(hwnd: Handle, app: &App) -> Frame {
    let capture = RUNTIME.with(|slot| {
        let Ok(mut owner) = slot.try_borrow_mut() else {
            return true;
        };
        owner
            .as_mut()
            .is_none_or(|r| r.capture.after_dispatch(|| poll_stamp(hwnd, app)))
    });
    Frame(capture.then(|| scene::build(hwnd, app)))
}
pub fn attach(hwnd: Handle, frame: Frame) {
    let Some(mut frame) = frame.0 else {
        return;
    };
    let (mut kind, mut qualifier) = (0, 0);
    // SAFETY: CoGetApartmentType writes only the two local scalars. Never
    // export an apartment-bound provider if STA initialization was unavailable.
    if unsafe { ffi::CoGetApartmentType(&mut kind, &mut qualifier) } < 0 || !matches!(kind, 0 | 3) {
        return;
    }
    let mut state = Published::default();
    if !state.publish(std::mem::take(&mut frame.scene)) {
        return;
    }
    let bridge = Arc::new(Bridge {
        hwnd,
        thread: unsafe { ffi::GetCurrentThreadId() },
        state: Mutex::new(state),
        ci_callbacks: frame.ci.then(|| Mutex::new(CallbackTrace::default())),
        ci_lifetime: frame.ci.then(Lifetime::default),
    });
    RUNTIME.with(|slot| {
        *slot.borrow_mut() = Some(Runtime {
            bridge,
            frame,
            objects: BTreeMap::new(),
            retired: vec![],
            pending: VecDeque::new(),
            events: vec![],
            focus: None,
            capture: CapturePolicy::default(),
        });
    });
}
pub fn publish(hwnd: Handle, frame: Frame) {
    let Some(mut frame) = frame.0 else {
        return;
    };
    RUNTIME.with(|slot| {
        let Ok(mut owner) = slot.try_borrow_mut() else {
            return;
        };
        let Some(r) = owner.as_mut().filter(|r| r.bridge.hwnd == hwnd) else {
            return;
        };
        let mut state = r.bridge.lock();
        if !state.live {
            return;
        }
        let previous_serial = state.serial_ceiling();
        let Some(old) = state.replace_scene(std::mem::take(&mut frame.scene)) else {
            r.retired
                .extend(std::mem::take(&mut r.objects).into_values());
            r.pending.clear();
            r.focus = None;
            r.events.clear();
            r.frame = frame;
            return;
        };
        let next = &state.scene;
        let structural = old.context != next.context
            || state.serial_ceiling() != previous_serial
            || old.nodes.len() != next.nodes.len()
            || old.nodes.iter().zip(&next.nodes).any(|(a, b)| {
                a.id != b.id || a.parent != b.parent || a.identity != b.identity || a.role != b.role
            });
        if structural {
            r.events.retain(|e| !matches!(e, Event::Structure));
            r.events.push(Event::Structure);
        }
        let previous_focus = old.focus();
        let next_focus = next.focus();
        if let Some(ticket) = next_focus.and_then(|id| state.ticket(id))
            && (previous_focus != next_focus || ticket.serial > previous_serial)
        {
            r.events.retain(|e| !matches!(e, Event::Focus(_)));
            r.events.push(Event::Focus(ticket));
        }
        // Animation positions, playhead frames, and hover are intentionally
        // absent. Only semantic values used by an assistive client raise events.
        let old_nodes = structural.then(|| {
            old.nodes
                .iter()
                .map(|n| (n.id.as_str(), n))
                .collect::<BTreeMap<_, _>>()
        });
        for (index, node) in next.nodes.iter().enumerate() {
            let before = match &old_nodes {
                Some(nodes) => nodes.get(node.id.as_str()).copied(),
                None => old.nodes.get(index),
            };
            let Some(before) = before else {
                continue;
            };
            let Some(serial) = state.serial_for(&node.id) else {
                continue;
            };
            let ticket = || Ticket {
                id: node.id.clone(),
                serial,
            };
            // A new provider has no previous property value to announce.
            // Structure/focus already describe its new identity.
            if serial > previous_serial {
                continue;
            }
            if let (Some(before), Some(after)) = (&before.text, &node.text) {
                for (event, changed) in [
                    (20015, !Arc::ptr_eq(&before.text, &after.text)),
                    (
                        20014,
                        before.selection != after.selection || before.caret != after.caret,
                    ),
                ] {
                    if changed && r.events.len() < 128 {
                        r.events.push(Event::Text(ticket(), event));
                    }
                }
            }
            let changes = [
                (30005, before.name != node.name),
                (30010, before.enabled != node.enabled),
                (30008, before.focused != node.focused),
                (30022, before.offscreen != node.offscreen),
                (30045, before.value != node.value),
                (
                    30047,
                    before.range.map(|r| r.value) != node.range.map(|r| r.value),
                ),
                (30086, before.toggle != node.toggle),
                (30079, before.selected != node.selected),
                (30061, before.selection_required != node.selection_required),
                (
                    30055,
                    before.scroll.map(|s| s.percent()) != node.scroll.map(|s| s.percent()),
                ),
                (
                    30056,
                    before.scroll.map(|s| s.view_size()) != node.scroll.map(|s| s.view_size()),
                ),
                (
                    30058,
                    before.scroll.map(|s| s.scrollable()) != node.scroll.map(|s| s.scrollable()),
                ),
                (30007, before.shortcut != node.shortcut),
                (30009, before.focusable != node.focusable),
                (30013, before.help != node.help),
                (
                    30046,
                    node.value.is_some() && before.read_only != node.read_only,
                ),
                (
                    30048,
                    node.range.is_some() && before.read_only != node.read_only,
                ),
                (
                    30049,
                    before.range.map(|r| r.min) != node.range.map(|r| r.min),
                ),
                (
                    30050,
                    before.range.map(|r| r.max) != node.range.map(|r| r.max),
                ),
                (
                    30051,
                    before.range.map(|r| r.step) != node.range.map(|r| r.step),
                ),
                (
                    30052,
                    before.range.map(|r| r.step) != node.range.map(|r| r.step),
                ),
                (30060, before.multiple != node.multiple),
            ];
            for (property, changed) in changes {
                if changed
                    && r.events.len() < 128
                    && let (Some(a), Some(b)) = (
                        EventValue::read(before, property),
                        EventValue::read(node, property),
                    )
                {
                    r.events
                        .push(Event::Property(ticket(), Box::new((a, b)), property));
                }
            }
            if before.selected != node.selected
                && let Some(selected) = node.selected
                && r.events.len() < 128
            {
                r.events.push(Event::Selected(ticket(), selected));
            }
        }
        if r.focus.as_ref().is_some_and(|t| state.resolve(t).is_none()) {
            r.focus = None;
        }
        if structural {
            r.pending
                .retain(|request| state.resolve(&request.ticket).is_some());
            // Only materialized COM providers need retirement checks.
            let retired = &mut r.retired;
            r.objects.retain(|_, ptr| {
                if provider::is_live(*ptr, &state) {
                    true
                } else {
                    retired.push(*ptr);
                    false
                }
            });
        }
        r.frame = frame;
    });
}
pub fn get_object(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    if msg != 0x3d || lp as u32 != ffi::ROOT_ID as u32 {
        return None;
    }
    let owned = RUNTIME.with(|slot| {
        let r = slot.try_borrow().ok()?;
        let r = r.as_ref()?;
        if r.bridge.hwnd != hwnd {
            return None;
        }
        Some((r.bridge.clone(), r.bridge.lock().ticket("pianino.studio")?))
    });
    let Some((bridge, ticket)) = owned else {
        return Some(0);
    };
    let p = reference(&bridge, &ticket, provider::SIMPLE_SLOT);
    if p.is_null() {
        return Some(0);
    }
    // SAFETY: a live IRawElementProviderSimple is retained over this marshaling
    // call. UIA takes its own reference; the registry retains the owner reference.
    let result = unsafe { ffi::UiaReturnRawElementProvider(hwnd, wp, lp, p) };
    provider::release_interface(p);
    Some(result)
}
fn reference(bridge: &Arc<Bridge>, ticket: &Ticket, kind: usize) -> *mut ffi::Interface {
    RUNTIME.with(|slot| {
        let Ok(mut owner) = slot.try_borrow_mut() else {
            return null_mut();
        };
        let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, bridge)) else {
            return null_mut();
        };
        let state = bridge.lock();
        let Some(node) = state.resolve(ticket) else {
            return null_mut();
        };
        let ptr = *r
            .objects
            .entry(ticket.serial)
            .or_insert_with(|| provider::create(bridge.clone(), ticket.clone(), node));
        provider::retain(ptr, kind)
    })
}
fn request(bridge: &Arc<Bridge>, ticket: Ticket, operation: actions::Operation) -> i32 {
    if bridge.lock().resolve(&ticket).is_none() {
        return ffi::UNAVAILABLE;
    }
    if matches!(operation, actions::Operation::Focus) {
        if bridge.hwnd == 0 {
            return ffi::UNAVAILABLE;
        }
        // SetFocus may synchronously deliver WM_SETFOCUS/WM_KILLFOCUS. Establish
        // native focus before borrowing App, then revalidate the element below.
        unsafe {
            if ffi::IsWindowEnabled(bridge.hwnd) == 0 {
                return ffi::NOT_ENABLED;
            }
            if ffi::IsWindowVisible(bridge.hwnd) == 0 || ffi::IsIconic(bridge.hwnd) != 0 {
                return ffi::INVALID_OPERATION;
            }
            if ffi::GetForegroundWindow() != bridge.hwnd {
                ffi::SetForegroundWindow(bridge.hwnd);
            }
            ffi::SetFocus(bridge.hwnd);
            if ffi::GetFocus() != bridge.hwnd || ffi::GetForegroundWindow() != bridge.hwnd {
                return ffi::INVALID_OPERATION;
            }
        }
    }
    if matches!(operation, actions::Operation::Invoke) {
        let posted = RUNTIME.with(|slot| {
            let Ok(mut owner) = slot.try_borrow_mut() else {
                return false;
            };
            let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, bridge)) else {
                return false;
            };
            if r.pending.len() >= 32 {
                return false;
            }
            r.pending.push_back(Request {
                ticket,
                operation,
                announced: false,
            });
            true
        });
        if !posted {
            return ffi::REJECTED;
        }
        // SAFETY: no raw request pointer crosses the message queue. Closing
        // drains the owned queue, and the message merely wakes its owner.
        if unsafe { ffi::PostMessageW(bridge.hwnd, WAKE, 0, 0) } == 0 {
            // PostMessage is asynchronous; the newly queued request is
            // still the tail on this STA. A rejected Invoke must not run later.
            RUNTIME.with(|slot| {
                if let Some(r) = slot
                    .borrow_mut()
                    .as_mut()
                    .filter(|r| Arc::ptr_eq(&r.bridge, bridge))
                {
                    r.pending.pop_back();
                }
            });
            return ffi::UNAVAILABLE;
        }
        return ffi::OK;
    }
    // Synchronous focus/value/selection calls are already marshaled to the
    // owner STA. Refuse a reentrant mutation during an App borrow, never block.
    let result = APP.with(|slot| {
        let Ok(mut owned) = slot.try_borrow_mut() else {
            return ffi::REJECTED;
        };
        let Some(app) = owned.as_mut() else {
            return ffi::UNAVAILABLE;
        };
        execute_request(
            bridge.hwnd,
            app,
            Request {
                ticket,
                operation,
                announced: true,
            },
        )
    });
    // Ensure events can flush even when COM dispatched during GetMessage.
    unsafe {
        ffi::PostMessageW(bridge.hwnd, WAKE, 0, 0);
    }
    result
}
fn execute_request(hwnd: Handle, app: &mut App, request: Request) -> i32 {
    // Invoke can wait in the owner queue while an earlier request opens a
    // native modal dialog. Recheck the actual owner at dispatch, not only
    // when the provider first accepted the request.
    if unsafe { ffi::IsWindowEnabled(hwnd) } == 0 {
        return ffi::NOT_ENABLED;
    }
    publish(hwnd, Frame(Some(scene::build(hwnd, app))));
    let data = RUNTIME.with(|slot| {
        let r = slot.try_borrow().ok()?;
        let r = r.as_ref()?;
        let node = r.bridge.lock().resolve(&request.ticket)?.clone();
        Some((node, r.frame.commands.get(&request.ticket.id)?.clone()))
    });
    let Some((node, command)) = data else {
        return ffi::UNAVAILABLE;
    };
    let valid = actions::allowed(&node, &request.operation);
    if valid < 0 {
        return valid;
    }
    let result = actions::execute(hwnd, app, &command, &request.operation);
    if result >= 0
        && matches!(
            request.operation,
            actions::Operation::Focus | actions::Operation::TextSelect(..)
        )
    {
        RUNTIME.with(|slot| {
            if let Some(r) = slot.borrow_mut().as_mut() {
                r.focus = Some(request.ticket);
            }
        });
        invalidate(hwnd);
    }
    publish(hwnd, Frame(Some(scene::build(hwnd, app))));
    result
}
fn focused_id() -> Option<String> {
    RUNTIME.with(|slot| {
        let owner = slot.try_borrow().ok()?;
        let r = owner.as_ref()?;
        let focus = r.focus.as_ref()?;
        r.bridge.lock().resolve(focus).map(|n| n.id.clone())
    })
}
pub(super) fn product_focus() {
    RUNTIME.with(|slot| {
        if let Some(runtime) = slot.borrow_mut().as_mut() {
            runtime.focus = None;
        }
    });
}
pub fn focus_rect() -> Option<Rect> {
    RUNTIME.with(|slot| {
        let owner = slot.try_borrow().ok()?;
        let r = owner.as_ref()?;
        let ticket = r.focus.as_ref()?;
        let state = r.bridge.lock();
        let n = state.resolve(ticket)?;
        if !n.focused || n.offscreen || !n.enabled {
            return None;
        }
        let root = state.scene.nodes.first()?;
        Some(Rect {
            l: (n.bounds.x - root.bounds.x) as i32,
            t: (n.bounds.y - root.bounds.y) as i32,
            r: (n.bounds.x - root.bounds.x + n.bounds.width) as i32,
            b: (n.bounds.y - root.bounds.y + n.bounds.height) as i32,
        })
    })
}
pub fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    RUNTIME.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            let kind = if matches!(
                msg,
                0x0f | 0x14 | 0x200 | 0x20 | 0x84 | 0x8152 | 0x8158 | 0x317 | 0x318
            ) {
                CaptureKind::Transient
            } else if msg == 0x113 && wp == 1 {
                CaptureKind::TransportPoll
            } else {
                CaptureKind::Ordinary
            };
            r.capture.begin(kind);
            if msg == 0x201 || msg == 0x08 {
                r.focus = None;
            }
        }
    });
    if msg == WAKE {
        let request = RUNTIME.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .and_then(|r| r.pending.pop_front())
        });
        if let Some(mut request) = request {
            if !request.announced && matches!(request.operation, actions::Operation::Invoke) {
                // Announce outside App's borrow in the next outer flush,
                // before an action can replace its screen or open a dialog.
                request.announced = true;
                RUNTIME.with(|slot| {
                    if let Some(r) = slot.borrow_mut().as_mut() {
                        r.events.push(Event::Invoked(request.ticket.clone()));
                        r.pending.push_front(request);
                    }
                });
                unsafe {
                    ffi::PostMessageW(hwnd, WAKE, 0, 0);
                }
                return Some(0);
            }
            execute_request(hwnd, app, request);
        }
        return Some(0);
    }
    if msg == 0x100
        && lp & (1 << 30) == 0
        && matches!(wp, 9 | 13 | 32)
        && unsafe { GetKeyState(17) >= 0 && GetKeyState(18) >= 0 }
    {
        let current = RUNTIME.with(|slot| {
            let owner = slot.borrow();
            let r = owner.as_ref()?;
            let t = r.focus.as_ref()?;
            let state = r.bridge.lock();
            let node = state.resolve(t)?;
            Some((t.clone(), node.clone()))
        });
        if let Some((ticket, node)) = current {
            if node.offscreen || !node.enabled {
                // The current selected row can remain alive outside a scrolled
                // viewport. Let the product's roving focus handle the next key.
                product_focus();
                return None;
            }
            if wp == 9 {
                let next = RUNTIME.with(|slot| {
                    let owner = slot.borrow();
                    let r = owner.as_ref()?;
                    let state = r.bridge.lock();
                    let list: Vec<_> = state
                        .scene
                        .nodes
                        .iter()
                        .filter(|n| n.focusable && n.tab_stop && n.enabled && !n.offscreen)
                        .collect();
                    let index = list.iter().position(|n| n.id == ticket.id)?;
                    let back = unsafe { GetKeyState(16) < 0 };
                    let at = (index + if back { list.len() - 1 } else { 1 }) % list.len();
                    state.ticket(&list[at].id)
                });
                if let Some(ticket) = next {
                    execute_request(
                        hwnd,
                        app,
                        Request {
                            ticket,
                            operation: actions::Operation::Focus,
                            announced: true,
                        },
                    );
                }
                return Some(0);
            }
            // Space/Enter inside text fields remain text/editor input.
            if node.invoke || node.toggle.is_some() {
                let operation = if node.toggle.is_some() {
                    actions::Operation::Toggle
                } else {
                    actions::Operation::Invoke
                };
                execute_request(
                    hwnd,
                    app,
                    Request {
                        ticket,
                        operation,
                        announced: true,
                    },
                );
                return Some(0);
            }
        }
    }
    None
}
/// Release the destroyed diagnostic window's UIA event routing map.
/// No process-global disconnection or live provider changes.
pub(super) fn release_window_map(hwnd: Handle) {
    unsafe {
        ffi::UiaReturnRawElementProvider(hwnd, 0, 0, null_mut());
    }
}

pub fn closing(hwnd: Handle) {
    RUNTIME.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut().filter(|r| r.bridge.hwnd == hwnd) {
            r.bridge.lock().close();
            r.pending.clear();
            r.events.clear();
            r.focus = None;
        }
    });
}
fn disconnect(objects: Vec<*mut provider::Object>) {
    for object in objects {
        // SAFETY: caller is outside SendMessage with the registry's strong
        // reference still live. The provider is already logically unavailable.
        provider::disconnect_owner(object);
    }
}
fn event_variant(value: &EventValue) -> Result<ffi::Variant, ffi::Hr> {
    Ok(match value {
        EventValue::Text(value) => ffi::Variant::string(value)?,
        EventValue::Bool(value) => ffi::Variant::boolean(*value),
        EventValue::Int(value) => ffi::Variant::integer(*value),
        EventValue::Number(value) => ffi::Variant::number(*value),
    })
}

pub fn flush() {
    use std::sync::atomic::Ordering::Relaxed;
    let work_pending = RUNTIME.with(|slot| {
        slot.try_borrow().ok().is_some_and(|owner| {
            owner.as_ref().is_some_and(|r| {
                let pending =
                    !r.events.is_empty() || !r.retired.is_empty() || !r.pending.is_empty();
                if !pending && let Some(trace) = &r.bridge.ci_lifetime {
                    trace.idle.fetch_add(1, Relaxed);
                }
                pending
            })
        })
    });
    if !work_pending {
        return;
    }
    // Microsoft forbids UiaDisconnectProvider during SendMessage. Nested
    // modal dispatch leaves maintenance queued until the outer pump returns.
    if unsafe { ffi::InSendMessageEx(std::ptr::null()) } != 0 {
        RUNTIME.with(|slot| {
            if let Ok(owner) = slot.try_borrow()
                && let Some(trace) = owner.as_ref().and_then(|r| r.bridge.ci_lifetime.as_ref())
            {
                trace.deferred.fetch_add(1, Relaxed);
            }
        });
        return;
    }
    let work = RUNTIME.with(|slot| {
        let mut owner = slot.borrow_mut();
        let r = owner.as_mut()?;
        if let Some(trace) = &r.bridge.ci_lifetime {
            if r.events.is_empty() && r.retired.is_empty() {
                trace.wake_only.fetch_add(1, Relaxed);
            } else {
                trace.batch.fetch_add(1, Relaxed);
            }
        }
        Some((
            r.bridge.clone(),
            std::mem::take(&mut r.events),
            std::mem::take(&mut r.retired),
        ))
    });
    let Some((bridge, events, retired)) = work else {
        return;
    };
    disconnect(retired);
    let pending = RUNTIME.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|r| !r.pending.is_empty())
    });
    if pending {
        // A nested modal loop may have consumed a wake while App was borrowed.
        // The outer pump retries the owned queue only after that borrow ends.
        unsafe {
            ffi::PostMessageW(bridge.hwnd, WAKE, 0, 0);
        }
    }
    if events.is_empty() {
        return;
    }
    if let Some(trace) = &bridge.ci_lifetime {
        trace.listener.fetch_add(1, Relaxed);
    }
    if unsafe { ffi::UiaClientsAreListening() } == 0 {
        return;
    }
    for event in events {
        let ticket = match &event {
            Event::Structure => bridge.lock().ticket("pianino.studio"),
            Event::Focus(t)
            | Event::Property(t, ..)
            | Event::Invoked(t)
            | Event::Selected(t, _) => Some(t.clone()),
            Event::Text(t, _) => Some(t.clone()),
        };
        let Some(ticket) = ticket else {
            continue;
        };
        let ptr = reference(&bridge, &ticket, provider::SIMPLE_SLOT);
        if ptr.is_null() {
            continue;
        }
        // SAFETY: event calls receive retained COM objects; variant strings
        // are independently owned and cleared after UIA copies the values.
        unsafe {
            match event {
                Event::Structure => {
                    ffi::UiaRaiseStructureChangedEvent(ptr, 2, std::ptr::null(), 0);
                }
                Event::Focus(_) => {
                    ffi::UiaRaiseAutomationEvent(ptr, 20005);
                }
                Event::Text(_, event) => {
                    ffi::UiaRaiseAutomationEvent(ptr, event);
                }
                Event::Invoked(_) => {
                    ffi::UiaRaiseAutomationEvent(ptr, 20009);
                }
                Event::Selected(_, yes) => {
                    ffi::UiaRaiseAutomationEvent(ptr, if yes { 20012 } else { 20011 });
                }
                Event::Property(_, pair, id) => {
                    if let Ok(mut a) = event_variant(&pair.0) {
                        if let Ok(mut b) = event_variant(&pair.1) {
                            ffi::UiaRaiseAutomationPropertyChangedEvent(ptr, id, a, b);
                            ffi::VariantClear(&mut b);
                        }
                        ffi::VariantClear(&mut a);
                    }
                }
            }
        }
        provider::release_interface(ptr);
    }
}
pub fn shutdown() {
    let owned = RUNTIME.with(|slot| slot.borrow_mut().take());
    let Some(mut r) = owned else {
        return;
    };
    r.bridge.lock().close();
    r.pending.clear();
    r.events.clear();
    r.retired.extend(r.objects.into_values());
    // AppOwner is dropped after the outer dispatch unwound, before COM leaves.
    disconnect(r.retired);
}
