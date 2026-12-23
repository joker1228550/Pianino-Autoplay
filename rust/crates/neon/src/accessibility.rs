//! Platform-independent semantic tree. A published element keeps its identity
//! while its value changes; removal or a different document invalidates it.
use std::collections::{BTreeMap, BTreeSet};
pub mod text;

/// Only properties that the transport timer can change in the exposed tree.
/// Playback frames are intentionally absent; reaching Ready with a nonzero
/// position matters only because it enables the Stop button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollStamp {
    pub phase: u8,
    pub volume: u8,
    pub focused: bool,
    pub native_focused: bool,
    pub loading: bool,
    pub hud_error: Option<String>,
    pub audition: Option<(u8, u8)>,
    pub source_message: Option<&'static str>,
    pub source_error: bool,
    pub source_export_note: Option<String>,
    pub ready_has_position: bool,
    pub review_revision: Option<(u64, u64)>,
}

#[derive(Clone, Copy, Default)]
pub enum CaptureKind {
    #[default]
    Ordinary,
    Transient,
    TransportPoll,
}

/// Classify before dispatch; compare semantic state only after the handler.
/// In particular, the final timer may both change a control and stop itself.
#[derive(Default)]
pub struct CapturePolicy {
    kind: CaptureKind,
    poll_stamp: Option<PollStamp>,
}
impl CapturePolicy {
    pub fn begin(&mut self, kind: CaptureKind) {
        self.kind = kind;
    }
    /// A synchronous UIA action already published the fresh scene.
    /// Never compare a subsequent timer with the pre-action stamp.
    #[cfg(any(windows, test))]
    pub(crate) fn reset_poll(&mut self) {
        self.poll_stamp = None;
    }

    pub fn after_dispatch(&mut self, stamp: impl FnOnce() -> PollStamp) -> bool {
        match self.kind {
            CaptureKind::Transient => false,
            CaptureKind::Ordinary => {
                // A non-timer action may publish a different semantic
                // value and the next timer can restore the old value.
                // Never suppress that restoration using a stale stamp.
                self.poll_stamp = None;
                true
            }
            CaptureKind::TransportPoll => {
                let next = stamp();
                if self.poll_stamp.as_ref() == Some(&next) {
                    false
                } else {
                    self.poll_stamp = Some(next);
                    true
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Bounds {
    pub fn contains(self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Pane,
    Button,
    CheckBox,
    Edit,
    Slider,
    List,
    ListItem,
    Text,
}
impl Role {
    pub fn control_type(self) -> i32 {
        match self {
            Self::Button => 50000,
            Self::CheckBox => 50002,
            Self::Edit => 50004,
            Self::ListItem => 50007,
            Self::List => 50008,
            Self::Slider => 50015,
            Self::Text => 50020,
            Self::Pane => 50033,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}
/// A vertical row viewport. Scrolling changes its first row, never a selection.
/// The horizontal axis is absent; UIA uses -1 / 100 for its percent / view size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scroll {
    pub first: usize,
    pub visible: usize,
    pub total: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollError {
    Argument,
    Axis,
}
impl Scroll {
    pub fn new(first: usize, visible: usize, total: usize) -> Self {
        let visible = visible.max(1);
        Self {
            first: first.min(total.saturating_sub(visible)),
            visible,
            total,
        }
    }
    pub fn scrollable(self) -> bool {
        self.total > self.visible
    }
    pub fn percent(self) -> f64 {
        if self.scrollable() {
            self.first as f64 * 100. / (self.total - self.visible) as f64
        } else {
            -1.
        }
    }
    pub fn view_size(self) -> f64 {
        if self.total == 0 {
            100.
        } else {
            self.visible.min(self.total) as f64 * 100. / self.total as f64
        }
    }
    pub fn by_amount(self, horizontal: i32, vertical: i32) -> Result<usize, ScrollError> {
        if !(0..=4).contains(&horizontal) || !(0..=4).contains(&vertical) {
            return Err(ScrollError::Argument);
        }
        if horizontal != 2 || vertical != 2 && !self.scrollable() {
            return Err(ScrollError::Axis);
        }
        Ok(match vertical {
            0 => self.first.saturating_sub(self.visible),
            1 => self.first.saturating_sub(1),
            3 => self.first.saturating_add(self.visible),
            4 => self.first.saturating_add(1),
            _ => self.first,
        }
        .min(self.total.saturating_sub(self.visible)))
    }
    pub fn by_percent(self, horizontal: f64, vertical: f64) -> Result<usize, ScrollError> {
        let valid =
            |value: f64| value.is_finite() && (value == -1. || (0. ..=100.).contains(&value));
        if !valid(horizontal) || !valid(vertical) {
            return Err(ScrollError::Argument);
        }
        if horizontal != -1. || vertical != -1. && !self.scrollable() {
            return Err(ScrollError::Axis);
        }
        if vertical == -1. {
            Ok(self.first)
        } else {
            let end = self.total.saturating_sub(self.visible);
            Ok((vertical * end as f64 / 100.).round().min(end as f64) as usize)
        }
    }
    pub fn reveal(self, row: usize) -> usize {
        if row < self.first {
            row
        } else if row >= self.first.saturating_add(self.visible) {
            row.saturating_sub(self.visible - 1)
        } else {
            self.first
        }
        .min(self.total.saturating_sub(self.visible))
    }
}
impl Range {
    pub fn contains(self, value: f64) -> bool {
        value.is_finite() && value >= self.min && value <= self.max
    }

    pub fn accepts(self, value: f64) -> bool {
        if !self.contains(value) || !self.step.is_finite() || self.step <= 0. {
            return false;
        }
        let steps = (value - self.min) / self.step;
        (steps - steps.round()).abs() < 0.000001
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub id: String,
    pub parent: String,
    /// Stable product identity (song digest, source note, displayed session).
    pub identity: String,
    pub name: String,
    pub help: String,
    pub shortcut: String,
    pub role: Role,
    pub bounds: Bounds,
    pub enabled: bool,
    pub focusable: bool,
    /// A list may allow focusing every item while Tab visits only its current
    /// selection. This does not change UIA IsKeyboardFocusable.
    pub tab_stop: bool,
    pub focused: bool,
    pub offscreen: bool,
    pub invoke: bool,
    pub toggle: Option<bool>,
    pub value: Option<String>,
    pub read_only: bool,
    pub range: Option<Range>,
    /// SmallChange is a navigation increment, not a quantization rule,
    /// for a continuous timeline. Other discrete sliders remain snapped.
    pub range_continuous: bool,
    pub scroll: Option<Scroll>,
    pub scroll_item: bool,
    pub selected: Option<bool>,
    pub multiple: bool,
    pub selection_required: bool,
    pub text: Option<std::sync::Arc<text::Document>>,
}
impl Node {
    pub fn new(id: impl Into<String>, name: impl Into<String>, role: Role, bounds: Bounds) -> Self {
        let id = id.into();
        let parent = if id == "pianino.studio" {
            String::new()
        } else {
            "pianino.studio".into()
        };
        Self {
            id,
            parent,
            identity: String::new(),
            name: name.into(),
            help: String::new(),
            shortcut: String::new(),
            role,
            bounds,
            enabled: true,
            focusable: false,
            tab_stop: true,
            focused: false,
            offscreen: false,
            invoke: false,
            toggle: None,
            value: None,
            read_only: false,
            range: None,
            range_continuous: false,
            scroll: None,
            scroll_item: false,
            selected: None,
            multiple: false,
            selection_required: false,
            text: None,
        }
    }
    /// A COM object caches its interface slots. Reuse only the same
    /// semantic identity, parent and interface shape; not obsolete authority.
    pub(crate) fn same_provider(&self, other: &Self) -> bool {
        self.id == other.id
            && self.parent == other.parent
            && self.identity == other.identity
            && self.role == other.role
            && self.invoke == other.invoke
            && self.toggle.is_some() == other.toggle.is_some()
            && self.value.is_some() == other.value.is_some()
            && self.range.is_some() == other.range.is_some()
            && self.scroll.is_some() == other.scroll.is_some()
            && self.selected.is_some() == other.selected.is_some()
            && self.scroll_item == other.scroll_item
            && self.text.is_some() == other.text.is_some()
    }

    pub fn button(id: impl Into<String>, name: impl Into<String>, bounds: Bounds) -> Self {
        let mut n = Self::new(id, name, Role::Button, bounds);
        n.focusable = true;
        n.invoke = true;
        n
    }
}
/// Compute only changes actually exposed by the existing UIA contract.
#[cfg(any(windows, test))]
pub(crate) struct EventDelta {
    pub text: [Option<i32>; 2],
    pub properties: [Option<i32>; 22],
    pub selection: Option<bool>,
}

#[cfg(any(windows, test))]
impl EventDelta {
    pub(crate) fn between(before: &Node, node: &Node) -> Self {
        let text = if let (Some(a), Some(b)) = (&before.text, &node.text) {
            [
                (!std::sync::Arc::ptr_eq(&a.text, &b.text)).then_some(20015),
                (a.selection != b.selection || a.caret != b.caret).then_some(20014),
            ]
        } else {
            [None, None]
        };
        let properties = [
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
                before.value.is_some() && before.read_only != node.read_only,
            ),
            (
                30048,
                before.range.is_some() && before.read_only != node.read_only,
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
        ]
        .map(|(id, changed)| changed.then_some(id));
        Self {
            text,
            properties,
            selection: if before.selected != node.selected {
                node.selected
            } else {
                None
            },
        }
    }

    pub(crate) fn empty(&self) -> bool {
        self.text.iter().all(Option::is_none)
            && self.properties.iter().all(Option::is_none)
            && self.selection.is_none()
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum EventValue {
    Text(String),
    Bool(bool),
    Int(i32),
    Number(f64),
}

#[cfg(any(windows, test))]
impl EventValue {
    /// Retain only the value transmitted in a UIA property event. No note
    /// document, provider, full Node or unrelated text enters the queue.
    pub(crate) fn read(node: &Node, property: i32) -> Option<Self> {
        Some(match property {
            30005 => Self::Text(node.name.clone()),
            30007 => Self::Text(node.shortcut.clone()),
            30008 => Self::Bool(node.focused),
            30009 => Self::Bool(node.focusable),
            30010 => Self::Bool(node.enabled),
            30013 => Self::Text(node.help.clone()),
            30022 => Self::Bool(node.offscreen),
            30045 => Self::Text(node.value.clone()?),
            30046 | 30048 => Self::Bool(node.read_only),
            30047 => Self::Number(node.range?.value),
            30049 => Self::Number(node.range?.min),
            30050 => Self::Number(node.range?.max),
            30051 => Self::Number(node.range?.step * 5.),
            30052 => Self::Number(node.range?.step),
            30055 => Self::Number(node.scroll?.percent()),
            30056 => Self::Number(node.scroll?.view_size()),
            30058 => Self::Bool(node.scroll?.scrollable()),
            30060 => Self::Bool(node.multiple),
            30061 => Self::Bool(node.selection_required),
            30079 => Self::Bool(node.selected?),
            30086 => Self::Int(i32::from(node.toggle?)),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub context: String,
    pub nodes: Vec<Node>,
}
impl Scene {
    pub(crate) fn same_topology(&self, other: &Self) -> bool {
        self.context == other.context
            && self.nodes.len() == other.nodes.len()
            && self
                .nodes
                .iter()
                .zip(&other.nodes)
                .all(|(a, b)| a.same_provider(b))
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    // Value checks remain mandatory even on already validated topology.
    fn valid_values(&self) -> bool {
        self.nodes.len() <= 12_288
            && self.context.len() <= 32_768
            && self
                .nodes
                .first()
                .is_some_and(|n| n.id == "pianino.studio" && n.parent.is_empty())
            && self.nodes.iter().all(|n| {
                !n.id.is_empty()
                    && n.id.len() <= 256
                    && !n.name.is_empty()
                    && n.name.len() <= 16_384
                    && n.help.len() <= 32_768
                    && n.identity.len() <= 32_768
                    && [n.bounds.x, n.bounds.y, n.bounds.width, n.bounds.height]
                        .into_iter()
                        .all(f64::is_finite)
                    && n.bounds.width >= 0.0
                    && n.bounds.height >= 0.0
                    && n.scroll.is_none_or(|s| {
                        s.visible > 0 && s.first <= s.total.saturating_sub(s.visible)
                    })
            })
    }
    pub fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        self.valid_values()
            && self.nodes.iter().all(|n| {
                (n.id == "pianino.studio" || ids.contains(n.parent.as_str()))
                    && ids.insert(n.id.as_str())
            })
    }
    pub fn focus(&self) -> Option<&str> {
        self.nodes
            .iter()
            // A retained selected row may keep focus outside the viewport.
            // Scrolling is not a request to move the keyboard cursor.
            .find(|n| n.focused && n.focusable && n.enabled)
            .map(|n| n.id.as_str())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: String,
    pub serial: u32,
}
/// One bounded topology record per published node, not a per-query list
/// of cloned siblings. Invalid links use an out-of-range sentinel.
#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
struct Links([usize; 5]);

#[cfg(any(windows, test))]
impl Default for Links {
    fn default() -> Self {
        Self([usize::MAX; 5])
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Parent = 0,
    Next = 1,
    Previous = 2,
    First = 3,
    Last = 4,
}

#[derive(Clone, Copy)]
struct Entry {
    index: usize,
    serial: u32,
    parent_serial: u32,
}

#[derive(Default)]
pub struct Published {
    pub scene: Scene,
    pub live: bool,
    serial: u32,
    entries: BTreeMap<String, Entry>,
    #[cfg(any(windows, test))]
    links: Vec<Links>,
}
impl Published {
    pub fn publish(&mut self, next: Scene) -> bool {
        self.replace(next).is_some()
    }

    /// Move the new snapshot, returning the old one for event comparison.
    /// Stable topology needs no fresh indices, strings or ticket serials.
    pub(crate) fn replace(&mut self, next: Scene) -> Option<Scene> {
        let stable = self.live && self.scene.same_topology(&next);
        // The previous live tree already proved parent order and unique
        // IDs. same_topology compares every ID, parent and provider shape.
        // Avoid rebuilding a BTreeSet on a value-only publication.
        let valid = if stable {
            next.valid_values()
        } else {
            next.valid()
        };
        if !valid || self.serial.checked_add(next.nodes.len() as u32).is_none() {
            self.close();
            return None;
        }
        if stable {
            return Some(std::mem::replace(&mut self.scene, next));
        }
        let same = self.live && self.scene.context == next.context;
        let mut entries = BTreeMap::<String, Entry>::new();
        #[cfg(any(windows, test))]
        let mut links = vec![Links::default(); next.nodes.len()];
        for (index, node) in next.nodes.iter().enumerate() {
            // Parent-first validation also binds the authority of a child
            // to the actual parent's generation, not merely its string ID.
            let parent_serial = if index == 0 {
                0
            } else {
                entries.get(&node.parent).expect("validated parent").serial
            };
            let reuse = self.entries.get(&node.id).filter(|entry| {
                (node.id == "pianino.studio" || same)
                    && entry.parent_serial == parent_serial
                    && self
                        .scene
                        .nodes
                        .get(entry.index)
                        .is_some_and(|old| old.same_provider(node))
            });
            let serial = reuse.map_or_else(
                || {
                    self.serial += 1;
                    self.serial
                },
                |entry| entry.serial,
            );
            #[cfg(any(windows, test))]
            if index != 0 {
                // Scene::valid already proved unique IDs and parent-first
                // order. Keep one immutable adjacency index for the scene.
                let parent = entries.get(&node.parent).expect("validated parent").index;
                let previous = links[parent].0[Direction::Last as usize];
                links[index].0[Direction::Parent as usize] = parent;
                links[index].0[Direction::Previous as usize] = previous;
                if previous == usize::MAX {
                    links[parent].0[Direction::First as usize] = index;
                } else {
                    links[previous].0[Direction::Next as usize] = index;
                }
                links[parent].0[Direction::Last as usize] = index;
            }
            entries.insert(
                node.id.clone(),
                Entry {
                    index,
                    serial,
                    parent_serial,
                },
            );
        }
        self.entries = entries;
        #[cfg(any(windows, test))]
        {
            self.links = links;
        }
        self.live = true;
        Some(std::mem::replace(&mut self.scene, next))
    }

    #[cfg(test)]
    pub(crate) fn live_serials(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.values().map(|entry| entry.serial)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn serial_ceiling(&self) -> u32 {
        self.serial
    }
    pub fn ticket(&self, id: &str) -> Option<Ticket> {
        self.live.then_some(()).and_then(|()| {
            Some(Ticket {
                id: id.into(),
                serial: self.entries.get(id)?.serial,
            })
        })
    }
    fn index(&self, ticket: &Ticket) -> Option<usize> {
        let entry = self.entries.get(&ticket.id)?;
        (self.live && entry.serial == ticket.serial).then_some(entry.index)
    }
    pub fn resolve(&self, ticket: &Ticket) -> Option<&Node> {
        self.scene.nodes.get(self.index(ticket)?)
    }

    /// Outer None is a stale ticket; inner None is a live tree boundary.
    /// A lookup touches one adjacency record, regardless of sibling count.
    #[cfg(any(windows, test))]
    pub(crate) fn relative(&self, ticket: &Ticket, direction: Direction) -> Option<Option<Ticket>> {
        let index = self.index(ticket)?;
        let target = self.links.get(index)?.0[direction as usize];
        Some(
            self.scene
                .nodes
                .get(target)
                .and_then(|node| self.ticket(&node.id)),
        )
    }

    /// Same cyclic tab order as the previous collected list, without
    /// allocating a Vec of every focusable row for each key press.
    #[cfg(any(windows, test))]
    pub(crate) fn tab_neighbor(&self, ticket: &Ticket, reverse: bool) -> Option<Ticket> {
        let current = self.index(ticket)?;
        let eligible = |n: &Node| n.focusable && n.tab_stop && n.enabled && !n.offscreen;
        if !eligible(self.scene.nodes.get(current)?) {
            return None;
        }
        let nodes = &self.scene.nodes;
        let next = if reverse {
            nodes[..current]
                .iter()
                .rfind(|n| eligible(n))
                .or_else(|| nodes.iter().rfind(|n| eligible(n)))
        } else {
            nodes[current + 1..]
                .iter()
                .find(|n| eligible(n))
                .or_else(|| nodes.iter().find(|n| eligible(n)))
        }?;
        self.ticket(&next.id)
    }

    /// Selection belongs to immediate children in original display order.
    /// Reused links never cache selected values or extend retired authority.
    #[cfg(any(windows, test))]
    pub(crate) fn selected_children(&self, ticket: &Ticket) -> Option<Vec<Ticket>> {
        let parent = self.index(ticket)?;
        let mut index = self.links.get(parent)?.0[Direction::First as usize];
        let mut selected = Vec::new();
        while let Some(node) = self.scene.nodes.get(index) {
            if node.selected == Some(true) {
                selected.push(self.ticket(&node.id)?);
            }
            index = self.links.get(index)?.0[Direction::Next as usize];
        }
        Some(selected)
    }

    pub fn close(&mut self) {
        self.live = false;
        self.entries.clear();
        #[cfg(any(windows, test))]
        self.links.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tab_neighbor_preserves_cyclic_order_without_renewing_stale_authority() {
        let mut s = scene("tab");
        for index in 0..1000 {
            let mut node = Node::button(format!("tab.{index}"), "Нота", Bounds::default());
            node.enabled = index % 3 != 0;
            node.offscreen = index % 7 == 0;
            node.tab_stop = index % 11 != 0;
            s.nodes.push(node);
        }
        let mut p = Published::default();
        p.publish(s.clone());
        let order: Vec<_> = s
            .nodes
            .iter()
            .filter(|n| n.focusable && n.tab_stop && n.enabled && !n.offscreen)
            .collect();
        for (i, node) in order.iter().enumerate() {
            let ticket = p.ticket(&node.id).unwrap();
            assert_eq!(
                p.tab_neighbor(&ticket, false).unwrap().id,
                order[(i + 1) % order.len()].id
            );
            assert_eq!(
                p.tab_neighbor(&ticket, true).unwrap().id,
                order[(i + order.len() - 1) % order.len()].id
            );
        }
        assert!(p.tab_neighbor(&p.ticket("tab.0").unwrap(), false).is_none());
        let old = p.ticket(&order[0].id).unwrap();
        s.context = "replacement".into();
        p.publish(s);
        assert!(p.tab_neighbor(&old, false).is_none());
    }

    #[test]
    fn explicit_publication_invalidates_the_old_transport_stamp() {
        let mut capture = CapturePolicy::default();
        capture.begin(CaptureKind::TransportPoll);
        assert!(capture.after_dispatch(PollStamp::default));
        assert!(!capture.after_dispatch(PollStamp::default));
        capture.reset_poll();
        capture.begin(CaptureKind::Transient);
        assert!(!capture.after_dispatch(|| panic!("transient capture")));
        capture.begin(CaptureKind::TransportPoll);
        assert!(capture.after_dispatch(PollStamp::default));
    }

    #[test]
    fn scroll_percent_amount_and_reveal_agree_at_both_edges() {
        let start = Scroll::new(0, 8, 100_000);
        assert_eq!(start.percent(), 0.);
        assert_eq!(start.view_size(), 0.008);
        assert_eq!(start.by_amount(2, 0), Ok(0));
        assert_eq!(start.by_amount(2, 1), Ok(0));
        assert_eq!(start.by_amount(2, 3), Ok(8));
        assert_eq!(start.by_amount(2, 4), Ok(1));
        assert_eq!(start.by_percent(-1., 100.), Ok(99_992));
        let end = Scroll::new(usize::MAX, 8, 100_000);
        assert_eq!(end.percent(), 100.);
        assert_eq!(end.by_amount(2, 3), Ok(99_992));
        assert_eq!(end.by_amount(2, 4), Ok(99_992));
        assert_eq!(end.by_percent(-1., 50.), Ok(49_996));
        assert_eq!(end.by_percent(-1., -1.), Ok(end.first));
        assert_eq!(end.reveal(0), 0);
        assert_eq!(start.reveal(99_999), 99_992);
        assert_eq!(start.reveal(7), 0);
        assert_eq!(start.reveal(8), 1);
        assert_eq!(Scroll::new(6, 4, 20).reveal(5), 5);
        assert_eq!(Scroll::new(0, 6, 13).by_percent(-1., 50.), Ok(4));
    }
    #[test]
    fn scroll_rejects_invalid_values_and_unsupported_axes_before_mutation() {
        let s = Scroll::new(0, 8, 100);
        for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -2., 100.01] {
            assert_eq!(s.by_percent(-1., invalid), Err(ScrollError::Argument));
            assert_eq!(s.by_percent(invalid, 0.), Err(ScrollError::Argument));
        }
        for invalid in [-1, 5, i32::MIN, i32::MAX] {
            assert_eq!(s.by_amount(invalid, 2), Err(ScrollError::Argument));
            assert_eq!(s.by_amount(2, invalid), Err(ScrollError::Argument));
        }
        assert_eq!(s.by_percent(0., 50.), Err(ScrollError::Axis));
        assert_eq!(s.by_amount(4, 3), Err(ScrollError::Axis));
        for total in [0, 1, 8] {
            let short = Scroll::new(usize::MAX, 8, total);
            assert!(!short.scrollable());
            assert_eq!(short.percent(), -1.);
            assert_eq!(short.view_size(), 100.);
            assert_eq!(short.by_amount(2, 2), Ok(0));
            assert_eq!(short.by_percent(-1., -1.), Ok(0));
            assert_eq!(short.by_amount(2, 3), Err(ScrollError::Axis));
            assert_eq!(short.by_percent(-1., 0.), Err(ScrollError::Axis));
        }
    }
    #[test]
    fn retained_offscreen_selection_survives_scroll_but_retired_rows_and_documents_do_not() {
        let mut s = scene("document-one");
        s.nodes[1] = Node::new("source.notes", "Ноты", Role::List, Bounds::default());
        s.nodes[1].scroll = Some(Scroll::new(0, 3, 100_000));
        for index in 0..3 {
            let mut item = Node::button(format!("note.{index}"), "Нота", Bounds::default());
            item.role = Role::ListItem;
            item.parent = "source.notes".into();
            item.selected = Some(index == 0);
            item.focused = index == 0;
            item.scroll_item = true;
            s.nodes.push(item);
        }
        let mut p = Published::default();
        p.publish(s.clone());
        let selected = p.ticket("note.0").unwrap();
        let retired = p.ticket("note.1").unwrap();
        s.nodes[1].scroll = Some(Scroll::new(99_997, 3, 100_000));
        s.nodes[2].offscreen = true;
        s.nodes.truncate(3);
        p.publish(s.clone());
        assert!(p.resolve(&selected).unwrap().offscreen);
        assert_eq!(p.scene.focus(), Some("note.0"));
        assert_eq!(p.resolve(&selected).unwrap().selected, Some(true));
        assert!(p.resolve(&retired).is_none());
        s.nodes[1].scroll = Some(Scroll::new(0, 3, 100_000));
        s.nodes[2].offscreen = false;
        p.publish(s.clone());
        assert!(!p.resolve(&selected).unwrap().offscreen);
        s.context = "document-two".into();
        p.publish(s);
        assert!(p.resolve(&selected).is_none());
    }
    fn scene(context: &str) -> Scene {
        Scene {
            context: context.into(),
            nodes: vec![
                Node::new("pianino.studio", "Студия", Role::Pane, Bounds::default()),
                Node::button(
                    "source.action.save",
                    "Сохранить",
                    Bounds {
                        x: -20.,
                        y: 40.,
                        width: 100.,
                        height: 30.,
                    },
                ),
            ],
        }
    }
    #[test]
    fn final_transport_tick_publishes_before_the_timer_stops() {
        let mut policy = CapturePolicy::default();
        let mut state = PollStamp {
            phase: 2,
            volume: 55,
            ..PollStamp::default()
        };
        let mut tree = Published::default();
        let mut playing = scene("studio");
        playing.nodes[1].id = "studio.play".into();
        playing.nodes[1].name = "Слушать".into();
        playing.nodes[1].enabled = false;
        policy.begin(CaptureKind::TransportPoll);
        assert!(policy.after_dispatch(|| state.clone()));
        tree.publish(playing.clone());
        let play = tree.ticket("studio.play").unwrap();
        policy.begin(CaptureKind::TransportPoll);
        assert!(!policy.after_dispatch(|| state.clone()));

        // Dispatch starts with the old Playing state. The handler finishes
        // playback and removes its timer, so no subsequent tick can repair it.
        policy.begin(CaptureKind::TransportPoll);
        state.phase = 5;
        let mut finished = playing;
        finished.nodes[1].name = "Повторить".into();
        finished.nodes[1].enabled = true;
        if policy.after_dispatch(|| state.clone()) {
            tree.publish(finished);
        }
        let current = tree.resolve(&play).unwrap();
        assert_eq!(current.name, "Повторить");
        assert!(current.enabled);
        policy.begin(CaptureKind::Transient);
        assert!(!policy.after_dispatch(|| panic!("paint must not repair stale semantics")));
        // Library/writer/import completion must not share the transport cache.
        policy.begin(CaptureKind::Ordinary);
        assert!(policy.after_dispatch(|| panic!("ordinary messages always capture")));
    }
    #[test]
    fn ordinary_capture_invalidates_previous_timer_baseline() {
        let mut policy = CapturePolicy::default();
        let old = PollStamp {
            phase: 2,
            volume: 55,
            ..PollStamp::default()
        };
        let mut tree = Published::default();
        let mut snapshot = scene("studio");
        snapshot.nodes[1].enabled = false;
        policy.begin(CaptureKind::TransportPoll);
        assert!(policy.after_dispatch(|| old.clone()));
        assert!(tree.publish(snapshot.clone()));
        let action = tree.ticket("source.action.save").unwrap();
        policy.begin(CaptureKind::Ordinary);
        assert!(policy.after_dispatch(|| panic!("ordinary capture must be lazy")));
        snapshot.nodes[1].enabled = true;
        assert!(tree.publish(snapshot.clone()));
        policy.begin(CaptureKind::Transient);
        assert!(!policy.after_dispatch(|| panic!("transient capture")));
        policy.begin(CaptureKind::TransportPoll);
        assert!(policy.after_dispatch(|| old.clone()));
        snapshot.nodes[1].enabled = false;
        assert!(tree.publish(snapshot));
        assert!(!tree.resolve(&action).unwrap().enabled);
        policy.begin(CaptureKind::TransportPoll);
        assert!(!policy.after_dispatch(|| old));
    }

    #[test]
    fn final_audition_tick_invalidates_stop_without_changing_main_phase() {
        let mut policy = CapturePolicy::default();
        let mut state = PollStamp {
            audition: Some((1, 2)),
            ..PollStamp::default()
        };
        let mut tree = Published::default();
        let mut hearing = scene("source");
        hearing.nodes[1].id = "source.command.stop".into();
        hearing.nodes[1].name = "Стоп".into();
        policy.begin(CaptureKind::TransportPoll);
        assert!(policy.after_dispatch(|| state.clone()));
        tree.publish(hearing.clone());
        let stop = tree.ticket("source.command.stop").unwrap();
        policy.begin(CaptureKind::TransportPoll);
        assert!(!policy.after_dispatch(|| state.clone()));

        policy.begin(CaptureKind::TransportPoll);
        state.audition = None;
        assert_eq!(state.phase, 0);
        let mut ready = hearing;
        ready.nodes[1].id = "source.action.source".into();
        ready.nodes[1].name = "Исходник".into();
        if policy.after_dispatch(|| state.clone()) {
            tree.publish(ready);
        }
        assert!(tree.resolve(&stop).is_none());
        assert!(tree.ticket("source.action.source").is_some());
        policy.begin(CaptureKind::TransportPoll);
        assert!(!policy.after_dispatch(|| state.clone()));
        state.source_message = Some("Прослушивание прервано");
        state.source_error = true;
        policy.begin(CaptureKind::TransportPoll);
        assert!(policy.after_dispatch(|| state.clone()));
    }
    #[test]
    fn changed_value_keeps_identity_but_document_replacement_does_not() {
        let mut p = Published::default();
        p.publish(scene("one"));
        let root = p.ticket("pianino.studio").unwrap();
        let t = p.ticket("source.action.save").unwrap();
        let mut next = scene("one");
        next.nodes[1].name = "Сохранено".into();
        p.publish(next);
        assert!(p.resolve(&t).is_some());
        p.publish(scene("two"));
        assert!(p.resolve(&t).is_none());
        assert!(p.resolve(&root).is_some());
    }

    #[test]
    fn finished_review_worker_refreshes_idle_semantics_and_retires_old_actions() {
        let mut policy = CapturePolicy::default();
        let mut state = PollStamp {
            review_revision: Some((9, 1)),
            ..PollStamp::default()
        };
        let mut tree = Published::default();
        let mut pending = scene("review:9:1");
        pending.nodes[1].id = "review.open".into();
        pending.nodes[1].enabled = false;
        policy.begin(CaptureKind::TransportPoll);
        assert!(policy.after_dispatch(|| state.clone()));
        tree.publish(pending.clone());
        let held = tree.ticket("review.open").unwrap();
        policy.begin(CaptureKind::TransportPoll);
        assert!(!policy.after_dispatch(|| state.clone()));

        // The worker completed after HISTORY_READY or during the last idle
        // timer. No playhead or phase change exists to trigger a capture.
        state.review_revision = Some((9, 2));
        pending.context = "review:9:2".into();
        pending.nodes[1].enabled = true;
        policy.begin(CaptureKind::TransportPoll);
        if policy.after_dispatch(|| state.clone()) {
            tree.publish(pending);
        }
        assert!(tree.resolve(&held).is_none());
        assert!(
            tree.resolve(&tree.ticket("review.open").unwrap())
                .unwrap()
                .enabled
        );
        policy.begin(CaptureKind::TransportPoll);
        assert!(!policy.after_dispatch(|| state.clone()));
    }
    #[test]
    fn removed_and_recreated_control_cannot_accept_an_old_command() {
        let mut p = Published::default();
        p.publish(scene("one"));
        let t = p.ticket("source.action.save").unwrap();
        let mut next = scene("one");
        next.nodes.pop();
        p.publish(next);
        p.publish(scene("one"));
        assert!(p.resolve(&t).is_none());
    }
    #[test]
    fn close_invalidates_root_and_all_retained_elements() {
        let mut p = Published::default();
        p.publish(scene("one"));
        let t = p.ticket("pianino.studio").unwrap();
        p.close();
        assert!(p.resolve(&t).is_none());
        assert!(p.ticket("pianino.studio").is_none());
    }
    #[test]
    fn identity_changes_reject_same_library_id_with_new_bytes() {
        let mut p = Published::default();
        let mut s = scene("music");
        s.nodes[1].identity = "sha-one".into();
        p.publish(s.clone());
        let t = p.ticket("source.action.save").unwrap();
        s.nodes[1].identity = "sha-two".into();
        p.publish(s);
        assert!(p.resolve(&t).is_none());
    }
    #[test]
    fn semantic_tree_rejects_missing_parent_duplicates_and_empty_names() {
        let mut s = scene("one");
        assert!(s.valid());
        s.nodes[1].parent = "missing".into();
        assert!(!s.valid());
        s.nodes[1].parent = s.nodes[1].id.clone();
        assert!(!s.valid());
        s.nodes[1].parent = "pianino.studio".into();
        s.nodes[1].id = "pianino.studio".into();
        assert!(!s.valid());
    }
    #[test]
    #[ignore = "paired component measurement, not an acceptance threshold"]
    fn measured_stable_scene_publication() {
        use std::time::Instant;

        // The old equivalent algorithm: duplicate scene for the owner,
        // build the previous-node map and rebuild both identity maps.
        #[derive(Default)]
        struct Old {
            scene: Scene,
            serial: u32,
            tickets: BTreeMap<String, u32>,
            indices: BTreeMap<String, usize>,
        }
        impl Old {
            fn publish(&mut self, next: Scene) {
                assert!(next.valid());
                let before: BTreeMap<_, _> = self
                    .scene
                    .nodes
                    .iter()
                    .map(|n| (n.id.as_str(), n))
                    .collect();
                let mut tickets = BTreeMap::new();
                for n in &next.nodes {
                    let serial = self.tickets.get(&n.id).copied().filter(|_| {
                        n.id == "pianino.studio"
                            || self.scene.context == next.context
                                && before
                                    .get(n.id.as_str())
                                    .is_some_and(|b| b.same_provider(n))
                    });
                    let serial = serial.unwrap_or_else(|| {
                        self.serial += 1;
                        self.serial
                    });
                    tickets.insert(n.id.clone(), serial);
                }
                self.indices = next
                    .nodes
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.id.clone(), i))
                    .collect();
                self.tickets = tickets;
                self.scene = next.clone();
                std::hint::black_box(next);
            }
        }

        for count in [64, 10_001] {
            let mut s = scene("measured");
            for i in 2..count {
                s.nodes.push(Node::button(
                    format!("row.{i}"),
                    format!("Композиция {i}"),
                    Bounds::default(),
                ));
            }
            let rounds = if count == 64 { 1000 } else { 100 };
            let mut samples = [Vec::new(), Vec::new()];
            for pair in 0..5 {
                for arm in [pair % 2, 1 - pair % 2] {
                    let mut p = Published::default();
                    assert!(p.publish(s.clone()));
                    let ticket = p.ticket("source.action.save").unwrap();
                    let mut old = Old::default();
                    old.publish(s.clone());
                    let start = Instant::now();
                    for n in 0..rounds {
                        let mut next = s.clone();
                        next.nodes[1].enabled = n % 2 == 0;
                        if arm == 0 {
                            old.publish(next);
                            assert_eq!(old.tickets[&ticket.id], ticket.serial);
                            assert_eq!(
                                old.scene.nodes[old.indices[&ticket.id]].enabled,
                                n % 2 == 0
                            );
                        } else {
                            std::hint::black_box(p.replace(next).unwrap());
                            assert_eq!(p.resolve(&ticket).unwrap().enabled, n % 2 == 0);
                        }
                    }
                    assert_eq!(p.serial as usize, count);
                    assert_eq!(old.serial as usize, count);
                    samples[arm].push(start.elapsed().as_secs_f64() * 1000.);
                }
            }
            for arm in &mut samples {
                arm.sort_by(f64::total_cmp);
            }
            println!(
                "PN_SCENE_AB nodes={count} rounds={rounds} pairs=5 old_ms={} new_ms={}",
                samples[0][2], samples[1][2]
            );
        }
    }

    fn scan_relative(scene: &Scene, id: &str, direction: Direction) -> Option<String> {
        let node = scene.node(id)?;
        match direction {
            Direction::Parent => (!node.parent.is_empty()).then(|| node.parent.clone()),
            Direction::Next | Direction::Previous => {
                let siblings: Vec<_> = scene
                    .nodes
                    .iter()
                    .filter(|n| n.parent == node.parent && n.id != "pianino.studio")
                    .collect();
                let at = siblings.iter().position(|n| n.id == id)?;
                let target = if matches!(direction, Direction::Next) {
                    at.checked_add(1)
                } else {
                    at.checked_sub(1)
                }?;
                siblings.get(target).map(|n| n.id.clone())
            }
            Direction::First => scene
                .nodes
                .iter()
                .find(|n| n.parent == id)
                .map(|n| n.id.clone()),
            Direction::Last => scene
                .nodes
                .iter()
                .rev()
                .find(|n| n.parent == id)
                .map(|n| n.id.clone()),
        }
    }

    fn navigation_scene(count: usize) -> Scene {
        let mut s = scene("navigation");
        let mut list = Node::new("list", "Музыка", Role::List, Bounds::default());
        list.selection_required = true;
        s.nodes.push(list);
        for i in 0..count {
            let mut item = Node::new(
                format!("song.{i}"),
                format!("Композиция {i}"),
                Role::ListItem,
                Bounds::default(),
            );
            item.parent = "list".into();
            item.selected = Some(i % 11 == 0);
            s.nodes.push(item);
        }
        s.nodes
            .push(Node::button("back", "Назад", Bounds::default()));
        s
    }

    #[test]
    fn indexed_tree_matches_scan_across_values_reorder_and_retirement() {
        let mut s = navigation_scene(101);
        let mut p = Published::default();
        assert!(p.publish(s.clone()));
        let list = p.ticket("list").unwrap();
        let old = p.ticket("song.2").unwrap();
        let original_links = p.links.as_ptr();
        for i in 3..104 {
            s.nodes[i].selected = Some(i % 7 == 0);
        }
        assert!(p.publish(s.clone()));
        assert_eq!(p.links.as_ptr(), original_links);
        assert_eq!(p.ticket("list").unwrap(), list);
        for phase in 0..4 {
            if phase == 1 {
                s.nodes.swap(3, 80);
            } else if phase == 2 {
                s.nodes.retain(|n| n.id != "song.2");
            } else if phase == 3 {
                s.context = "new document".into();
            }
            assert!(p.publish(s.clone()));
            for node in &s.nodes {
                let t = p.ticket(&node.id).unwrap();
                for direction in [
                    Direction::Parent,
                    Direction::Next,
                    Direction::Previous,
                    Direction::First,
                    Direction::Last,
                ] {
                    let got = p.relative(&t, direction).unwrap().map(|t| t.id);
                    assert_eq!(got, scan_relative(&s, &node.id, direction));
                }
                let selected: Vec<_> = s
                    .nodes
                    .iter()
                    .filter(|n| n.parent == node.id && n.selected == Some(true))
                    .map(|n| n.id.as_str())
                    .collect();
                let got = p.selected_children(&t).unwrap();
                assert_eq!(
                    got.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
                    selected
                );
            }
            if phase >= 2 {
                assert!(p.relative(&old, Direction::Parent).is_none());
            }
        }
        assert!(p.selected_children(&list).is_none());
        let current = p.ticket("list").unwrap();
        p.close();
        assert!(p.relative(&current, Direction::First).is_none());
        assert!(p.selected_children(&current).is_none());
    }

    #[test]
    #[ignore = "paired actual semantic navigation benchmark, not whole-app admission"]
    fn measured_indexed_navigation() {
        use std::{hint::black_box, time::Instant};
        for count in [64usize, 10_000] {
            let s = navigation_scene(count);
            let mut p = Published::default();
            assert!(p.publish(s.clone()));
            let queries: Vec<_> = (0..1000)
                .map(|i| {
                    let id = format!("song.{}", (i * 7919 + 11) % count);
                    let direction = if i % 2 == 0 {
                        Direction::Next
                    } else {
                        Direction::Previous
                    };
                    let ticket = p.ticket(&id).unwrap();
                    let expected = scan_relative(&s, &id, direction);
                    (ticket, direction, expected)
                })
                .collect();
            let mut times = [Vec::new(), Vec::new()];
            for pair in 0..5 {
                for arm in [pair % 2, 1 - pair % 2] {
                    let start = Instant::now();
                    for (ticket, direction, expected) in &queries {
                        let got = if arm == 0 {
                            scan_relative(&s, &ticket.id, *direction)
                        } else {
                            p.relative(ticket, *direction).unwrap().map(|t| t.id)
                        };
                        assert_eq!(&got, expected);
                        black_box(got);
                    }
                    times[arm].push(start.elapsed().as_micros());
                }
            }
            for arm in &mut times {
                arm.sort_unstable();
            }
            println!(
                "PN_NAVIGATION_AB rows={count} queries=1000 pairs=5 old_us={} new_us={} exact=true",
                times[0][2], times[1][2]
            );
        }
    }

    #[test]
    fn moved_scene_reuses_indices_and_retires_changed_capabilities() {
        let mut p = Published::default();
        let mut s = scene("one");
        assert!(p.publish(s.clone()));
        let root = p.ticket("pianino.studio").unwrap();
        let action = p.ticket("source.action.save").unwrap();
        for n in 0..1000 {
            s.nodes[1].bounds.x = f64::from(n);
            s.nodes[1].enabled = n % 2 == 0;
            s.nodes[1].name = format!("Сохранить {n}");
            let old = p.replace(s.clone()).unwrap();
            assert_eq!(old.nodes[1].id, s.nodes[1].id);
            assert_eq!(p.ticket(&action.id).unwrap(), action);
            assert_eq!(p.resolve(&action).unwrap().bounds.x, f64::from(n));
            assert_eq!(p.serial, 2);
        }
        s.nodes[1].invoke = false;
        s.nodes[1].toggle = Some(false);
        assert!(p.publish(s.clone()));
        assert!(p.resolve(&action).is_none());
        let next = p.ticket(&action.id).unwrap();
        s.nodes[1].toggle = Some(true);
        assert!(p.publish(s.clone()));
        assert_eq!(p.ticket(&action.id).unwrap(), next);
        s.context = "two".into();
        assert!(p.publish(s));
        assert!(p.resolve(&next).is_none());
        assert!(p.resolve(&root).is_some());
        assert_eq!(p.live_serials().count(), 2);
    }

    #[test]
    fn replacing_a_parent_revokes_every_descendant_but_not_other_branches() {
        let mut p = Published::default();
        let mut s = scene("same-context");
        let mut parent = Node::new("list", "List", Role::List, Bounds::default());
        parent.identity = "first generation".into();
        let mut child = Node::button("child", "Child", Bounds::default());
        child.parent = parent.id.clone();
        let mut grandchild = Node::button("grandchild", "Grandchild", Bounds::default());
        grandchild.parent = child.id.clone();
        s.nodes.extend([parent, child, grandchild]);
        assert!(p.publish(s.clone()));
        let root = p.ticket("pianino.studio").unwrap();
        let independent = p.ticket("source.action.save").unwrap();
        let old = ["list", "child", "grandchild"].map(|id| p.ticket(id).unwrap());
        let ceiling = p.serial_ceiling();
        s.nodes[2].identity = "second generation".into();
        assert!(p.publish(s.clone()));
        for ticket in &old {
            assert!(p.resolve(ticket).is_none());
            assert!(p.ticket(&ticket.id).unwrap().serial > ceiling);
        }
        assert!(p.resolve(&root).is_some());
        assert!(p.resolve(&independent).is_some());
        let next = p.ticket("grandchild").unwrap();
        s.nodes[2].name = "New display label".into();
        s.nodes[3].enabled = false;
        assert!(p.publish(s));
        assert!(p.resolve(&next).is_some());
        assert_eq!(p.ticket("grandchild").unwrap(), next);
    }

    #[test]
    fn property_payloads_preserve_precise_values_and_report_changed_range_bounds() {
        let mut before = scene("properties").nodes.remove(1);
        before.value = Some("old".into());
        before.range = Some(Range {
            value: 12.,
            min: 0.,
            max: 100.,
            step: 1.,
        });
        let mut after = before.clone();
        after.name = "new label".into();
        after.value = Some("new".into());
        after.read_only = true;
        after.shortcut = "F3".into();
        after.range.as_mut().unwrap().max = 200.;
        after.range.as_mut().unwrap().step = 2.;
        let delta = EventDelta::between(&before, &after);
        let ids = delta.properties.into_iter().flatten().collect::<Vec<_>>();
        assert_eq!(
            ids,
            [30005, 30045, 30007, 30046, 30048, 30050, 30051, 30052]
        );
        assert_eq!(
            EventValue::read(&after, 30045),
            Some(EventValue::Text("new".into()))
        );
        assert_eq!(
            EventValue::read(&after, 30046),
            Some(EventValue::Bool(true))
        );
        assert_eq!(
            EventValue::read(&after, 30050),
            Some(EventValue::Number(200.))
        );
        assert_eq!(
            EventValue::read(&after, 30051),
            Some(EventValue::Number(10.))
        );
        assert_eq!(EventValue::read(&after, 30086), None);
        assert_eq!(EventValue::read(&after, 123), None);
    }

    #[test]
    fn moved_scene_reorders_without_resurrecting_removed_elements() {
        let mut p = Published::default();
        let mut s = scene("list");
        s.nodes
            .push(Node::button("other", "Другая", Bounds::default()));
        assert!(p.publish(s.clone()));
        let first = p.ticket("source.action.save").unwrap();
        let second = p.ticket("other").unwrap();
        s.nodes.swap(1, 2);
        assert!(p.publish(s.clone()));
        assert_eq!(p.resolve(&first).unwrap().name, "Сохранить");
        assert_eq!(p.resolve(&second).unwrap().name, "Другая");
        s.nodes.remove(1);
        assert!(p.publish(s.clone()));
        assert!(p.resolve(&second).is_none());
        s.nodes
            .push(Node::button("other", "Другая", Bounds::default()));
        assert!(p.publish(s));
        assert!(p.resolve(&second).is_none());
        assert!(p.resolve(&first).is_some());
    }

    #[test]
    fn exhausted_or_invalid_publication_closes_every_previous_reference() {
        let mut p = Published::default();
        p.publish(scene("one"));
        let t = p.ticket("pianino.studio").unwrap();
        p.serial = u32::MAX;
        assert!(!p.publish(scene("one")));
        assert!(p.resolve(&t).is_none());
        let mut p = Published::default();
        p.publish(scene("one"));
        let t = p.ticket("pianino.studio").unwrap();
        let mut s = scene("one");
        s.nodes[1].name.clear();
        assert!(!p.publish(s));
        assert!(p.resolve(&t).is_none());
    }
    #[test]
    fn stable_topology_fast_path_does_not_skip_dynamic_validation() {
        for change in 0..6 {
            let mut p = Published::default();
            let mut s = scene("one");
            s.nodes[1].scroll = Some(Scroll::new(0, 1, 5));
            assert!(p.publish(s.clone()));
            let ticket = p.ticket("source.action.save").unwrap();
            match change {
                0 => s.nodes[1].name.clear(),
                1 => s.nodes[1].bounds.x = f64::NAN,
                2 => s.nodes[1].bounds.width = -1.,
                3 => s.nodes[1].help = "x".repeat(32_769),
                4 => s.nodes[1].scroll.as_mut().unwrap().visible = 0,
                5 => s.nodes[1].scroll.as_mut().unwrap().first = 5,
                _ => unreachable!(),
            }
            assert!(p.scene.same_topology(&s));
            assert!(!s.valid());
            assert!(!p.publish(s));
            assert!(p.resolve(&ticket).is_none());
        }
    }

    #[test]
    fn event_delta_retains_property_order_and_ignores_non_events() {
        let mut before = scene("one").nodes.remove(1);
        before.selected = Some(false);
        before.toggle = Some(false);
        before.scroll = Some(Scroll::new(0, 2, 10));
        let mut after = before.clone();
        assert!(EventDelta::between(&before, &after).empty());
        after.bounds.x += 20.;
        assert!(EventDelta::between(&before, &after).empty());
        after.name = "Новое имя".into();
        after.enabled = false;
        after.focused = true;
        after.offscreen = true;
        after.toggle = Some(true);
        after.selected = Some(true);
        after.selection_required = true;
        after.scroll = Some(Scroll::new(2, 3, 10));
        let delta = EventDelta::between(&before, &after);
        assert_eq!(
            delta.properties.into_iter().flatten().collect::<Vec<_>>(),
            [
                30005, 30010, 30008, 30022, 30086, 30079, 30061, 30055, 30056
            ]
        );
        assert_eq!(delta.selection, Some(true));
        assert!(!delta.empty());
        assert!(EventDelta::between(&after, &after).empty());
    }

    #[test]
    fn exact_range_validation_and_negative_monitor_coordinates() {
        let r = Range {
            value: 50.,
            min: 0.,
            max: 100.,
            step: 5.,
        };
        for v in [f64::NAN, f64::INFINITY, -1., 101., 2.5] {
            assert!(!r.accepts(v));
        }
        assert!(r.accepts(55.));
        assert!(r.contains(2.5));
        assert!(!r.accepts(2.5));
        let time = Range {
            value: 1.25,
            min: 0.,
            max: 12.3125,
            step: 5.,
        };
        assert!(time.contains(1.25) && time.contains(time.max));
        assert!(!time.contains(time.max + 0.00001));
        assert!(!time.contains(f64::NAN));
        assert!(scene("x").nodes[1].bounds.contains(-10., 45.));
    }
}
