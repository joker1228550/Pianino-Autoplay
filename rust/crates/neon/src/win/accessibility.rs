//! Server-side UI Automation for the custom GDI client. The owner publishes
//! semantic snapshots after App's mutable borrow ends. COM never owns App.
//! Invoke posts an owned command; all writes revalidate the current snapshot.
mod actions;
mod ffi;
mod provider;
mod scene;
use super::*;
use crate::accessibility::{CaptureKind, CapturePolicy, Node, PollStamp, Published, Ticket};
use std::{
    collections::{BTreeMap, VecDeque},
    ptr::null_mut,
    sync::{Arc, Mutex, MutexGuard},
};
const WAKE: u32 = 0x81d0;
mod wake;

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
// Retain only the property values actually sent to UIA. Cloning two
// complete Nodes for every change duplicates unrelated names, help and
// large editor values even when only one boolean changed.
#[derive(Clone, Debug, PartialEq)]
enum EventValue {
    Empty,
    Text(String),
    Bool(bool),
    Int(i32),
    Number(f64),
}

impl EventValue {
    fn read(node: &Node, property: i32) -> Self {
        match property {
            30005 => Self::Text(node.name.clone()),
            30007 => Self::Text(node.shortcut.clone()),
            30009 => Self::Bool(node.focusable),
            30013 => Self::Text(node.help.clone()),
            30010 => Self::Bool(node.enabled),
            30008 => Self::Bool(node.focused),
            30022 => Self::Bool(node.offscreen),
            30045 => node.value.clone().map_or(Self::Empty, Self::Text),
            30046 | 30048 => Self::Bool(node.read_only),
            30047 | 30049..=30052 => node.range.map_or(Self::Empty, |r| {
                Self::Number(match property {
                    30047 => r.value,
                    30049 => r.min,
                    30050 => r.max,
                    30051 => r.step * 5.,
                    _ => r.step,
                })
            }),
            30086 => node.toggle.map_or(Self::Empty, |v| Self::Int(i32::from(v))),
            30079 => node.selected.map_or(Self::Empty, Self::Bool),
            30060 => Self::Bool(node.multiple),
            30061 => Self::Bool(node.selection_required),
            30055 => node
                .scroll
                .map_or(Self::Empty, |s| Self::Number(s.percent())),
            30056 => node
                .scroll
                .map_or(Self::Empty, |s| Self::Number(s.view_size())),
            30058 => node
                .scroll
                .map_or(Self::Empty, |s| Self::Bool(s.scrollable())),
            _ => Self::Empty,
        }
    }

    fn variant(&self) -> Result<ffi::Variant, ffi::Hr> {
        Ok(match self {
            Self::Empty => ffi::Variant::default(),
            Self::Text(value) => ffi::Variant::string(value)?,
            Self::Bool(value) => ffi::Variant::boolean(*value),
            Self::Int(value) => ffi::Variant::integer(*value),
            Self::Number(value) => ffi::Variant::number(*value),
        })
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
    wake: wake::Wake,
    flushing: bool,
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
            1020..=1024 => r.wake.metric(key),
            _ => trace.count(key),
        }
    })
}

/// CI-only callback trace for the current owner.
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
            wake: wake::Wake::default(),
            flushing: false,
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
            r.pending.clear();
            r.focus = None;
            r.events.clear();
            r.retired
                .extend(std::mem::take(&mut r.objects).into_values());
            r.frame = frame;
            return;
        };
        let next = &state.scene;
        let structural = old.context != next.context
            || old.nodes.len() != next.nodes.len()
            || old.nodes.iter().zip(&next.nodes).any(|(a, b)| {
                a.id != b.id
                    || a.parent != b.parent
                    || a.identity != b.identity
                    || a.role != b.role
                    || a.provider_mask() != b.provider_mask()
            });
        if structural {
            r.events.retain(|event| {
                let ticket = match event {
                    Event::Structure => return false,
                    Event::Focus(ticket)
                    | Event::Property(ticket, ..)
                    | Event::Invoked(ticket)
                    | Event::Selected(ticket, _)
                    | Event::Text(ticket, _) => ticket,
                };
                state.resolve(ticket).is_some()
            });
            r.pending
                .retain(|request| state.resolve(&request.ticket).is_some());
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
            // A replacement generation has no earlier property values.
            // Its structure event introduces it to the client.
            if serial > previous_serial {
                continue;
            }
            let ticket = || Ticket {
                id: node.id.clone(),
                serial,
            };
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
                (30007, before.shortcut != node.shortcut),
                (30009, before.focusable != node.focusable),
                (30013, before.help != node.help),
                (30010, before.enabled != node.enabled),
                (30008, before.focused != node.focused),
                (30022, before.offscreen != node.offscreen),
                (30045, before.value != node.value),
                (30046, before.read_only != node.read_only),
                (30048, before.read_only != node.read_only),
                (
                    30047,
                    before.range.map(|r| r.value) != node.range.map(|r| r.value),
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
                    before.range.map(|r| r.step * 5.) != node.range.map(|r| r.step * 5.),
                ),
                (
                    30052,
                    before.range.map(|r| r.step) != node.range.map(|r| r.step),
                ),
                (30086, before.toggle != node.toggle),
                (30079, before.selected != node.selected),
                (30060, before.multiple != node.multiple),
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
            ];
            for (property, changed) in changes {
                if changed && r.events.len() < 128 {
                    r.events.push(Event::Property(
                        ticket(),
                        Box::new((
                            EventValue::read(before, property),
                            EventValue::read(node, property),
                        )),
                        property,
                    ));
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
            // Only actual materialized providers can be retired.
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
        // Creation and retain are local; neither can re-enter the app.
        let ptr = *r
            .objects
            .entry(ticket.serial)
            .or_insert_with(|| provider::create(bridge.clone(), ticket.clone(), node));
        provider::retain(ptr, kind)
    })
}
// An unsuccessful initial wake must not leave a rejected command in
// the owner's queue, even if a subsequent unrelated message arrives.
fn enqueue_invoke(
    pending: &mut VecDeque<Request>,
    ticket: Ticket,
    post: impl FnOnce() -> bool,
) -> i32 {
    if pending.len() >= 32 {
        return ffi::REJECTED;
    }
    pending.push_back(Request {
        ticket,
        operation: actions::Operation::Invoke,
        announced: false,
    });
    if post() {
        ffi::OK
    } else {
        pending.pop_back();
        ffi::UNAVAILABLE
    }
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
        return RUNTIME.with(|slot| {
            let Ok(mut owner) = slot.try_borrow_mut() else {
                return ffi::REJECTED;
            };
            let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, bridge)) else {
                return ffi::UNAVAILABLE;
            };
            {
                let state = bridge.lock();
                let Some(node) = state.resolve(&ticket) else {
                    return ffi::UNAVAILABLE;
                };
                let valid = actions::allowed(node, &operation);
                if valid < 0 {
                    return valid;
                }
            }
            if bridge.hwnd == 0 {
                return ffi::UNAVAILABLE;
            }
            if unsafe { ffi::IsWindowEnabled(bridge.hwnd) } == 0 {
                return ffi::NOT_ENABLED;
            }
            enqueue_invoke(&mut r.pending, ticket, || {
                r.wake.ensure(|token| {
                    // SAFETY: asynchronous post; no request pointer crosses.
                    unsafe { ffi::PostMessageW(bridge.hwnd, WAKE, token, 0) != 0 }
                })
            })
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
    // Ensure events can flush even when COM dispatched during GetMessage.
    RUNTIME.with(|slot| {
        if let Ok(mut owner) = slot.try_borrow_mut()
            && let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, bridge))
        {
            continuation(r);
        }
    });
    result
}
// Synchronous COM and keyboard dispatch can publish without CapturePolicy.
// Invalidate the last poll even if the action returns to its previous state.
fn publish_command_scene(hwnd: Handle, app: &App) {
    RUNTIME.with(|slot| {
        if let Ok(mut owner) = slot.try_borrow_mut()
            && let Some(runtime) = owner.as_mut().filter(|r| r.bridge.hwnd == hwnd)
        {
            runtime.capture.invalidate_poll();
        }
    });
    publish(hwnd, Frame(Some(scene::build(hwnd, app))));
}

fn execute_request(hwnd: Handle, app: &mut App, request: Request) -> i32 {
    // Invoke can wait in the owner queue while an earlier request opens a
    // native modal dialog. Recheck the actual owner at dispatch, not only
    // when the provider first accepted the request.
    if unsafe { ffi::IsWindowEnabled(hwnd) } == 0 {
        return ffi::NOT_ENABLED;
    }
    publish_command_scene(hwnd, app);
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
    publish_command_scene(hwnd, app);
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
/// Consume the owned notification before attempting the mutable App borrow.
/// A modal nested dispatch may consume it even though App is unavailable.
/// The outer pump then owns rescheduling. A generation token rejects stale
/// notifications, including ones consumed by an earlier nested dispatch.
pub(super) fn accept_wake(hwnd: Handle, msg: u32, token: usize, lp: isize) -> Option<bool> {
    if msg != WAKE {
        return None;
    }
    if lp != 0 {
        return Some(false);
    }
    let sent = unsafe { ffi::InSendMessageEx(std::ptr::null()) } != 0;
    Some(RUNTIME.with(|slot| {
        let Ok(mut owner) = slot.try_borrow_mut() else {
            return false;
        };
        let Some(r) = owner.as_mut().filter(|r| r.bridge.hwnd == hwnd) else {
            return false;
        };
        r.wake.consume(token) && !r.flushing && !sent
    }))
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
                .filter(|r| !r.flushing)
                .and_then(|r| r.pending.pop_front())
        });
        if let Some(mut request) = request {
            if !request.announced && matches!(request.operation, actions::Operation::Invoke) {
                // Validate again before announcing a delayed invocation;
                // another modal action can revoke it while it waits.
                let allowed = unsafe { ffi::IsWindowEnabled(hwnd) } != 0
                    && RUNTIME.with(|slot| {
                        let owner = slot.borrow();
                        owner.as_ref().is_some_and(|r| {
                            let state = r.bridge.lock();
                            state
                                .resolve(&request.ticket)
                                .is_some_and(|node| actions::allowed(node, &request.operation) >= 0)
                        })
                    });
                if !allowed {
                    return Some(0);
                }
                // Announce outside App's borrow in the next outer flush.
                request.announced = true;
                RUNTIME.with(|slot| {
                    if let Some(r) = slot.borrow_mut().as_mut() {
                        r.events.push(Event::Invoked(request.ticket.clone()));
                        r.pending.push_front(request);
                        continuation(r);
                    }
                });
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
    InFlight,
    WakeOnly,
    Batch,
}

fn maintenance(flushing: bool, pending: bool, events: bool, retired: bool) -> Maintenance {
    if flushing {
        Maintenance::InFlight
    } else if events || retired {
        Maintenance::Batch
    } else if pending {
        Maintenance::WakeOnly
    } else {
        Maintenance::Idle
    }
}

// Reuse a bounded allocation only when the live owner has no newer work.
// Never replace reentrant events or retain a large historical allocation.
fn recycle<T>(live: &mut Vec<T>, drained: Vec<T>) {
    debug_assert!(drained.is_empty());
    if live.is_empty() && drained.capacity() <= 256 && drained.capacity() > live.capacity() {
        *live = drained;
    }
}

// A failed wake must not leave a rejected command executable on an unrelated
// message, nor an undelivered Invoke announcement for the discarded command.
// Retirement and other semantic notifications remain owned for cleanup.
fn post_continuation(
    pending: &mut VecDeque<Request>,
    events: &mut Vec<Event>,
    retired: bool,
    post: impl FnOnce() -> bool,
) {
    if pending.is_empty() && events.is_empty() && !retired {
        return;
    }
    if !post() {
        pending.clear();
        events.retain(|event| !matches!(event, Event::Invoked(_)));
    }
}

fn continuation(r: &mut Runtime) {
    let hwnd = r.bridge.hwnd;
    let retired = !r.retired.is_empty();
    post_continuation(&mut r.pending, &mut r.events, retired, || {
        r.wake.ensure(|token| {
            // SAFETY: only the owner HWND is targeted; no pointer crosses.
            unsafe { ffi::PostMessageW(hwnd, WAKE, token, 0) != 0 }
        })
    });
}

pub fn flush() {
    use std::sync::atomic::Ordering::Relaxed;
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
            trace.idle.fetch_add(1, Relaxed);
        }
        Some(plan)
    });
    let Some(plan @ (Maintenance::WakeOnly | Maintenance::Batch)) = plan else {
        return;
    };
    // Native disconnection must not occur inside SendMessage.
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
        let mut owner = slot.try_borrow_mut().ok()?;
        let r = owner.as_mut()?;
        if plan == Maintenance::WakeOnly {
            if let Some(trace) = &r.bridge.ci_lifetime {
                trace.wake_only.fetch_add(1, Relaxed);
            }
            continuation(r);
            return None;
        }
        r.flushing = true;
        if let Some(trace) = &r.bridge.ci_lifetime {
            trace.batch.fetch_add(1, Relaxed);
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
            recycle(&mut r.events, events);
            recycle(&mut r.retired, retired);
            r.flushing = false;
            // A wake consumed inside native event delivery is never lost.
            // Deliver the retained current-owner queue only after the batch.
            continuation(r);
        }
    });
}

fn emit_events(bridge: &Arc<Bridge>, events: &mut Vec<Event>) {
    if events.is_empty() {
        return;
    }
    if let Some(trace) = &bridge.ci_lifetime {
        trace
            .listener
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    if unsafe { ffi::UiaClientsAreListening() } == 0 {
        events.clear();
        return;
    }
    for event in events.drain(..) {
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
                Event::Property(_, pair, id) => {
                    if let Ok(mut a) = pair.0.variant() {
                        if let Ok(mut b) = pair.1.variant() {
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

#[cfg(test)]
mod owned_queue_tests {
    use super::*;

    fn ticket(serial: u32) -> Ticket {
        Ticket {
            id: "studio.play".into(),
            serial,
        }
    }

    #[test]
    fn reentrant_flush_and_bounded_buffer_reuse_preserve_pending_work() {
        assert_eq!(maintenance(false, false, false, false), Maintenance::Idle);
        assert_eq!(
            maintenance(false, true, false, false),
            Maintenance::WakeOnly
        );
        for (pending, events, retired) in [
            (false, true, false),
            (true, true, true),
            (false, false, true),
        ] {
            assert_eq!(
                maintenance(false, pending, events, retired),
                Maintenance::Batch
            );
            assert_eq!(
                maintenance(true, pending, events, retired),
                Maintenance::InFlight
            );
        }
        assert_eq!(
            maintenance(true, false, false, false),
            Maintenance::InFlight
        );
        let mut current: Vec<u32> = Vec::new();
        recycle(&mut current, Vec::with_capacity(64));
        assert_eq!(current.capacity(), 64);
        current.push(42);
        recycle(&mut current, Vec::with_capacity(128));
        assert_eq!(current, [42]);
        current.clear();
        recycle(&mut current, Vec::with_capacity(1024));
        assert_eq!(current.capacity(), 64);
        recycle(&mut current, Vec::with_capacity(128));
        assert_eq!(current.capacity(), 128);
        recycle(&mut current, Vec::with_capacity(1));
        assert_eq!(current.capacity(), 128);
    }

    #[test]
    fn failed_continuation_removes_commands_and_unpaired_invoke_events_only() {
        let mut pending = VecDeque::new();
        assert_eq!(enqueue_invoke(&mut pending, ticket(1), || true), ffi::OK);
        pending.front_mut().unwrap().announced = true;
        let mut events = vec![Event::Structure, Event::Invoked(ticket(1))];
        post_continuation(&mut pending, &mut events, false, || true);
        assert_eq!(pending.len(), 1);
        assert_eq!(events.len(), 2);
        post_continuation(&mut pending, &mut events, true, || false);
        assert!(pending.is_empty());
        assert!(matches!(events.as_slice(), [Event::Structure]));
        events.clear();
        post_continuation(&mut pending, &mut events, false, || {
            panic!("empty maintenance must not post")
        });
        let mut called = false;
        post_continuation(&mut pending, &mut events, true, || {
            called = true;
            false
        });
        assert!(called);
    }

    #[test]
    fn failed_initial_wake_cannot_leave_a_later_executable_invoke() {
        let mut pending = VecDeque::new();
        assert_eq!(enqueue_invoke(&mut pending, ticket(1), || true), ffi::OK);
        assert_eq!(
            enqueue_invoke(&mut pending, ticket(2), || false),
            ffi::UNAVAILABLE
        );
        assert_eq!(pending.len(), 1);
        assert_eq!(pending.pop_front().unwrap().ticket, ticket(1));
        assert!(pending.pop_front().is_none());
        for serial in 1..=32 {
            assert_eq!(
                enqueue_invoke(&mut pending, ticket(serial), || true),
                ffi::OK
            );
        }
        assert_eq!(
            enqueue_invoke(&mut pending, ticket(33), || panic!(
                "full queue cannot post"
            )),
            ffi::REJECTED
        );
        assert_eq!(pending.len(), 32);
        assert_eq!(pending.back().unwrap().ticket, ticket(32));
    }
}

#[cfg(test)]
mod compact_events_tests {
    use super::*;
    use crate::accessibility::{Bounds, Range, Role, Scroll};

    fn equivalent(node: &Node, id: i32) {
        let mut reference = provider::property_value(node, id, 0).unwrap();
        let mut compact = EventValue::read(node, id).variant().unwrap();
        // SAFETY: inspect only the active union member of known variants;
        // both BSTRs are allocated by the same real COM conversion.
        unsafe {
            assert_eq!(reference.vt, compact.vt, "property {id}");
            match reference.vt {
                0 => {}
                3 => assert_eq!(reference.data.integer, compact.data.integer),
                5 => assert_eq!(
                    reference.data.number.to_bits(),
                    compact.data.number.to_bits()
                ),
                8 => {
                    let a = reference.data.pointer.cast::<u16>();
                    let b = compact.data.pointer.cast::<u16>();
                    let a = std::slice::from_raw_parts(a, ffi::SysStringLen(a) as usize);
                    let b = std::slice::from_raw_parts(b, ffi::SysStringLen(b) as usize);
                    assert_eq!(a, b);
                }
                11 => assert_eq!(reference.data.boolean, compact.data.boolean),
                _ => panic!("unexpected property variant"),
            }
            ffi::VariantClear(&mut reference);
            ffi::VariantClear(&mut compact);
        }
    }

    #[test]
    fn compact_property_values_match_original_native_variants_including_absence() {
        let mut node = Node::new("fixture", "Имя 🎹", Role::Pane, Bounds::default());
        node.help = "unrelated".repeat(10_000);
        let ids = [
            30005, 30007, 30009, 30013, 30010, 30008, 30022, 30045, 30046, 30047, 30048, 30049,
            30050, 30051, 30052, 30086, 30079, 30060, 30061, 30055, 30056, 30058,
        ];
        for id in ids {
            equivalent(&node, id);
        }
        node.value = Some("Значение 🎹\0test".into());
        node.range = Some(Range {
            value: 12.,
            min: 0.,
            max: 100.,
            step: 2.,
        });
        node.toggle = Some(true);
        node.selected = Some(false);
        node.selection_required = true;
        node.multiple = true;
        node.focusable = true;
        node.read_only = true;
        node.shortcut = "Ctrl+S".into();
        node.scroll = Some(Scroll::new(2, 3, 17));
        node.enabled = false;
        node.focused = true;
        node.offscreen = true;
        for id in ids {
            equivalent(&node, id);
        }
        let before = EventValue::read(&node, 30010);
        node.value
            .as_mut()
            .unwrap()
            .push_str("new large editor value");
        node.help.clear();
        assert_eq!(before, EventValue::read(&node, 30010));
        assert_eq!(before, EventValue::Bool(false));
        assert!(
            std::mem::size_of::<(EventValue, EventValue)>() < std::mem::size_of::<(Node, Node)>()
        );
    }
}
