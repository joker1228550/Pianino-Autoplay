//! Server-side UI Automation for the custom GDI client. The owner publishes
//! semantic snapshots after App's mutable borrow ends. COM never owns App.
//! Invoke posts an owned command; all writes revalidate the current snapshot.
mod actions;
#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod data_tests;
#[cfg(test)]
mod export_replace_tests;
#[cfg(test)]
mod export_tests;
mod ffi;
#[cfg(test)]
mod learning_offer_tests;
#[cfg(test)]
mod owner_metrics_tests;
#[cfg(test)]
mod piano_edit_tests;
mod provider;
mod scene;
#[cfg(test)]
mod shortcut_confirmation_tests;
#[cfg(test)]
mod source_archive_tests;
use super::*;
use crate::accessibility::{
    CaptureKind, CapturePolicy, Node, PollStamp, Published, RangeValueUpdate, Ticket,
};
use std::{
    collections::{BTreeMap, VecDeque},
    ptr::null_mut,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
const WAKE: u32 = 0x81d0;
const SEEK_ID: &str = "studio.seek";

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

#[derive(Default)]
struct CursorEvents {
    last: Option<(u32, Instant)>,
}

impl CursorEvents {
    fn full_publication(&mut self, state: &Published, now: Instant) {
        self.last = state
            .lookup_node(SEEK_ID)
            .filter(|(node, _)| node.enabled && !node.offscreen && node.range.is_some())
            .map(|(_, serial)| (serial, now));
    }

    fn due(&self, serial: u32, now: Instant) -> bool {
        self.last.is_none_or(|(last_serial, last)| {
            serial != last_serial
                || now.saturating_duration_since(last) >= Duration::from_millis(250)
        })
    }
}

fn queue_cursor_property(events: &mut Vec<Event>, ticket: Ticket, before: f64, after: f64) -> bool {
    if let Some(Event::Property(_, values, _)) = events
        .iter_mut()
        .find(|event| matches!(event, Event::Property(existing, _, 30047) if *existing == ticket))
    {
        values.1 = EventValue::Number(after);
        return true;
    }
    if events.len() >= 128 {
        return false;
    }
    events.push(Event::Property(
        ticket,
        Box::new((EventValue::Number(before), EventValue::Number(after))),
        30047,
    ));
    true
}

fn publish_cursor(
    bridge: &Bridge,
    cursor_events: &mut CursorEvents,
    events: &mut Vec<Event>,
    update: RangeValueUpdate,
    now: Instant,
) {
    if !bridge.lock().apply_range_value_update(&update) {
        return;
    }
    let (before, after) = update.values();
    // Keep a pending event's newest value without allocating another event.
    // The getter is updated on every tick; unsolicited progress notifications
    // are bounded to four per second, independent of the audio buffer rate.
    if let Some(Event::Property(_, values, _)) = events.iter_mut().find(
        |event| matches!(event, Event::Property(ticket, _, 30047) if *ticket == update.ticket),
    ) {
        values.1 = EventValue::Number(after);
        cursor_events.last = Some((update.ticket.serial, now));
    } else if cursor_events.due(update.ticket.serial, now) {
        let serial = update.ticket.serial;
        if queue_cursor_property(events, update.ticket, before, after) {
            cursor_events.last = Some((serial, now));
        }
    }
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
    cursor_events: CursorEvents,
}
thread_local! {static RUNTIME:RefCell<Option<Runtime>>=const{RefCell::new(None)};}
thread_local! {static RETURN_FOCUS:RefCell<Option<FocusBookmark>>=const{RefCell::new(None)};}

/// A hidden screen can rematerialize providers with new serials. Retain its
/// semantic identity, never a stale provider ticket or a raw COM object.
#[derive(Clone)]
pub(super) struct FocusBookmark {
    id: String,
    identity: String,
}

pub(super) fn bookmark_focus() -> Option<FocusBookmark> {
    RUNTIME.with(|slot| {
        let owner = slot.try_borrow().ok()?;
        let runtime = owner.as_ref()?;
        let state = runtime.bridge.lock();
        let node = runtime
            .focus
            .as_ref()
            .and_then(|ticket| state.resolve(ticket))
            .or_else(|| state.scene().focus().and_then(|id| state.scene().node(id)))?;
        (node.focusable && node.enabled && !node.offscreen).then(|| FocusBookmark {
            id: node.id.clone(),
            identity: node.identity.clone(),
        })
    })
}

pub(super) fn restore_focus(bookmark: Option<FocusBookmark>) {
    RETURN_FOCUS.with(|slot| *slot.borrow_mut() = bookmark);
}
/// A skipped paint/hover/CI read has no new semantic data to publish.
pub struct Frame {
    scene: Option<scene::Frame>,
    cursor: Option<RangeValueUpdate>,
}

impl Frame {
    fn full(scene: scene::Frame) -> Self {
        Self {
            scene: Some(scene),
            cursor: None,
        }
    }
}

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
            1009 => r.pending.len() as isize,
            1010 => r.events.len() as isize,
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
            .map(|(which, player)| (*which, player.read().0 as u8))
            .or_else(|| {
                app.audition_busy().then(|| {
                    (
                        app.audition_kind().unwrap_or(0),
                        if app.audition_kind().is_some() {
                            Phase::Opening as u8
                        } else {
                            Phase::Stopping as u8
                        },
                    )
                })
            }),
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

pub fn initial_frame(hwnd: Handle, app: &App) -> Frame {
    Frame::full(scene::build(hwnd, app))
}

pub fn capture_dispatch(hwnd: Handle, app: &App, msg: u32, wp: usize) -> Frame {
    capture_with_kind(hwnd, app, CaptureKind::win32_message(msg, wp))
}

// Native child dialogs can commit directly to the owner outside its
// message route. Their explicit mutation must invalidate the poll cache.
pub fn capture_after_mutation(hwnd: Handle, app: &App) -> Frame {
    capture_with_kind(hwnd, app, CaptureKind::Ordinary)
}

fn capture_with_kind(hwnd: Handle, app: &App, kind: CaptureKind) -> Frame {
    let (capture, cursor) = RUNTIME.with(|slot| {
        let Ok(mut owner) = slot.try_borrow_mut() else {
            return (true, None);
        };
        let Some(runtime) = owner.as_mut().filter(|r| r.bridge.hwnd == hwnd) else {
            return (true, None);
        };
        let capture = runtime
            .capture
            .after_dispatch(kind, || poll_stamp(hwnd, app));
        let cursor = if !capture && matches!(kind, CaptureKind::TransportPoll) {
            scene::seek_range(app)
                .and_then(|next| runtime.bridge.lock().range_value_update(SEEK_ID, next))
        } else {
            None
        };
        (capture, cursor)
    });
    Frame {
        scene: capture.then(|| scene::build(hwnd, app)),
        cursor,
    }
}
pub fn attach(hwnd: Handle, frame: Frame) {
    let Some(mut frame) = frame.scene else {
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
    let mut cursor_events = CursorEvents::default();
    cursor_events.full_publication(&state, Instant::now());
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
            cursor_events,
        });
    });
}
pub fn publish(hwnd: Handle, frame: Frame) {
    let Some(mut frame) = frame.scene else {
        if let Some(update) = frame.cursor {
            RUNTIME.with(|slot| {
                if let Ok(mut owner) = slot.try_borrow_mut()
                    && let Some(runtime) = owner.as_mut().filter(|r| r.bridge.hwnd == hwnd)
                {
                    publish_cursor(
                        &runtime.bridge,
                        &mut runtime.cursor_events,
                        &mut runtime.events,
                        update,
                        Instant::now(),
                    );
                }
            });
        }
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
        let returning = RETURN_FOCUS
            .with(|slot| slot.borrow_mut().take())
            .and_then(|target| {
                let valid = frame.scene.node(&target.id).is_some_and(|node| {
                    node.identity == target.identity
                        && node.focusable
                        && node.enabled
                        && !node.offscreen
                });
                if valid {
                    for node in &mut frame.scene.nodes {
                        node.focused = node.id == target.id;
                    }
                    Some(target.id)
                } else {
                    None
                }
            });
        let previous_serial = state.serial_ceiling();
        let Some(old) = state.replace_scene(std::mem::take(&mut frame.scene)) else {
            r.pending.clear();
            r.focus = None;
            r.events.clear();
            r.cursor_events = CursorEvents::default();
            r.retired
                .extend(std::mem::take(&mut r.objects).into_values());
            r.frame = frame;
            return;
        };
        if let Some(id) = returning {
            r.focus = state.ticket(&id);
        }
        let next = state.scene();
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
        // Decorative animation and hover do not raise events. The exposed
        // functional seek value is semantic; timer-only updates use its bounded
        // scalar path, while explicit/phase changes publish immediately here.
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
                if changed
                    && property == 30047
                    && node.id == SEEK_ID
                    && let (Some(before), Some(after)) = (before.range, node.range)
                {
                    queue_cursor_property(&mut r.events, ticket(), before.value, after.value);
                } else if changed && r.events.len() < 128 {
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
        r.cursor_events.full_publication(&state, Instant::now());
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
        Some(r.bridge.clone())
    });
    let Some(bridge) = owned else {
        return Some(0);
    };
    let p = reference_from(&bridge, provider::SIMPLE_SLOT, |state| {
        state.lookup_node("pianino.studio")
    });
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
    reference_from(bridge, kind, |state| {
        state.resolve(ticket).map(|node| (node, ticket.serial))
    })
}

// Resolve and retain under one owned snapshot. No reference to a Node
// escapes this function; a newly created provider owns its full ticket.
fn reference_from(
    bridge: &Arc<Bridge>,
    kind: usize,
    target: impl for<'a> FnOnce(&'a Published) -> Option<(&'a Node, u32)>,
) -> *mut ffi::Interface {
    RUNTIME.with(|slot| {
        let Ok(mut owner) = slot.try_borrow_mut() else {
            return null_mut();
        };
        let Some(r) = owner.as_mut().filter(|r| Arc::ptr_eq(&r.bridge, bridge)) else {
            return null_mut();
        };
        let state = bridge.lock();
        let Some((node, serial)) = target(&state) else {
            return null_mut();
        };
        // Creation and retain are local; neither can re-enter the app.
        let ptr = *r.objects.entry(serial).or_insert_with(|| {
            provider::create(
                bridge.clone(),
                Ticket {
                    id: node.id.clone(),
                    serial,
                },
                node,
            )
        });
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
            enqueue_invoke(&mut r.pending, ticket, || {
                // SAFETY: asynchronous post; no request pointer crosses.
                unsafe { ffi::PostMessageW(bridge.hwnd, WAKE, 0, 0) != 0 }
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
    unsafe {
        ffi::PostMessageW(bridge.hwnd, WAKE, 0, 0);
    }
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
    publish(hwnd, Frame::full(scene::build(hwnd, app)));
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
    // UIA commands do not pass through music's ordinary mouse/key route.
    // Start (or retire) the same owned cover pump before publishing the new
    // editor/list state; otherwise a card can leave Current queued forever
    // after its list timer was stopped. This also follows a UIA-only scroll.
    let layout = app_layout(hwnd, app);
    music::covers::sync(hwnd, app, &layout);
    music::rows::sync(hwnd, app, &layout);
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

fn workspace_focus(
    state: &Published,
    commands: &BTreeMap<String, scene::Command>,
    ticket: Option<&Ticket>,
) -> Option<workspace::Action> {
    let ticket = ticket?;
    let node = state.resolve(ticket)?;
    if !node.focusable || !node.enabled || node.offscreen {
        return None;
    }
    match commands.get(&ticket.id)? {
        scene::Command::Workspace(action) => Some(*action),
        _ => None,
    }
}

/// The same live semantic focus used by scene publication. Product actions
/// may have a separate roving-focus fallback; a lesson bookmark must retain
/// the element that actually owns keyboard focus before its view is hidden.
pub(super) fn focused_workspace_action() -> Option<workspace::Action> {
    RUNTIME.with(|slot| {
        let owner = slot.try_borrow().ok()?;
        let runtime = owner.as_ref()?;
        workspace_focus(
            &runtime.bridge.lock(),
            &runtime.frame.commands,
            runtime.focus.as_ref(),
        )
    })
}

pub(super) fn product_focus() {
    RETURN_FOCUS.with(|slot| slot.borrow_mut().take());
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
        let root = state.scene().nodes.first()?;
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
                // Validate again before announcing a delayed invocation;
                // another modal action can revoke it while it waits.
                let allowed = RUNTIME.with(|slot| {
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
                        .scene()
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
            r.cursor_events = CursorEvents::default();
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
mod cursor_publication_tests {
    use super::*;
    use crate::accessibility::{Bounds, Range, Role, Scene};
    use std::sync::atomic::Ordering::Relaxed;

    fn range(value: f64) -> Range {
        Range {
            value,
            min: 0.,
            max: 5.,
            step: 5.,
        }
    }

    fn fixture() -> Arc<Bridge> {
        let mut seek = Node::new(
            SEEK_ID,
            "Позиция",
            Role::Slider,
            Bounds {
                x: 36.,
                y: 400.,
                width: 700.,
                height: 20.,
            },
        );
        seek.range = Some(range(1.25));
        seek.range_continuous = true;
        let mut state = Published::default();
        assert!(state.publish(Scene {
            context: "source-one".into(),
            nodes: vec![
                Node::new("pianino.studio", "Студия", Role::Pane, Bounds::default()),
                seek,
            ],
        }));
        Arc::new(Bridge {
            hwnd: 0,
            // SAFETY: a scalar query binds the test provider to this thread.
            thread: unsafe { ffi::GetCurrentThreadId() },
            state: Mutex::new(state),
            ci_callbacks: None,
            ci_lifetime: Some(Lifetime::default()),
        })
    }

    struct RetainedRange {
        object: *mut provider::Object,
        pattern: *mut ffi::Interface,
    }

    impl RetainedRange {
        fn new(bridge: &Arc<Bridge>) -> Self {
            let (ticket, node) = {
                let state = bridge.lock();
                let ticket = state.ticket(SEEK_ID).unwrap();
                let node = state.resolve(&ticket).unwrap().clone();
                (ticket, node)
            };
            let object = provider::create(bridge.clone(), ticket, &node);
            let mut retained = Self {
                object,
                pattern: null_mut(),
            };
            let simple = provider::interface(object, provider::SIMPLE_SLOT);
            // SAFETY: the test owns this real provider and its ABI tables;
            // GetPatternProvider adds the reference released by Drop below.
            let table = unsafe { &*(*simple).vtable.cast::<ffi::SimpleVtable>() };
            assert_eq!(
                (table.pattern)(simple, 10003, &mut retained.pattern),
                ffi::OK
            );
            assert!(!retained.pattern.is_null());
            retained
        }

        fn value(&self) -> Result<f64, ffi::Hr> {
            // SAFETY: the retained RangeValuePattern owns a live COM reference.
            let table = unsafe { &*(*self.pattern).vtable.cast::<ffi::RangeVtable>() };
            let mut value = -1.;
            let result = (table.value)(self.pattern, &mut value);
            if result < 0 { Err(result) } else { Ok(value) }
        }
    }

    impl Drop for RetainedRange {
        fn drop(&mut self) {
            if !self.pattern.is_null() {
                provider::release_interface(self.pattern);
            }
            provider::release_owner(self.object);
        }
    }

    fn tick(
        bridge: &Bridge,
        events: &mut Vec<Event>,
        notices: &mut CursorEvents,
        value: f64,
        now: Instant,
    ) {
        let update = bridge
            .lock()
            .range_value_update(SEEK_ID, range(value))
            .unwrap();
        publish_cursor(bridge, notices, events, update, now);
    }

    #[test]
    fn timer_only_progress_reaches_the_same_native_range_value_provider() {
        let bridge = fixture();
        let retained = RetainedRange::new(&bridge);
        let ticket = bridge.lock().ticket(SEEK_ID).unwrap();
        let serials = bridge.lock().serial_ceiling();
        let mut policy = CapturePolicy::default();
        let stamp = PollStamp {
            phase: Phase::Playing as u8,
            ..PollStamp::default()
        };
        let message = CaptureKind::win32_message(0x113, 1);
        assert!(policy.after_dispatch(message, || stamp.clone()));
        let start = Instant::now();
        let mut notices = CursorEvents::default();
        notices.full_publication(&bridge.lock(), start);
        let mut events = Vec::new();
        assert_eq!(retained.value(), Ok(1.25));
        for (millis, value) in [(16, 1.266), (32, 1.282), (64, 1.314), (250, 1.5)] {
            // These are ordinary TIMER1 decisions after the initial Playing
            // scene. No diagnostic GET, Invoke, paint or full scene is used.
            assert!(!policy.after_dispatch(message, || stamp.clone()));
            tick(
                &bridge,
                &mut events,
                &mut notices,
                value,
                start + Duration::from_millis(millis),
            );
            assert_eq!(retained.value(), Ok(value));
            assert_eq!(bridge.lock().ticket(SEEK_ID), Some(ticket.clone()));
            assert_eq!(bridge.lock().serial_ceiling(), serials);
        }
        assert_eq!(
            bridge.ci_lifetime.as_ref().unwrap().created.load(Relaxed),
            1
        );
        assert_eq!(events.len(), 1);
        let pending = bridge
            .lock()
            .range_value_update(SEEK_ID, range(1.75))
            .unwrap();
        let mut next = bridge.lock().scene().clone();
        next.context = "source-two".into();
        next.nodes[1].range = Some(range(0.));
        assert!(bridge.lock().publish(next));
        publish_cursor(
            &bridge,
            &mut notices,
            &mut events,
            pending,
            start + Duration::from_millis(500),
        );
        assert_eq!(retained.value(), Err(ffi::UNAVAILABLE));
        assert_eq!(bridge.lock().scene().nodes[1].range, Some(range(0.)));
        let replacement = RetainedRange::new(&bridge);
        assert_eq!(replacement.value(), Ok(0.));
        bridge.lock().close();
        assert_eq!(replacement.value(), Err(ffi::UNAVAILABLE));
    }

    #[test]
    fn timer_cursor_notifications_are_bounded_coalesced_and_quiet_when_hidden_or_idle() {
        let bridge = fixture();
        let retained = RetainedRange::new(&bridge);
        let start = Instant::now();
        let mut notices = CursorEvents::default();
        notices.full_publication(&bridge.lock(), start);
        let mut events = Vec::new();
        for millis in [16, 64, 249] {
            tick(
                &bridge,
                &mut events,
                &mut notices,
                1.25 + millis as f64 / 1000.,
                start + Duration::from_millis(millis),
            );
            assert!(events.is_empty());
        }
        tick(
            &bridge,
            &mut events,
            &mut notices,
            1.5,
            start + Duration::from_millis(250),
        );
        assert_eq!(events.len(), 1);
        tick(
            &bridge,
            &mut events,
            &mut notices,
            1.516,
            start + Duration::from_millis(266),
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], Event::Property(_, values, 30047)
            if values.1 == EventValue::Number(1.516)));
        events.clear(); // The outer owner pump emitted the coalesced event.
        tick(
            &bridge,
            &mut events,
            &mut notices,
            1.75,
            start + Duration::from_millis(500),
        );
        assert!(events.is_empty());
        assert_eq!(retained.value(), Ok(1.75));
        tick(
            &bridge,
            &mut events,
            &mut notices,
            1.766,
            start + Duration::from_millis(516),
        );
        assert_eq!(events.len(), 1);
        for _ in 0..1000 {
            assert!(
                bridge
                    .lock()
                    .range_value_update(SEEK_ID, range(1.766))
                    .is_none()
            );
        }
        assert_eq!(events.len(), 1);
        let update = bridge
            .lock()
            .range_value_update(SEEK_ID, range(2.))
            .unwrap();
        let mut hidden = bridge.lock().scene().clone();
        hidden.nodes[1].offscreen = true;
        assert!(bridge.lock().publish(hidden));
        publish_cursor(
            &bridge,
            &mut notices,
            &mut events,
            update,
            start + Duration::from_secs(1),
        );
        assert_eq!(retained.value(), Ok(1.766));
        assert!(
            bridge
                .lock()
                .range_value_update(SEEK_ID, range(2.))
                .is_none()
        );
        assert_eq!(
            bridge.ci_lifetime.as_ref().unwrap().created.load(Relaxed),
            1
        );
        assert_eq!(events.len(), 1);
    }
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
mod workspace_focus_tests {
    use super::*;
    use crate::accessibility::{Bounds, Role, Scene};
    use workspace::{Action, LearningControl as Control};

    #[test]
    fn lesson_bookmark_uses_live_semantic_focus_and_rejects_retired_or_disabled_owner() {
        let action = Action::Learning(Control::FlipNote);
        let mut note = Node::button(action.id(true), "Сменить руку", Bounds::default());
        note.identity = "lesson-owner-3/visit-1".into();
        let scene = |node: Node| Scene {
            context: "learning".into(),
            nodes: vec![
                Node::new("pianino.studio", "Студия", Role::Pane, Bounds::default()),
                node,
            ],
        };
        let mut state = Published::default();
        assert!(state.publish(scene(note.clone())));
        let original = state.ticket(&note.id).unwrap();
        let commands = BTreeMap::from([(note.id.clone(), scene::Command::Workspace(action))]);
        let previous = Some(Action::Learning(Control::Count));
        assert_eq!(
            workspace_focus(&state, &commands, Some(&original)).or(previous),
            Some(action)
        );
        assert_eq!(
            workspace_focus(&state, &commands, None).or(previous),
            previous
        );

        note.identity = "lesson-owner-3/visit-2".into();
        assert!(state.publish(scene(note.clone())));
        assert_eq!(workspace_focus(&state, &commands, Some(&original)), None);
        let current = state.ticket(&note.id).unwrap();
        assert_eq!(
            workspace_focus(&state, &commands, Some(&current)),
            Some(action)
        );
        note.enabled = false;
        assert!(state.publish(scene(note.clone())));
        assert_eq!(workspace_focus(&state, &commands, Some(&current)), None);
        note.enabled = true;
        note.offscreen = true;
        assert!(state.publish(scene(note.clone())));
        assert_eq!(workspace_focus(&state, &commands, Some(&current)), None);
        note.offscreen = false;
        assert!(state.publish(scene(note)));
        let unrelated = BTreeMap::from([(original.id.clone(), scene::Command::Home(0))]);
        assert_eq!(workspace_focus(&state, &unrelated, Some(&current)), None);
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
