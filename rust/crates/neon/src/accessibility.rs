//! Platform-independent semantic tree. A published element keeps its identity
//! while its value changes; removal or a different document invalidates it.
use std::collections::{BTreeMap, BTreeSet};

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
impl Range {
    pub fn accepts(self, value: f64) -> bool {
        value.is_finite()
            && value >= self.min
            && value <= self.max
            && ((value - self.min) / self.step).fract().abs() < 0.000001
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
    pub focused: bool,
    pub offscreen: bool,
    pub invoke: bool,
    pub toggle: Option<bool>,
    pub value: Option<String>,
    pub read_only: bool,
    pub range: Option<Range>,
    pub selected: Option<bool>,
    pub multiple: bool,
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
            focused: false,
            offscreen: false,
            invoke: false,
            toggle: None,
            value: None,
            read_only: false,
            range: None,
            selected: None,
            multiple: false,
        }
    }
    pub fn button(id: impl Into<String>, name: impl Into<String>, bounds: Bounds) -> Self {
        let mut n = Self::new(id, name, Role::Button, bounds);
        n.focusable = true;
        n.invoke = true;
        n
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
    pub fn valid(&self) -> bool {
        let mut ids = BTreeSet::new();
        self.nodes.len() <= 12_288
            && self.context.len() <= 32_768
            && self
                .nodes
                .first()
                .is_some_and(|n| n.id == "pianino.studio" && n.parent.is_empty())
            && self.nodes.iter().all(|n| {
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
            })
    }
    pub fn focus(&self) -> Option<&str> {
        self.nodes
            .iter()
            .find(|n| n.focused && n.focusable && n.enabled && !n.offscreen)
            .map(|n| n.id.as_str())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: String,
    pub serial: u32,
}
#[derive(Default)]
pub struct Published {
    pub scene: Scene,
    pub live: bool,
    serial: u32,
    tickets: BTreeMap<String, u32>,
    indices: BTreeMap<String, usize>,
}
impl Published {
    pub fn publish(&mut self, next: Scene) -> bool {
        if !next.valid() || self.serial.checked_add(next.nodes.len() as u32).is_none() {
            self.close();
            return false;
        }
        let same = self.live && self.scene.context == next.context;
        let old: BTreeMap<_, _> = self
            .scene
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), n))
            .collect();
        let mut tickets = BTreeMap::new();
        for node in &next.nodes {
            let reuse = self.tickets.get(&node.id).copied().filter(|_| {
                node.id == "pianino.studio"
                    || same
                        && old.get(node.id.as_str()).is_some_and(|old| {
                            old.identity == node.identity && old.role == node.role
                        })
            });
            let serial = reuse.unwrap_or_else(|| {
                self.serial += 1;
                self.serial
            });
            tickets.insert(node.id.clone(), serial);
        }
        self.indices = next
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        self.scene = next;
        self.tickets = tickets;
        self.live = true;
        true
    }
    pub fn ticket(&self, id: &str) -> Option<Ticket> {
        self.live.then_some(()).and_then(|()| {
            Some(Ticket {
                id: id.into(),
                serial: *self.tickets.get(id)?,
            })
        })
    }
    pub fn resolve(&self, ticket: &Ticket) -> Option<&Node> {
        (self.live && self.tickets.get(&ticket.id) == Some(&ticket.serial))
            .then(|| {
                self.indices
                    .get(&ticket.id)
                    .and_then(|i| self.scene.nodes.get(*i))
            })
            .flatten()
    }
    pub fn close(&mut self) {
        self.live = false;
        self.tickets.clear();
        self.indices.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(scene("x").nodes[1].bounds.contains(-10., 45.));
    }
}
