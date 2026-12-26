//! Platform-independent semantic tree. A published element keeps its identity
//! while its value changes; removal or a different document invalidates it.
use std::collections::{BTreeMap, HashSet};
pub mod text;

/// Properties that require rebuilding the transport's exposed tree.
/// The live seek value uses a separate validated scalar update; reaching Ready
/// with a nonzero position still matters because it enables the Stop button.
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

#[cfg(any(windows, test))]
impl CaptureKind {
    pub(crate) fn win32_message(msg: u32, wp: usize) -> Self {
        if matches!(
            msg,
            0x0f | 0x14 | 0x200 | 0x20 | 0x84 | 0x8152 | 0x8158 | 0x317 | 0x318
        ) {
            Self::Transient
        } else if msg == 0x113 && wp == 1 {
            Self::TransportPoll
        } else {
            Self::Ordinary
        }
    }
}

/// Compare semantics after each actual message, using its own kind.
/// An early-returning handler cannot inherit a previous paint/poll kind.
#[derive(Default)]
pub struct CapturePolicy {
    poll_stamp: Option<PollStamp>,
}
impl CapturePolicy {
    pub fn invalidate_poll(&mut self) {
        self.poll_stamp = None;
    }

    pub fn after_dispatch(&mut self, kind: CaptureKind, stamp: impl FnOnce() -> PollStamp) -> bool {
        match kind {
            CaptureKind::Transient => false,
            CaptureKind::Ordinary => {
                // The ordinary publication may expose a new semantic state.
                // The next final timer can return to an earlier cached stamp.
                self.invalidate_poll();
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
    /// Continuous position, rather than a snapped discrete control.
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
    pub(crate) fn provider_mask(&self) -> u16 {
        let mut mask = 3;
        for (slot, present) in [
            (2, self.id == "pianino.studio"),
            (3, self.invoke),
            (4, self.toggle.is_some()),
            (5, self.value.is_some()),
            (6, self.range.is_some()),
            (7, self.role == Role::List),
            (8, self.selected.is_some()),
            (9, self.scroll.is_some()),
            (10, self.scroll_item),
            (11, self.text.is_some()),
        ] {
            if present {
                mask |= 1 << slot;
            }
        }
        mask
    }

    pub fn button(id: impl Into<String>, name: impl Into<String>, bounds: Bounds) -> Self {
        let mut n = Self::new(id, name, Role::Button, bounds);
        n.focusable = true;
        n.invoke = true;
        n
    }
}
/// Limit Unicode scalar count without rebuilding an already-owned String.
#[cfg(any(windows, test))]
pub(crate) fn truncate_scalars(value: &mut String, limit: usize) {
    if value.len() > limit
        && let Some((index, _)) = value.char_indices().nth(limit)
    {
        value.truncate(index);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub context: String,
    pub nodes: Vec<Node>,
}
impl Scene {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    fn valid_header(&self) -> bool {
        self.nodes.len() <= 12_288
            && self.context.len() <= 32_768
            && self
                .nodes
                .first()
                .is_some_and(|n| n.id == "pianino.studio" && n.parent.is_empty())
    }

    fn valid_fields(n: &Node) -> bool {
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
            && n.scroll
                .is_none_or(|s| s.visible > 0 && s.first <= s.total.saturating_sub(s.visible))
    }

    pub fn valid(&self) -> bool {
        if !self.valid_header() {
            return false;
        }
        // The set is membership-only; scene order and exact string equality
        // still determine authority. Reserve only after checking the bound.
        let mut ids = HashSet::with_capacity(self.nodes.len());
        self.nodes.iter().all(|n| {
            (n.id == "pianino.studio" || ids.contains(n.parent.as_str()))
                && ids.insert(n.id.as_str())
                && Self::valid_fields(n)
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

/// A value-only update to an already published continuous slider. Retain both
/// the authority and the previous range so a delayed update cannot overwrite a
/// replacement document, a new range, or a more recent value.
#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RangeValueUpdate {
    pub(crate) ticket: Ticket,
    before: Range,
    after: Range,
}

#[cfg(any(windows, test))]
impl RangeValueUpdate {
    pub(crate) fn values(&self) -> (f64, f64) {
        (self.before.value, self.after.value)
    }
}

#[cfg(any(windows, test))]
fn range_value_update_allowed(node: &Node, next: Range) -> bool {
    node.role == Role::Slider
        && node.range_continuous
        && node.enabled
        && !node.offscreen
        && !node.read_only
        && [next.value, next.min, next.max, next.step]
            .into_iter()
            .all(f64::is_finite)
        && next.step > 0.
        && next.contains(next.value)
        && node.range.is_some_and(|before| {
            before.min == next.min
                && before.max == next.max
                && before.step == next.step
                && before.value != next.value
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    index: usize,
    serial: u32,
    parent_serial: u32,
}

const NO_LINK: usize = usize::MAX;

#[derive(Default)]
pub struct Published {
    // A validated replacement owns topology and authority. A checked scalar
    // update can only change an existing slider's value within its old range.
    scene: Scene,
    pub live: bool,
    serial: u32,
    entries: BTreeMap<String, Entry>,
    // Parent, next sibling, previous sibling, first child, last child.
    links: Vec<[usize; 5]>,
}

impl Published {
    pub fn publish(&mut self, next: Scene) -> bool {
        self.replace_scene(next).is_some()
    }

    #[cfg(any(windows, test))]
    pub(crate) fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Own one scene and return the exact previous scene for event comparison.
    /// Value-only changes reuse the already validated topology and authority.
    pub(crate) fn replace_scene(&mut self, next: Scene) -> Option<Scene> {
        self.replace_scene_inner(next, true)
    }

    fn replace_scene_inner(&mut self, next: Scene, reuse_index: bool) -> Option<Scene> {
        self.replace_scene_checked(next, reuse_index, true)
    }

    fn replace_scene_checked(
        &mut self,
        next: Scene,
        reuse_index: bool,
        reuse_membership: bool,
    ) -> Option<Scene> {
        if !next.valid_header() || self.serial.checked_add(next.nodes.len() as u32).is_none() {
            self.close();
            return None;
        }
        let same = self.live && self.scene.context == next.context;
        let stable = reuse_index
            && same
            && self.scene.nodes.len() == next.nodes.len()
            && self.scene.nodes.iter().zip(&next.nodes).all(|(a, b)| {
                a.id == b.id
                    && a.parent == b.parent
                    && a.identity == b.identity
                    && a.role == b.role
                    && a.provider_mask() == b.provider_mask()
            });
        // The current scene is private and could only have been published
        // after validation. Exact ordered IDs and parents imply the same
        // unique membership and parent precedence; nevertheless recheck
        // *all* scalar/text/geometry/scroll limits. Structural changes still
        // take the complete independent HashSet path. No probabilistic hash.
        let valid = if stable && reuse_membership {
            next.nodes.iter().all(Scene::valid_fields)
        } else {
            next.valid()
        };
        if !valid {
            self.close();
            return None;
        }
        if stable {
            return Some(std::mem::replace(&mut self.scene, next));
        }
        let mut entries = BTreeMap::<String, Entry>::new();
        let mut links = vec![[NO_LINK; 5]; next.nodes.len()];
        for (index, node) in next.nodes.iter().enumerate() {
            // Scene::valid guarantees a unique, already visited parent.
            let parent_serial = if index == 0 {
                0
            } else {
                let parent = entries.get(&node.parent).expect("validated parent");
                links[index][0] = parent.index;
                let previous = links[parent.index][4];
                if previous == NO_LINK {
                    links[parent.index][3] = index;
                } else {
                    links[previous][1] = index;
                    links[index][2] = previous;
                }
                links[parent.index][4] = index;
                parent.serial
            };
            let reuse = self.entries.get(&node.id).filter(|entry| {
                self.live
                    && (node.id == "pianino.studio" || same)
                    && entry.parent_serial == parent_serial
                    && self.scene.nodes.get(entry.index).is_some_and(|old| {
                        old.identity == node.identity
                            && old.role == node.role
                            && old.provider_mask() == node.provider_mask()
                    })
            });
            let serial = reuse.map(|e| e.serial).unwrap_or_else(|| {
                self.serial += 1;
                self.serial
            });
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
        self.links = links;
        self.live = true;
        Some(std::mem::replace(&mut self.scene, next))
    }

    pub(crate) fn serial_for(&self, id: &str) -> Option<u32> {
        if !self.live {
            return None;
        }
        Some(self.entries.get(id)?.serial)
    }

    pub fn ticket(&self, id: &str) -> Option<Ticket> {
        Some(Ticket {
            id: id.into(),
            serial: self.serial_for(id)?,
        })
    }

    pub fn resolve(&self, ticket: &Ticket) -> Option<&Node> {
        if !self.live {
            return None;
        }
        let entry = self.entries.get(&ticket.id)?;
        if entry.serial != ticket.serial {
            return None;
        }
        self.scene.nodes.get(entry.index)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn range_value_update(&self, id: &str, next: Range) -> Option<RangeValueUpdate> {
        let (node, serial) = self.lookup_node(id)?;
        if !range_value_update_allowed(node, next) {
            return None;
        }
        Some(RangeValueUpdate {
            ticket: Ticket {
                id: node.id.clone(),
                serial,
            },
            before: node.range?,
            after: next,
        })
    }

    #[cfg(any(windows, test))]
    pub(crate) fn apply_range_value_update(&mut self, update: &RangeValueUpdate) -> bool {
        if !self.live {
            return false;
        }
        let Some(entry) = self.entries.get(&update.ticket.id) else {
            return false;
        };
        if entry.serial != update.ticket.serial {
            return false;
        }
        let Some(node) = self.scene.nodes.get_mut(entry.index) else {
            return false;
        };
        if node.range != Some(update.before) || !range_value_update_allowed(node, update.after) {
            return false;
        }
        node.range.as_mut().expect("validated slider range").value = update.after.value;
        true
    }

    /// Borrow the current validated descriptor while the scene is held.
    /// The registry needs an owned ticket only when materializing a new
    /// COM object. This path cannot grant authority to a revoked source.
    #[cfg(any(windows, test))]
    pub(crate) fn lookup_node(&self, id: &str) -> Option<(&Node, u32)> {
        if !self.live {
            return None;
        }
        let entry = self.entries.get(id)?;
        Some((self.scene.nodes.get(entry.index)?, entry.serial))
    }

    #[cfg(any(windows, test))]
    pub(crate) fn related_node(&self, ticket: &Ticket, direction: usize) -> Option<(&Node, u32)> {
        if !self.live {
            return None;
        }
        let entry = self.entries.get(&ticket.id)?;
        if entry.serial != ticket.serial {
            return None;
        }
        let target = *self.links.get(entry.index)?.get(direction)?;
        let node = self.scene.nodes.get(target)?;
        self.lookup_node(&node.id)
    }

    // Retain the original owned route independently in parity tests.
    #[cfg(test)]
    pub(crate) fn related(&self, ticket: &Ticket, direction: usize) -> Option<Ticket> {
        self.resolve(ticket)?;
        let index = self.entries.get(&ticket.id)?.index;
        let target = *self.links.get(index)?.get(direction)?;
        self.ticket(&self.scene.nodes.get(target)?.id)
    }

    /// Read Selection from validated direct-child links rather than scanning
    /// unrelated controls. Keep scene order and the original ticket authority.
    #[cfg(any(windows, test))]
    pub(crate) fn selected_children(&self, ticket: &Ticket) -> Option<Vec<Ticket>> {
        self.resolve(ticket)?;
        let index = self.entries.get(&ticket.id)?.index;
        let mut child = self.links.get(index)?[3];
        let mut selected = Vec::new();
        while child != NO_LINK {
            let node = self.scene.nodes.get(child)?;
            if node.selected == Some(true) {
                selected.push(self.ticket(&node.id)?);
            }
            child = self.links.get(child)?[1];
        }
        Some(selected)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn serial_ceiling(&self) -> u32 {
        self.serial
    }

    #[cfg(test)]
    pub(crate) fn live_serials(&self) -> impl Iterator<Item = u32> + '_ {
        self.entries.values().map(|entry| entry.serial)
    }

    pub fn close(&mut self) {
        self.live = false;
        self.entries.clear();
        self.links.clear();
        // An invalidated provider may survive a window. It must not
        // keep the entire semantic library and text documents alive.
        self.scene = Scene::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    fn seek_scene(value: f64) -> Scene {
        let mut next = scene("studio-source-one");
        let mut seek = Node::new(
            "studio.seek",
            "Позиция",
            Role::Slider,
            Bounds {
                x: 36.,
                y: 400.,
                width: 700.,
                height: 20.,
            },
        );
        seek.range_continuous = true;
        seek.range = Some(Range {
            value,
            min: 0.,
            max: 5.,
            step: 5.,
        });
        next.nodes.push(seek);
        next
    }

    #[test]
    fn transport_ticks_update_seek_without_rebuilding_tree_or_idle_authority() {
        let mut policy = CapturePolicy::default();
        let mut stamp = PollStamp {
            phase: 2,
            ..PollStamp::default()
        };
        let mut published = Published::default();
        let kind = CaptureKind::win32_message(0x113, 1);
        assert!(policy.after_dispatch(kind, || stamp.clone()));
        assert!(published.publish(seek_scene(1.25)));
        let ticket = published.ticket("studio.seek").unwrap();
        let entries = published.entries.clone();
        let links = published.links.clone();
        let serial = published.serial;
        let storage = published.scene.nodes.as_ptr();
        let unchanged = published.scene.nodes[..2].to_vec();
        for value in [1.251, 1.5, 1.875, 2.75] {
            assert!(
                !policy.after_dispatch(kind, || stamp.clone()),
                "a frame is not a rebuild"
            );
            let next = Range {
                value,
                min: 0.,
                max: 5.,
                step: 5.,
            };
            let update = published.range_value_update("studio.seek", next).unwrap();
            assert_eq!(update.ticket, ticket);
            assert_eq!(update.values().1, value);
            assert!(published.apply_range_value_update(&update));
            assert_eq!(published.resolve(&ticket).unwrap().range, Some(next));
            assert_eq!(published.scene.nodes.as_ptr(), storage);
            assert_eq!(published.entries, entries);
            assert_eq!(published.links, links);
            assert_eq!(published.serial, serial);
            assert_eq!(&published.scene.nodes[..2], unchanged.as_slice());
        }
        // Phase transitions keep the original full-publication path. Repeated
        // idle/paused ticks then allocate no update and no new authority.
        for phase in [3, 4, 0] {
            stamp.phase = phase;
            assert!(policy.after_dispatch(kind, || stamp.clone()));
            assert!(published.publish(seek_scene(0.)));
            let idle = published.scene.clone();
            let range = published.resolve(&ticket).unwrap().range.unwrap();
            for _ in 0..100 {
                assert!(!policy.after_dispatch(kind, || stamp.clone()));
                assert!(published.range_value_update("studio.seek", range).is_none());
            }
            assert_eq!(published.scene, idle);
            assert_eq!(published.serial, serial);
        }
    }

    #[test]
    fn seek_scalar_updates_refuse_hidden_replaced_stale_or_changed_ranges() {
        for case in 0..8 {
            let original = seek_scene(1.25);
            let mut published = Published::default();
            assert!(published.publish(original.clone()));
            let update = published
                .range_value_update(
                    "studio.seek",
                    Range {
                        value: 1.5,
                        min: 0.,
                        max: 5.,
                        step: 5.,
                    },
                )
                .unwrap();
            let mut changed = original;
            let node = &mut changed.nodes[2];
            match case {
                0 => node.offscreen = true,
                1 => node.enabled = false,
                2 => node.read_only = true,
                3 => node.range.as_mut().unwrap().max = 6.,
                4 => node.range.as_mut().unwrap().value = 2.,
                5 => node.identity = "replacement-control".into(),
                6 => changed.context = "replacement-document".into(),
                _ => {
                    changed.nodes.pop();
                }
            }
            assert!(published.publish(changed.clone()));
            assert!(!published.apply_range_value_update(&update), "case {case}");
            assert_eq!(published.scene, changed);
        }
        let mut published = Published::default();
        assert!(published.publish(seek_scene(1.25)));
        for value in [f64::NAN, f64::INFINITY, -0.1, 5.1, 1.25] {
            assert!(
                published
                    .range_value_update(
                        "studio.seek",
                        Range {
                            value,
                            min: 0.,
                            max: 5.,
                            step: 5.,
                        }
                    )
                    .is_none()
            );
        }
        let update = published
            .range_value_update(
                "studio.seek",
                Range {
                    value: 1.5,
                    min: 0.,
                    max: 5.,
                    step: 5.,
                },
            )
            .unwrap();
        assert!(published.apply_range_value_update(&update));
        assert!(
            !published.apply_range_value_update(&update),
            "a stale scalar cannot be replayed"
        );
        published.close();
        assert!(!published.apply_range_value_update(&update));
        assert!(
            published
                .range_value_update(
                    "studio.seek",
                    Range {
                        value: 2.,
                        min: 0.,
                        max: 5.,
                        step: 5.,
                    }
                )
                .is_none()
        );
    }

    #[test]
    fn owned_stable_publication_keeps_exact_original_authority_and_old_scene() {
        let first = scene("studio");
        let mut reference = Published::default();
        let mut candidate = Published::default();
        assert!(reference.publish(first.clone()));
        assert!(candidate.publish(first.clone()));
        let original = candidate.ticket("source.action.save").unwrap();
        let ticket_key = candidate.entries.keys().next().unwrap().as_ptr();
        let mut next = first.clone();
        next.nodes[1].name = "Changed".into();
        next.nodes[1].enabled = false;
        assert_eq!(
            reference.replace_scene_inner(next.clone(), false),
            candidate.replace_scene(next.clone())
        );
        assert_eq!(
            candidate.entries.keys().next().unwrap().as_ptr(),
            ticket_key
        );
        assert_eq!(reference.scene, candidate.scene);
        assert_eq!(reference.entries, candidate.entries);
        assert_eq!(reference.links, candidate.links);
        assert!(!candidate.resolve(&original).unwrap().enabled);
        next.nodes[1].identity = "new owner".into();
        assert_eq!(
            reference.replace_scene_inner(next.clone(), false),
            candidate.replace_scene(next.clone())
        );
        assert_eq!(reference.entries, candidate.entries);
        assert!(candidate.resolve(&original).is_none());
        next.nodes[1].bounds.width = f64::NAN;
        assert!(candidate.replace_scene(next).is_none());
        assert!(candidate.scene.nodes.is_empty() && !candidate.live);
        assert!(candidate.publish(first.clone()));
        candidate.serial = u32::MAX;
        assert!(candidate.replace_scene(first).is_none());
        assert!(candidate.scene.nodes.is_empty() && !candidate.live);
    }

    #[test]
    fn stable_membership_reuse_matches_current_full_validation() {
        let initial = selection_scene();
        assert!(initial.valid());
        for kind in 0..15 {
            let mut next = initial.clone();
            match kind {
                0 => next.nodes[2].name = "Новое название".into(),
                1 => next.nodes[2].help = "Новая подсказка".into(),
                2 => next.nodes[2].bounds.x = -200.,
                3 => next.nodes[2].name.clear(),
                4 => next.nodes[2].name = "x".repeat(16_385),
                5 => next.nodes[2].help = "x".repeat(32_769),
                6 => next.nodes[2].bounds.width = f64::NAN,
                7 => next.nodes[2].bounds.height = -1.,
                8 => next.nodes[2].bounds.y = f64::INFINITY,
                9 => {
                    next.nodes[2].scroll = Some(Scroll {
                        first: 2,
                        visible: 0,
                        total: 10,
                    });
                }
                10 => next.nodes[3].id = next.nodes[2].id.clone(),
                11 => next.nodes[2].parent = next.nodes[3].id.clone(),
                12 => next.nodes[2].identity = "new owner".into(),
                13 => next.context = "x".repeat(32_769),
                _ => next.nodes[2].enabled = false,
            }
            let mut reference = Published::default();
            let mut candidate = Published::default();
            assert!(reference.publish(initial.clone()));
            assert!(candidate.publish(initial.clone()));
            let held = candidate.ticket("selection.0").unwrap();
            let expected = next.valid();
            assert_eq!(
                reference.replace_scene_checked(next.clone(), true, false),
                candidate.replace_scene(next)
            );
            assert_eq!(candidate.live, expected);
            assert_eq!(reference.scene(), candidate.scene());
            assert_eq!(reference.entries, candidate.entries);
            assert_eq!(reference.links, candidate.links);
            assert_eq!(reference.serial, candidate.serial);
            assert_eq!(reference.resolve(&held), candidate.resolve(&held));
        }
    }

    #[test]
    #[ignore = "explicit paired comparison against the current membership validator"]
    fn measured_stable_membership_reuse() {
        use std::{hint::black_box, time::Instant};
        let initial = selection_scene();
        let mut reference = Published::default();
        let mut candidate = Published::default();
        assert!(reference.publish(initial.clone()));
        assert!(candidate.publish(initial.clone()));
        for pair in 0..7 {
            let mut old_ns = 0;
            let mut new_ns = 0;
            for round in 0..20 {
                let mut next = initial.clone();
                next.nodes[2 + 97 * round].name = format!("Changed {pair}-{round}");
                let a = next.clone();
                let b = next;
                let run_reference = || {
                    let start = Instant::now();
                    let old = reference
                        .replace_scene_checked(black_box(a), true, false)
                        .unwrap();
                    old_ns += start.elapsed().as_nanos();
                    old
                };
                let run_candidate = || {
                    let start = Instant::now();
                    let old = candidate.replace_scene(black_box(b)).unwrap();
                    new_ns += start.elapsed().as_nanos();
                    old
                };
                let (old, new) = if (pair + round) % 2 == 0 {
                    (run_reference(), run_candidate())
                } else {
                    let new = run_candidate();
                    (run_reference(), new)
                };
                assert_eq!(old, new);
                assert_eq!(reference.scene(), candidate.scene());
                assert_eq!(reference.entries, candidate.entries);
                assert_eq!(reference.links, candidate.links);
                assert_eq!(reference.serial, candidate.serial);
            }
            eprintln!(
                "PN_STABLE_MEMBERSHIP_PAIR pair={pair} nodes={} rounds=20 full_ns={old_ns} reused_ns={new_ns} exact=true",
                initial.nodes.len()
            );
        }
    }

    fn ordered_validation_reference(scene: &Scene) -> bool {
        let mut ids = std::collections::BTreeSet::new();
        scene.nodes.len() <= 12_288
            && scene.context.len() <= 32_768
            && scene
                .nodes
                .first()
                .is_some_and(|n| n.id == "pianino.studio" && n.parent.is_empty())
            && scene.nodes.iter().all(|n| {
                (n.id == "pianino.studio" || ids.contains(n.parent.as_str()))
                    && ids.insert(n.id.as_str())
                    && !n.id.is_empty()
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

    #[test]
    fn membership_validation_matches_ordered_reference_including_malformed_scenes() {
        let initial = selection_scene();
        assert!(initial.valid());
        let mut variants = vec![initial.clone(), Scene::default()];
        for kind in 0..10 {
            let mut next = initial.clone();
            match kind {
                0 => next.nodes[3].id = next.nodes[2].id.clone(),
                1 => next.nodes[2].parent = next.nodes[3].id.clone(),
                2 => next.nodes[2].parent = "absent".into(),
                3 => next.nodes[0].parent = "invalid-root-parent".into(),
                4 => next.nodes[2].name.clear(),
                5 => next.nodes[2].bounds.width = f64::NAN,
                6 => next.nodes[2].bounds.height = -1.,
                7 => next.nodes[2].identity = "x".repeat(32_769),
                8 => next.context = "x".repeat(32_769),
                _ => next.nodes[2].id = "x".repeat(257),
            }
            variants.push(next);
        }
        for next in variants {
            assert_eq!(next.valid(), ordered_validation_reference(&next));
        }
        let mut tree = Published::default();
        assert!(tree.publish(initial.clone()));
        let held = tree.ticket("selection.0").unwrap();
        let mut changed = initial;
        changed.nodes[2].bounds.height = f64::INFINITY;
        assert!(!tree.publish(changed));
        assert!(tree.resolve(&held).is_none());
    }

    #[test]
    fn owned_unicode_truncation_matches_scalar_collection_and_reuses_storage() {
        let strings = ["", "plain ASCII", "Русский текст 🎹", "a\u{0301}🧑‍🎤"];
        for value in strings {
            for limit in 0..=value.chars().count() + 2 {
                let mut actual = value.to_owned();
                let before = actual.as_ptr();
                let expected: String = value.chars().take(limit).collect();
                truncate_scalars(&mut actual, limit);
                assert_eq!(actual, expected);
                assert_eq!(actual.as_ptr(), before);
            }
        }
        let mut actual = "🎹".repeat(8193);
        truncate_scalars(&mut actual, 8192);
        assert_eq!(actual.chars().count(), 8192);
    }

    #[test]
    #[ignore = "explicit membership validation component comparison"]
    fn measured_exact_scene_validation() {
        use std::{hint::black_box, time::Instant};

        let scene = selection_scene();
        assert!(ordered_validation_reference(&scene));
        for round in 0..5 {
            let reference = || {
                let start = Instant::now();
                for _ in 0..30 {
                    assert!(black_box(ordered_validation_reference(black_box(&scene))));
                }
                start.elapsed().as_nanos()
            };
            let candidate = || {
                let start = Instant::now();
                for _ in 0..30 {
                    assert!(black_box(black_box(&scene).valid()));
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
                "PN_SCENE_VALIDATION_PAIR round={round} nodes={} ordered_ns={a} membership_ns={b} exact=true",
                scene.nodes.len()
            );
        }
    }

    fn selection_scene() -> Scene {
        let mut scene = scene("selection");
        scene.nodes[1] = Node::new("selection.list", "List", Role::List, Bounds::default());
        for i in 0..32 {
            let mut row = Node::new(
                format!("selection.{i}"),
                "Row",
                Role::ListItem,
                Bounds::default(),
            );
            row.parent = "selection.list".into();
            row.selected = Some(i % 3 == 0);
            scene.nodes.push(row);
            let mut nested = Node::new(
                format!("nested.{i}"),
                "Nested",
                Role::ListItem,
                Bounds::default(),
            );
            nested.parent = format!("selection.{i}");
            nested.selected = Some(true);
            scene.nodes.push(nested);
        }
        for i in 0..10_000 {
            let mut row = Node::button(format!("unrelated.{i}"), "Other", Bounds::default());
            row.selected = Some(true);
            scene.nodes.push(row);
        }
        scene
    }

    fn scanned_selection(p: &Published, ticket: &Ticket) -> Option<Vec<Ticket>> {
        let node = p.resolve(ticket)?;
        Some(
            p.scene
                .nodes
                .iter()
                .filter(|row| row.parent == node.id && row.selected == Some(true))
                .filter_map(|row| p.ticket(&row.id))
                .collect(),
        )
    }

    #[test]
    fn indexed_selection_preserves_direct_children_order_and_stale_authority() {
        let mut s = selection_scene();
        let mut p = Published::default();
        assert!(p.publish(s.clone()));
        let list = p.ticket("selection.list").unwrap();
        let first = p.selected_children(&list).unwrap();
        assert_eq!(first.len(), 11);
        assert_eq!(Some(first.clone()), scanned_selection(&p, &list));
        s.nodes[2].selected = Some(false);
        s.nodes[4].selected = Some(true);
        s.nodes[2..6].rotate_left(2);
        assert!(p.publish(s.clone()));
        let next = p.selected_children(&list).unwrap();
        assert_ne!(first, next);
        assert_eq!(Some(next), scanned_selection(&p, &list));
        s.context = "another owner".into();
        assert!(p.publish(s));
        assert!(p.selected_children(&list).is_none());
        let new = p.ticket("selection.list").unwrap();
        assert_eq!(p.selected_children(&new), scanned_selection(&p, &new));
        p.close();
        assert!(p.selected_children(&new).is_none());
    }

    #[test]
    #[ignore = "explicit exact direct-child selection component comparison"]
    fn measured_indexed_direct_child_selection() {
        use std::{hint::black_box, time::Instant};
        let mut p = Published::default();
        assert!(p.publish(selection_scene()));
        let ticket = p.ticket("selection.list").unwrap();
        let expected = scanned_selection(&p, &ticket).unwrap();
        assert_eq!(expected.len(), 11);
        for round in 0..5 {
            let reference = || {
                let start = Instant::now();
                for _ in 0..1000 {
                    assert_eq!(black_box(scanned_selection(&p, &ticket).unwrap()), expected);
                }
                start.elapsed().as_nanos()
            };
            let candidate = || {
                let start = Instant::now();
                for _ in 0..1000 {
                    assert_eq!(black_box(p.selected_children(&ticket).unwrap()), expected);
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
                "PN_UIA_SELECTION_PAIR round={round} reference_ns={a} indexed_ns={b} exact=true"
            );
        }
    }

    #[test]
    #[ignore = "explicit exact component comparison"]
    fn measured_owned_publication() {
        use std::time::Instant;
        let mut initial = scene("large-library");
        for i in 0..10_000 {
            initial
                .nodes
                .push(Node::button(format!("row.{i}"), "Item", Bounds::default()));
        }
        let mut reference = Published::default();
        let mut candidate = Published::default();
        assert!(reference.publish(initial.clone()));
        assert!(candidate.publish(initial.clone()));
        let mut reference_ns = 0;
        let mut candidate_ns = 0;
        for round in 0..10 {
            let mut next = initial.clone();
            next.nodes[2 + 997 * round].name = format!("Changed {round}");
            let a = next.clone();
            let b = next;
            let run_reference = || {
                let start = Instant::now();
                let old = reference.replace_scene_inner(a, false).unwrap();
                reference_ns += start.elapsed().as_nanos();
                old
            };
            let run_candidate = || {
                let start = Instant::now();
                let old = candidate.replace_scene(b).unwrap();
                candidate_ns += start.elapsed().as_nanos();
                old
            };
            let (a, b) = if round % 2 == 0 {
                (run_reference(), run_candidate())
            } else {
                let b = run_candidate();
                (run_reference(), b)
            };
            assert_eq!(a, b);
            assert_eq!(reference.scene, candidate.scene);
            assert_eq!(reference.entries, candidate.entries);
            assert_eq!(reference.links, candidate.links);
            assert_eq!(reference.serial, candidate.serial);
        }
        eprintln!(
            "PN_OWNED_PUBLICATION nodes={} pairs=10 reference_ns={} owned_ns={} exact=true",
            initial.nodes.len(),
            reference_ns,
            candidate_ns
        );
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
        assert!(policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));
        tree.publish(playing.clone());
        let play = tree.ticket("studio.play").unwrap();
        assert!(!policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));

        // Dispatch starts with the old Playing state. The handler finishes
        // playback and removes its timer, so no subsequent tick can repair it.
        state.phase = 5;
        let mut finished = playing;
        finished.nodes[1].name = "Повторить".into();
        finished.nodes[1].enabled = true;
        if policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()) {
            tree.publish(finished);
        }
        let current = tree.resolve(&play).unwrap();
        assert_eq!(current.name, "Повторить");
        assert!(current.enabled);
        assert!(!policy.after_dispatch(CaptureKind::Transient, || panic!(
            "paint must not repair stale semantics"
        )));
        // Library/writer/import completion must not share the transport cache.
        assert!(policy.after_dispatch(CaptureKind::Ordinary, || panic!(
            "ordinary messages always capture"
        )));
    }
    #[test]
    fn ordinary_play_then_final_tick_cannot_reuse_an_old_ready_stamp() {
        let mut policy = CapturePolicy::default();
        let ready = PollStamp {
            phase: 5,
            ready_has_position: true,
            ..PollStamp::default()
        };
        let mut tree = Published::default();
        let mut frame = scene("studio");
        frame.nodes[1].id = "studio.play".into();
        frame.nodes[1].name = "Повторить".into();
        assert!(policy.after_dispatch(CaptureKind::TransportPoll, || ready.clone()));
        assert!(tree.publish(frame.clone()));
        let play = tree.ticket("studio.play").unwrap();

        // Very short composition: Play and its final tick occur without
        // an intermediate playing poll. The last poll cached Ready.
        assert!(policy.after_dispatch(CaptureKind::Ordinary, || panic!(
            "ordinary capture needs no poll stamp"
        )));
        let mut playing = frame.clone();
        playing.nodes[1].enabled = false;
        assert!(tree.publish(playing));
        if policy.after_dispatch(CaptureKind::TransportPoll, || ready.clone()) {
            assert!(tree.publish(frame));
        }
        assert!(tree.resolve(&play).unwrap().enabled);
        assert!(!policy.after_dispatch(CaptureKind::TransportPoll, || ready.clone()));
    }

    #[test]
    fn early_consumed_native_input_uses_its_own_capture_kind() {
        let mut policy = CapturePolicy::default();
        let ready = PollStamp::default();
        let classify = CaptureKind::win32_message;
        assert!(policy.after_dispatch(classify(0x113, 1), || ready.clone()));
        // The appearance panel can consume a key or click before the
        // ordinary accessibility action router is entered.
        assert!(!policy.after_dispatch(classify(0x200, 0), || panic!("hover")));
        assert!(policy.after_dispatch(classify(0x100, 9), || panic!("key")));
        assert!(policy.after_dispatch(classify(0x113, 1), || ready.clone()));
        assert!(!policy.after_dispatch(classify(0x0f, 0), || panic!("paint")));
        assert!(policy.after_dispatch(classify(0x201, 0), || panic!("click")));
        assert!(policy.after_dispatch(classify(0x113, 1), || ready.clone()));
        assert!(!policy.after_dispatch(classify(0x8152, 984), || panic!("metric")));
        assert!(!policy.after_dispatch(classify(0x113, 1), || ready));
    }

    #[test]
    fn direct_com_publication_invalidates_cache_without_affecting_transient_paint() {
        let mut policy = CapturePolicy::default();
        let ready = PollStamp::default();
        assert!(policy.after_dispatch(CaptureKind::TransportPoll, || ready.clone()));
        policy.invalidate_poll();
        assert!(
            !policy.after_dispatch(CaptureKind::Transient, || panic!("paint must not capture"))
        );
        assert!(policy.after_dispatch(CaptureKind::TransportPoll, || ready.clone()));
        assert!(!policy.after_dispatch(CaptureKind::TransportPoll, || ready));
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
        assert!(policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));
        tree.publish(hearing.clone());
        let stop = tree.ticket("source.command.stop").unwrap();
        assert!(!policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));

        state.audition = None;
        assert_eq!(state.phase, 0);
        let mut ready = hearing;
        ready.nodes[1].id = "source.action.source".into();
        ready.nodes[1].name = "Исходник".into();
        if policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()) {
            tree.publish(ready);
        }
        assert!(tree.resolve(&stop).is_none());
        assert!(tree.ticket("source.action.source").is_some());
        assert!(!policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));
        state.source_message = Some("Прослушивание прервано");
        state.source_error = true;
        assert!(policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));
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
        assert!(policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));
        tree.publish(pending.clone());
        let held = tree.ticket("review.open").unwrap();
        assert!(!policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));

        // The worker completed after HISTORY_READY or during the last idle
        // timer. No playhead or phase change exists to trigger a capture.
        state.review_revision = Some((9, 2));
        pending.context = "review:9:2".into();
        pending.nodes[1].enabled = true;
        if policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()) {
            tree.publish(pending);
        }
        assert!(tree.resolve(&held).is_none());
        assert!(
            tree.resolve(&tree.ticket("review.open").unwrap())
                .unwrap()
                .enabled
        );
        assert!(!policy.after_dispatch(CaptureKind::TransportPoll, || state.clone()));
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
    fn parent_generation_and_pattern_changes_revoke_descendants_only() {
        let mut tree = Published::default();
        let mut s = scene("same");
        let mut parent = Node::new("list", "List", Role::List, Bounds::default());
        parent.identity = "first".into();
        let mut child = Node::button("child", "Child", Bounds::default());
        child.parent = parent.id.clone();
        let mut grandchild = Node::button("grandchild", "Grandchild", Bounds::default());
        grandchild.parent = child.id.clone();
        s.nodes.extend([parent, child, grandchild]);
        assert!(tree.publish(s.clone()));
        let independent = tree.ticket("source.action.save").unwrap();
        let root = tree.ticket("pianino.studio").unwrap();
        let old = ["list", "child", "grandchild"].map(|id| tree.ticket(id).unwrap());
        let ceiling = tree.serial_ceiling();
        s.nodes[2].identity = "second".into();
        assert!(tree.publish(s.clone()));
        assert_eq!(tree.live_serials().count(), 5);
        for ticket in old {
            assert!(tree.resolve(&ticket).is_none());
            assert!(tree.ticket(&ticket.id).unwrap().serial > ceiling);
        }
        assert!(tree.resolve(&root).is_some());
        assert!(tree.resolve(&independent).is_some());
        let child = tree.ticket("child").unwrap();
        let descendant = tree.ticket("grandchild").unwrap();
        s.nodes[3].toggle = Some(false);
        assert!(tree.publish(s.clone()));
        assert!(tree.resolve(&child).is_none());
        assert!(tree.resolve(&descendant).is_none());
        let child = tree.ticket("child").unwrap();
        s.nodes[3].toggle = Some(true);
        s.nodes[3].name = "new text".into();
        assert!(tree.publish(s.clone()));
        assert!(tree.resolve(&child).is_some());
        s.nodes[3].parent = "pianino.studio".into();
        assert!(tree.publish(s));
        assert!(tree.resolve(&child).is_none());
        assert!(tree.resolve(&independent).is_some());
    }

    fn reference_link(s: &Scene, id: &str, direction: usize) -> Option<String> {
        let node = s.node(id)?;
        match direction {
            0 => (!node.parent.is_empty()).then(|| node.parent.clone()),
            1 | 2 => {
                let rows: Vec<_> = s
                    .nodes
                    .iter()
                    .filter(|n| n.parent == node.parent && n.id != "pianino.studio")
                    .collect();
                let index = rows.iter().position(|n| n.id == id)?;
                let next = if direction == 1 {
                    index + 1
                } else {
                    index.checked_sub(1)?
                };
                rows.get(next).map(|n| n.id.clone())
            }
            3 => s
                .nodes
                .iter()
                .find(|n| n.parent == id)
                .map(|n| n.id.clone()),
            4 => s
                .nodes
                .iter()
                .rev()
                .find(|n| n.parent == id)
                .map(|n| n.id.clone()),
            _ => None,
        }
    }

    #[test]
    fn indexed_navigation_matches_original_scan_after_reorder_and_close() {
        let mut tree = Published::default();
        let mut s = scene("same");
        for i in 0..24 {
            let mut item = Node::button(format!("child.{i}"), "Item", Bounds::default());
            if i % 3 == 2 {
                item.parent = format!("child.{}", i - 1);
            }
            s.nodes.push(item);
        }
        for _ in 0..2 {
            assert!(tree.publish(s.clone()));
            for node in &s.nodes {
                let ticket = tree.ticket(&node.id).unwrap();
                for direction in 0..=5 {
                    assert_eq!(
                        tree.related(&ticket, direction).map(|t| t.id),
                        reference_link(&s, &node.id, direction)
                    );
                }
            }
            s.nodes.swap(2, 3);
        }
        let old = tree.ticket("child.0").unwrap();
        tree.close();
        assert!(tree.related(&old, 0).is_none());
        assert!(tree.publish(s));
        assert!(tree.related(&old, 0).is_none());
    }

    #[test]
    #[ignore = "explicit measured navigation comparison"]
    fn measured_exact_indexed_navigation() {
        use std::time::Instant;
        let mut s = scene("large-library");
        for i in 0..10_000 {
            s.nodes
                .push(Node::button(format!("row.{i}"), "Item", Bounds::default()));
        }
        let mut tree = Published::default();
        assert!(tree.publish(s.clone()));
        let queries: Vec<_> = (0..1000)
            .map(|i| {
                let id = format!("row.{}", (i * 7919) % 10_000);
                (tree.ticket(&id).unwrap(), 1 + i % 2)
            })
            .collect();
        let start = Instant::now();
        let reference: Vec<_> = queries
            .iter()
            .map(|(t, d)| reference_link(&s, &t.id, *d))
            .collect();
        let baseline = start.elapsed();
        let start = Instant::now();
        let indexed: Vec<_> = queries
            .iter()
            .map(|(t, d)| tree.related(t, *d).map(|v| v.id))
            .collect();
        let elapsed = start.elapsed();
        assert_eq!(reference, indexed);
        eprintln!(
            "PN_UIA_NAV_RESULT nodes={} queries={} baseline_ns={} indexed_ns={} exact=true",
            s.nodes.len(),
            queries.len(),
            baseline.as_nanos(),
            elapsed.as_nanos()
        );
    }

    #[test]
    fn borrowed_provider_navigation_matches_owned_tickets_after_revocation() {
        let mut p = Published::default();
        let mut s = selection_scene();
        assert!(p.publish(s.clone()));
        let old: Vec<_> = s.nodes.iter().map(|n| p.ticket(&n.id).unwrap()).collect();
        for _ in 0..2 {
            for t in &old {
                for direction in 0..=5 {
                    let owned = p.related(t, direction);
                    let borrowed = p.related_node(t, direction);
                    assert_eq!(
                        owned.as_ref().map(|t| (t.id.as_str(), t.serial)),
                        borrowed.map(|(n, serial)| (n.id.as_str(), serial))
                    );
                }
                let fresh = p.ticket(&t.id);
                assert_eq!(
                    fresh.as_ref().map(|t| (t.id.as_str(), t.serial)),
                    p.lookup_node(&t.id)
                        .map(|(n, serial)| (n.id.as_str(), serial))
                );
            }
            s.context.push('x');
            assert!(p.publish(s.clone()));
        }
        p.close();
        for t in &old {
            assert!(p.lookup_node(&t.id).is_none());
            assert!(p.related_node(t, 0).is_none());
        }
    }

    #[test]
    #[ignore = "paired descriptor lookup only, not process CPU"]
    fn measured_borrowed_provider_navigation() {
        use std::{hint::black_box, time::Instant};

        let mut s = scene("large-library");
        for i in 0..10_000 {
            s.nodes
                .push(Node::button(format!("row.{i}"), "Item", Bounds::default()));
        }
        let mut p = Published::default();
        assert!(p.publish(s));
        let requests: Vec<_> = (0..10_000)
            .map(|i| p.ticket(&format!("row.{}", (i * 7919) % 10_000)).unwrap())
            .collect();
        for pair in 0..5 {
            let mut times = [0; 2];
            let mut sums = [0u64; 2];
            for arm in [pair % 2, 1 - pair % 2] {
                let start = Instant::now();
                for _ in 0..10 {
                    for (i, t) in requests.iter().enumerate() {
                        let d = if i % 2 == 0 { 0 } else { 1 };
                        let result = if arm == 0 {
                            p.related(black_box(t), d)
                                .and_then(|t| p.resolve(&t).map(|n| (n, t.serial)))
                        } else {
                            p.related_node(black_box(t), d)
                        };
                        if let Some((n, serial)) = result {
                            sums[arm] += u64::from(serial) + n.id.len() as u64;
                            black_box(n);
                        }
                    }
                }
                times[arm] = start.elapsed().as_nanos();
            }
            assert_eq!(sums[0], sums[1]);
            println!(
                "PN_BORROWED_NAV_PAIR pair={pair} queries=100000 old_ns={} new_ns={} exact=true",
                times[0], times[1]
            );
        }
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
