//! Server-side UI Automation for the custom GDI client. The owner publishes
//! semantic snapshots after App's mutable borrow ends. COM never owns App.
//! Invoke posts an owned command; all writes revalidate the current snapshot.
mod actions;
mod ffi;
mod host_cache;
mod provider;
mod scene;
mod subscriptions;
mod wake;
use super::*;
use crate::accessibility::{
    CaptureKind, CapturePolicy, EventDelta, EventValue, PollStamp, Published, Ticket,
};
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
    property_interest: Mutex<subscriptions::Interest>,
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
    idle_flushes: std::sync::atomic::AtomicUsize,
    deferred_flushes: std::sync::atomic::AtomicUsize,
    wake_only_flushes: std::sync::atomic::AtomicUsize,
    batch_flushes: std::sync::atomic::AtomicUsize,
    listener_queries: std::sync::atomic::AtomicUsize,
    host_calls: std::sync::atomic::AtomicUsize,
    host_factories: std::sync::atomic::AtomicUsize,
    host_hits: std::sync::atomic::AtomicUsize,
    host_installs: std::sync::atomic::AtomicUsize,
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
            1004 => self.idle_flushes.load(Relaxed) as isize,
            1005 => self.deferred_flushes.load(Relaxed) as isize,
            1006 => self.wake_only_flushes.load(Relaxed) as isize,
            1007 => self.batch_flushes.load(Relaxed) as isize,
            1008 => self.listener_queries.load(Relaxed) as isize,
            1010 => self.host_calls.load(Relaxed) as isize,
            1011 => self.host_factories.load(Relaxed) as isize,
            1012 => self.host_hits.load(Relaxed) as isize,
            1013 => self.host_installs.load(Relaxed) as isize,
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
    fn property_interest(&self) -> MutexGuard<'_, subscriptions::Interest> {
        self.property_interest
            .lock()
            .unwrap_or_else(|p| p.into_inner())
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
    Property(Ticket, i32, EventValue, EventValue),
    Invoked(Ticket),
    Selected(Ticket, bool),
    Text(Ticket, i32),
}
impl Event {
    fn ticket(&self) -> Option<&Ticket> {
        match self {
            Self::Structure => None,
            Self::Focus(ticket)
            | Self::Property(ticket, ..)
            | Self::Invoked(ticket)
            | Self::Selected(ticket, _)
            | Self::Text(ticket, _) => Some(ticket),
        }
    }
}

// Coalesce only consecutive property changes; text, selection, focus,
// invocation and structural boundaries retain their independent order.
fn queue_property(
    events: &mut Vec<Event>,
    ticket: Ticket,
    id: i32,
    before: EventValue,
    after: EventValue,
) {
    if before == after {
        return;
    }
    for index in (0..events.len()).rev() {
        let Event::Property(old_ticket, old_id, first, last) = &mut events[index] else {
            break;
        };
        if *old_ticket == ticket && *old_id == id && *last == before {
            if *first == after {
                events.remove(index);
            } else {
                *last = after;
            }
            return;
        }
    }
    if events.len() < 128 {
        events.push(Event::Property(ticket, id, before, after));
    }
}

fn event_variant(value: EventValue) -> Result<ffi::Variant, ffi::Hr> {
    Ok(match value {
        EventValue::Text(value) => ffi::Variant::string(&value)?,
        EventValue::Bool(value) => ffi::Variant::boolean(value),
        EventValue::Int(value) => ffi::Variant::integer(value),
        EventValue::Number(value) => ffi::Variant::number(value),
    })
}

struct Request {
    ticket: Ticket,
    operation: actions::Operation,
    announced: bool,
}
// PostMessageW is asynchronous and cannot re-enter this STA borrow.
// If posting fails, undo precisely the appended request before returning
// failure; a later wake must never execute an invocation that was refused.
fn enqueue_request(
    pending: &mut VecDeque<Request>,
    gate: &mut wake::Wake,
    request: Request,
    post: impl FnOnce(usize) -> bool,
) -> i32 {
    if pending.len() >= 32 {
        return ffi::REJECTED;
    }
    pending.push_back(request);
    if gate.ensure(post) {
        ffi::OK
    } else {
        pending.pop_back();
        ffi::UNAVAILABLE
    }
}

struct Runtime {
    bridge: Arc<Bridge>,
    frame: scene::Frame,
    objects: BTreeMap<u32, *mut provider::Object>,
    retired: Vec<*mut provider::Object>,
    pending: VecDeque<Request>,
    wake: wake::Wake,
    flushing: bool,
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
            1009 => isize::from(host_cache::enabled(&r.bridge)),
            1014 => host_cache::entries() as isize,
            _ => trace.count(key),
        }
    })
}

/// Called before the mutable App borrow, even in a nested modal pump.
pub(super) fn admit_message(hwnd: Handle, msg: u32, token: usize, lp: isize) -> bool {
    if msg != WAKE {
        return true;
    }
    if lp != 0 {
        return false;
    }
    RUNTIME.with(|slot| {
        slot.try_borrow_mut().ok().is_some_and(|mut owner| {
            owner
                .as_mut()
                .is_some_and(|r| r.bridge.hwnd == hwnd && r.wake.receive(token))
        })
    })
}

fn schedule(r: &mut Runtime) -> bool {
    let hwnd = r.bridge.hwnd;
    r.wake
        .ensure(|token| unsafe { ffi::PostMessageW(hwnd, WAKE, token, 0) != 0 })
}

fn needs_wake(r: &Runtime) -> bool {
    !r.pending.is_empty() || !r.events.is_empty() || !r.retired.is_empty()
}

pub(super) fn ci_wake_metric(key: usize) -> isize {
    RUNTIME.with(|slot| {
        let Ok(owner) = slot.try_borrow() else {
            return -1;
        };
        let Some(r) = owner.as_ref().filter(|r| r.bridge.ci_lifetime.is_some()) else {
            return -1;
        };
        match key {
            1002 => r.pending.len() as isize,
            1003 => isize::from(r.flushing),
            _ => r.wake.metric(key),
        }
    })
}

pub(super) fn ci_subscription_metric(key: usize, property: isize) -> isize {
    RUNTIME.with(|slot| {
        let Ok(owner) = slot.try_borrow() else {
            return -1;
        };
        let Some(runtime) = owner.as_ref().filter(|r| r.bridge.ci_lifetime.is_some()) else {
            return -1;
        };
        runtime.bridge.property_interest().metric(key, property)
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
        property_interest: Mutex::new(subscriptions::Interest::default()),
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
            wake: wake::Wake::default(),
            flushing: false,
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
        let Some(old) = state.replace(std::mem::take(&mut frame.scene)) else {
            r.pending.clear();
            r.focus = None;
            r.events.clear();
            r.retired
                .extend(std::mem::take(&mut r.objects).into_values());
            r.frame = frame;
            return;
        };
        let next = &state.scene;
        let structural = !old.same_topology(next);
        if structural {
            // Pending actions and events from a replaced ancestor must not
            // survive or cause another allocation when the outer pump flushes.
            r.pending
                .retain(|request| state.resolve(&request.ticket).is_some());
            r.events.retain(|event| {
                event
                    .ticket()
                    .is_some_and(|ticket| state.resolve(ticket).is_some())
            });
            r.events.push(Event::Structure);
        }
        let previous_focus = old.focus();
        let next_focus = next.focus();
        if (previous_focus != next_focus
            || structural
                && next_focus.is_some_and(|id| {
                    state
                        .ticket(id)
                        .is_some_and(|ticket| ticket.serial > previous_serial)
                }))
            && let Some(ticket) = next_focus.and_then(|id| state.ticket(id))
        {
            r.events.retain(|e| !matches!(e, Event::Focus(_)));
            r.events.push(Event::Focus(ticket));
        }
        // Animation positions, playhead frames, and hover are intentionally
        // absent. Only semantic values used by an assistive client raise events.
        // Structural replacements have their own event. Do not create a
        // new COM object just to announce a value from an obsolete node.
        let same_context = old.context == next.context;
        let old_nodes: Option<BTreeMap<_, _>> = (structural && same_context)
            .then(|| old.nodes.iter().map(|n| (n.id.as_str(), n)).collect());
        // A new context invalidates every non-root provider. Only the
        // root can emit a value delta across that boundary. A stable
        // scene needs no lookup or allocation for unchanged nodes.
        let count = if same_context { next.nodes.len() } else { 1 };
        for (index, node) in next.nodes.iter().take(count).enumerate() {
            if r.events.len() >= 128 {
                break;
            }
            let before = if let Some(old_nodes) = &old_nodes {
                old_nodes.get(node.id.as_str()).copied()
            } else {
                old.nodes.get(index)
            };
            let Some(before) = before.filter(|before| before.same_provider(node)) else {
                continue;
            };
            let delta = EventDelta::between(before, node);
            if delta.empty() {
                continue;
            }
            let Some(ticket) = state
                .ticket(&node.id)
                .filter(|t| t.serial <= previous_serial)
            else {
                continue;
            };
            for event in delta.text.into_iter().flatten() {
                if r.events.len() < 128 {
                    r.events.push(Event::Text(ticket.clone(), event));
                }
            }
            for property in delta.properties.into_iter().flatten() {
                if let (Some(a), Some(b)) = (
                    EventValue::read(before, property),
                    EventValue::read(node, property),
                ) {
                    queue_property(&mut r.events, ticket.clone(), property, a, b);
                }
            }
            if let Some(selected) = delta.selection
                && r.events.len() < 128
            {
                r.events.push(Event::Selected(ticket, selected));
            }
        }
        if r.focus.as_ref().is_some_and(|t| state.resolve(t).is_none()) {
            r.focus = None;
        }
        if structural {
            // Only inspect actually materialized providers. A 10,000-row
            // scene may have a handful of COM objects; do not allocate a
            // second tree of every semantic serial merely to retire them.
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
        return RUNTIME.with(|slot| {
            let Ok(mut owner) = slot.try_borrow_mut() else {
                return ffi::REJECTED;
            };
            let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, bridge)) else {
                return ffi::UNAVAILABLE;
            };
            enqueue_request(
                &mut r.pending,
                &mut r.wake,
                Request {
                    ticket,
                    operation,
                    announced: false,
                },
                // No request pointer crosses the queue. Closing drains
                // accepted work; a failed post rolls back this request.
                |token| unsafe { ffi::PostMessageW(bridge.hwnd, WAKE, token, 0) != 0 },
            )
        });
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
    // COM can dispatch while GetMessage is blocked. Coalesce this
    // synchronous action's flush with an already posted owner wake.
    RUNTIME.with(|slot| {
        if let Ok(mut owner) = slot.try_borrow_mut()
            && let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, bridge))
            && needs_wake(r)
        {
            let _ = schedule(r);
        }
    });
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
        let state = r.bridge.lock();
        let node = state.resolve(&request.ticket)?;
        let valid = actions::allowed(node, &request.operation);
        Some((valid, r.frame.commands.get(&request.ticket.id)?.clone()))
    });
    let Some((valid, command)) = data else {
        return ffi::UNAVAILABLE;
    };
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
    RUNTIME.with(|slot| {
        if let Some(r) = slot.borrow_mut().as_mut() {
            r.capture.reset_poll();
        }
    });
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
                WAKE | 0x0f | 0x14 | 0x200 | 0x20 | 0x84 | 0x8152 | 0x8158 | 0x317 | 0x318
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
            let mut owner = slot.borrow_mut();
            let r = owner.as_mut()?;
            if r.flushing {
                return None;
            }
            r.pending.pop_front()
        });
        if let Some(mut request) = request {
            if !request.announced && matches!(request.operation, actions::Operation::Invoke) {
                // Before announcing, reject a revoked or disabled element.
                // The second phase still revalidates against the live App.
                RUNTIME.with(|slot| {
                    let mut owner = slot.borrow_mut();
                    let Some(r) = owner.as_mut() else {
                        return;
                    };
                    let allowed = r
                        .bridge
                        .lock()
                        .resolve(&request.ticket)
                        .is_some_and(|node| actions::allowed(node, &request.operation) >= 0);
                    if allowed && unsafe { ffi::IsWindowEnabled(hwnd) } != 0 {
                        request.announced = true;
                        r.events.push(Event::Invoked(request.ticket.clone()));
                        r.pending.push_front(request);
                    }
                });
                // The outer flush emits the event before scheduling the
                // continuation. Never post a second wake here.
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
                    let back = unsafe { GetKeyState(16) < 0 };
                    state.tab_neighbor(&ticket, back)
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
/// Release only the destroyed window's event-routing map, as recommended
/// by Win32 UiaReturnRawElementProvider. Never disconnect another live
/// window or the process-wide UIA service.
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
    host_cache::clear_window(hwnd);
    release_window_map(hwnd);
}
fn disconnect(objects: impl IntoIterator<Item = *mut provider::Object>) {
    for object in objects {
        // SAFETY: caller is outside SendMessage with the registry's strong
        // reference still live. The provider is already logically unavailable.
        provider::disconnect_owner(object);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Maintenance {
    Idle,
    Reentrant,
    WakeOnly,
    Batch,
}

fn maintenance(flushing: bool, pending: bool, events: bool, retired: bool) -> Maintenance {
    if flushing {
        Maintenance::Reentrant
    } else if events || retired {
        Maintenance::Batch
    } else if pending {
        Maintenance::WakeOnly
    } else {
        Maintenance::Idle
    }
}

// Return a small drained allocation only if a nested callback did not
// enqueue replacement work. Never overwrite a newer event or provider.
fn recycle<T>(current: &mut Vec<T>, drained: Vec<T>) {
    if current.is_empty() && drained.capacity() <= 256 && drained.capacity() > current.capacity() {
        debug_assert!(drained.is_empty());
        *current = drained;
    }
}

pub fn flush() {
    use std::sync::atomic::Ordering::Relaxed;

    // Paint, hover, timers and CI observations often leave no semantic
    // work. Avoid entering UIAutomationCore, retaining the bridge or
    // querying SendMessage state for an empty maintenance pass.
    let plan = RUNTIME.with(|slot| {
        let owner = slot.try_borrow().ok()?;
        let r = owner.as_ref()?;
        let plan = maintenance(
            r.flushing,
            !r.pending.is_empty(),
            !r.events.is_empty(),
            !r.retired.is_empty(),
        );
        if plan == Maintenance::Idle
            && let Some(trace) = &r.bridge.ci_lifetime
        {
            trace.idle_flushes.fetch_add(1, Relaxed);
        }
        Some(plan)
    });
    let Some(plan @ (Maintenance::WakeOnly | Maintenance::Batch)) = plan else {
        return;
    };
    // Microsoft forbids UiaDisconnectProvider during SendMessage. Nested
    // modal dispatch leaves maintenance queued until the outer pump returns.
    if unsafe { ffi::InSendMessageEx(std::ptr::null()) } != 0 {
        RUNTIME.with(|slot| {
            if let Ok(owner) = slot.try_borrow()
                && let Some(trace) = owner.as_ref().and_then(|r| r.bridge.ci_lifetime.as_ref())
            {
                trace.deferred_flushes.fetch_add(1, Relaxed);
            }
        });
        return;
    }
    let work = RUNTIME.with(|slot| {
        let mut owner = slot.try_borrow_mut().ok()?;
        let r = owner.as_mut()?;
        if plan == Maintenance::WakeOnly {
            if let Some(trace) = &r.bridge.ci_lifetime {
                trace.wake_only_flushes.fetch_add(1, Relaxed);
            }
            if !schedule(r) {
                r.pending.clear();
            }
            return None;
        }
        r.flushing = true;
        if let Some(trace) = &r.bridge.ci_lifetime {
            trace.batch_flushes.fetch_add(1, Relaxed);
        }
        Some((
            r.bridge.clone(),
            std::mem::take(&mut r.events),
            std::mem::take(&mut r.retired),
        ))
    });
    let Some((bridge, mut events, mut retired)) = work else {
        return;
    };
    disconnect(retired.drain(..));
    emit_events(&bridge, &mut events);
    RUNTIME.with(|slot| {
        let mut owner = slot.borrow_mut();
        if let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, &bridge)) {
            // UIA calls can synchronously reenter. Preserve any work that
            // arrived while disconnected objects or events were handled.
            recycle(&mut r.events, events);
            recycle(&mut r.retired, retired);
            r.flushing = false;
            if needs_wake(r) && !schedule(r) {
                // The continuation could not be delivered. Never leave
                // a refused asynchronous invocation executable by a
                // later unrelated message. Future input may reissue it.
                r.pending.clear();
            }
        }
    });
}

fn emit_events(bridge: &Arc<Bridge>, events: &mut Vec<Event>) {
    if events.is_empty() {
        return;
    }
    if let Some(trace) = &bridge.ci_lifetime {
        trace
            .listener_queries
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    if unsafe { ffi::UiaClientsAreListening() } == 0 {
        events.clear();
        return;
    }
    for event in events.drain(..) {
        // Check the root's actual property subscribers before creating a
        // provider or BSTR. Unknown histories retain the original behavior.
        // No lock is held while entering UIAutomationCore.
        if let Event::Property(_, property, ..) = &event
            && !bridge.property_interest().admit(*property)
        {
            continue;
        }
        let ticket = match &event {
            Event::Structure => bridge.lock().ticket("pianino.studio"),
            _ => event.ticket().cloned(),
        };
        let Some(ticket) = ticket else {
            continue;
        };
        let ptr = reference(bridge, &ticket, provider::SIMPLE_SLOT);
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
                Event::Property(_, id, before, after) => {
                    if let Ok(mut a) = event_variant(before) {
                        if let Ok(mut b) = event_variant(after) {
                            if ffi::UiaRaiseAutomationPropertyChangedEvent(ptr, id, a, b) >= 0 {
                                bridge.property_interest().emitted();
                            }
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
    host_cache::clear();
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

pub fn finish_shutdown() {
    // All custom providers have already been revoked and all native
    // dialogs destroyed. Microsoft recommends releasing process UIA
    // resources at shutdown, never while the active UI is still serving.
    // The owning STA and COM apartment remain alive here.
    if unsafe { ffi::InSendMessageEx(std::ptr::null()) } == 0 {
        let _ = unsafe { ffi::UiaDisconnectAllProviders() };
    }
}

#[cfg(test)]
mod request_tests {
    use super::*;

    #[test]
    fn maintenance_classifies_all_work_and_never_drops_nested_requests() {
        for bits in 0..16 {
            let busy = bits & 8 != 0;
            let pending = bits & 4 != 0;
            let events = bits & 2 != 0;
            let retired = bits & 1 != 0;
            let expected = if busy {
                Maintenance::Reentrant
            } else if events || retired {
                Maintenance::Batch
            } else if pending {
                Maintenance::WakeOnly
            } else {
                Maintenance::Idle
            };
            assert_eq!(maintenance(busy, pending, events, retired), expected);
        }
    }

    #[test]
    fn drained_buffers_are_reused_but_never_replace_reentrant_work() {
        let mut current: Vec<u32> = Vec::new();
        recycle(&mut current, Vec::with_capacity(64));
        assert!(current.capacity() >= 64);
        current.push(7);
        recycle(&mut current, Vec::with_capacity(128));
        assert_eq!(current, [7]);
        current.clear();
        let capacity = current.capacity();
        recycle(&mut current, Vec::with_capacity(1024));
        assert_eq!(current.capacity(), capacity);
        recycle(&mut current, Vec::with_capacity(1));
        assert_eq!(current.capacity(), capacity);
    }

    #[test]
    fn property_events_are_compact_and_coalesce_only_within_semantic_barriers() {
        let ticket = Ticket {
            id: "controls.find".into(),
            serial: 4,
        };
        let other = Ticket {
            id: ticket.id.clone(),
            serial: 5,
        };
        let mut events = Vec::new();
        for n in 0..1000 {
            queue_property(
                &mut events,
                ticket.clone(),
                30045,
                EventValue::Number(f64::from(n)),
                EventValue::Number(f64::from(n + 1)),
            );
        }
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            Event::Property(t, 30045, EventValue::Number(a), EventValue::Number(b))
            if *t == ticket && *a == 0. && *b == 1000.
        ));
        queue_property(
            &mut events,
            ticket.clone(),
            30045,
            EventValue::Number(1000.),
            EventValue::Number(0.),
        );
        assert!(events.is_empty());
        queue_property(
            &mut events,
            ticket.clone(),
            30010,
            EventValue::Bool(false),
            EventValue::Bool(true),
        );
        events.push(Event::Invoked(ticket.clone()));
        queue_property(
            &mut events,
            ticket.clone(),
            30010,
            EventValue::Bool(true),
            EventValue::Bool(false),
        );
        queue_property(
            &mut events,
            other.clone(),
            30010,
            EventValue::Bool(false),
            EventValue::Bool(true),
        );
        assert_eq!(events.len(), 4);
        assert_eq!(events[1].ticket(), Some(&ticket));
        assert_eq!(events[3].ticket(), Some(&other));
        for n in 0..200 {
            queue_property(
                &mut events,
                Ticket {
                    id: format!("row.{n}"),
                    serial: n + 100,
                },
                30010,
                EventValue::Bool(false),
                EventValue::Bool(true),
            );
        }
        assert_eq!(events.len(), 128);
        assert!(matches!(events[1], Event::Invoked(_)));
    }

    fn invoke(serial: u32) -> Request {
        Request {
            ticket: Ticket {
                id: "studio.compact.editor.accept".into(),
                serial,
            },
            operation: actions::Operation::Invoke,
            announced: false,
        }
    }

    #[test]
    fn rejected_wake_never_leaves_a_later_executable_request() {
        let mut pending = VecDeque::new();
        let mut gate = wake::Wake::default();
        assert_eq!(
            enqueue_request(&mut pending, &mut gate, invoke(1), |_| false),
            ffi::UNAVAILABLE
        );
        assert!(pending.is_empty());
        assert_eq!(
            enqueue_request(&mut pending, &mut gate, invoke(2), |_| true),
            ffi::OK
        );
        assert_eq!(
            enqueue_request(&mut pending, &mut gate, invoke(3), |_| panic!(
                "duplicate wake"
            )),
            ffi::OK
        );
        assert_eq!(
            pending.iter().map(|r| r.ticket.serial).collect::<Vec<_>>(),
            [2, 3]
        );
        assert!(pending.iter().all(|r| !r.announced));
        assert_eq!(gate.metric(997), 1);
    }

    #[test]
    fn bounded_queue_refusal_does_not_post_or_drop_an_accepted_request() {
        let mut pending = VecDeque::new();
        let mut gate = wake::Wake::default();
        let mut posts = 0;
        for serial in 1..=32 {
            assert_eq!(
                enqueue_request(&mut pending, &mut gate, invoke(serial), |_| {
                    posts += 1;
                    true
                }),
                ffi::OK
            );
        }
        assert_eq!(posts, 1);
        assert_eq!(
            enqueue_request(&mut pending, &mut gate, invoke(33), |_| panic!(
                "full queue posted"
            )),
            ffi::REJECTED
        );
        assert_eq!(pending.len(), 32);
        assert_eq!(pending.front().unwrap().ticket.serial, 1);
        assert_eq!(pending.back().unwrap().ticket.serial, 32);
    }
}
