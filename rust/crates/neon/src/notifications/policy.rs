use super::{Action, Category, Context, DEDUP_MS, Event, HISTORY_LIMIT, Kind, Preferences};
use std::collections::VecDeque;

const SOURCE_BYTES: usize = 128;
const MESSAGE_BYTES: usize = 4096;
const KEY_BYTES: usize = 256;

/// Session-only data. Neither this history nor event actions are persisted
/// in the UI preference file or automatically exported as diagnostics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    /// In-memory revision of this exact event, including explicit reading.
    /// A retained selection must not acknowledge or delete a later occurrence.
    pub revision: u64,
    pub category: Category,
    pub kind: Kind,
    pub source: String,
    pub message: String,
    pub count: u16,
    pub unread: bool,
    pub at_ms: u64,
    pub action: Option<Action>,
    key: Option<String>,
    update: bool,
}

impl Entry {
    pub fn clearable(&self) -> bool {
        !self.update
    }

    fn matches(&self, event: &Event, update: bool) -> bool {
        if self.update || update {
            return self.update && update;
        }
        if self.source != event.source
            || self.category != event.category
            || self.kind != event.kind
            || self.action != event.action
        {
            return false;
        }
        // An explicit producer identity is not display text. A progress
        // stream keeps its own stable key while its message changes.
        match (&self.key, &event.key) {
            (Some(old), Some(new)) => old == new,
            (None, None) => self.kind == Kind::Progress || self.message == event.message,
            _ => false,
        }
    }

    fn recent(&self, now: u64, window: u64) -> bool {
        now.checked_sub(self.at_ms).is_some_and(|age| age < window)
    }
}

struct Toast {
    entry: Entry,
    created_ms: u64,
    deadline_ms: u64,
    displayed: bool,
    visible: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Presentation<'a> {
    pub toast: Option<&'a Entry>,
    /// A one-shot request emitted only at an actual foreground display.
    pub play_sound: bool,
    /// Includes a temporarily hidden toast so it expires without an idle
    /// polling loop. None means that no expiry timer is needed.
    pub deadline_ms: Option<u64>,
}

pub struct Center {
    preferences: Preferences,
    entries: VecDeque<Entry>,
    // Popup-only identities outlive a shorter toast until the 15-second
    // dedup window closes. They never enter visible or persisted history.
    recent_popups: VecDeque<Entry>,
    toast: Option<Toast>,
    open: bool,
    update_pending: bool,
    next_id: u64,
}

fn bounded(text: String, limit: usize) -> String {
    let text = text.trim();
    let mut result = String::with_capacity(text.len().min(limit));
    for character in text.chars() {
        let character = if character == '\0' {
            '\u{fffd}'
        } else {
            character
        };
        if result.len() + character.len_utf8() > limit {
            break;
        }
        result.push(character);
    }
    result
}

impl Center {
    pub fn new(preferences: Preferences) -> Self {
        Self {
            preferences: preferences.normalized(),
            entries: VecDeque::with_capacity(HISTORY_LIMIT),
            recent_popups: VecDeque::with_capacity(HISTORY_LIMIT),
            toast: None,
            open: false,
            update_pending: false,
            next_id: 1,
        }
    }

    pub fn preferences(&self) -> Preferences {
        self.preferences
    }

    pub fn entries(&self) -> &VecDeque<Entry> {
        &self.entries
    }

    pub fn unread(&self) -> usize {
        self.entries.iter().filter(|entry| entry.unread).count()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn update_pending(&self) -> bool {
        self.update_pending
    }

    pub fn toast(&self) -> Option<&Entry> {
        self.toast
            .as_ref()
            .filter(|toast| toast.visible)
            .map(|toast| &toast.entry)
    }

    pub fn open(&mut self) {
        self.open = true;
        self.dismiss_toast();
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub fn dismiss_toast(&mut self) {
        self.toast = None;
    }

    pub fn mark_read(&mut self, id: u64, revision: u64) -> bool {
        let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.id == id && entry.revision == revision && entry.unread)
        else {
            return false;
        };
        let Some(next) = entry.revision.checked_add(1) else {
            return false;
        };
        entry.unread = false;
        entry.revision = next;
        if let Some(toast) = &mut self.toast
            && toast.entry.id == id
        {
            toast.entry = entry.clone();
        }
        true
    }

    /// Delete only the exact events shown before an explicit confirmation.
    /// New events, later occurrences of the same ID, and the current update
    /// remain available. Clearing history does not acknowledge retained events.
    pub fn clear(&mut self, confirmed: &[(u64, u64)]) -> usize {
        let matches =
            |entry: &Entry| entry.clearable() && confirmed.contains(&(entry.id, entry.revision));
        let before = self.entries.len();
        self.entries.retain(|entry| !matches(entry));
        if self
            .toast
            .as_ref()
            .is_some_and(|toast| matches(&toast.entry))
        {
            self.dismiss_toast();
        }
        self.recent_popups.retain(|entry| !matches(entry));
        before - self.entries.len()
    }

    /// Apply only after a successful preference save. Reset and Cancel
    /// operate on the editor's separate draft, never on this live policy.
    pub fn apply_preferences(&mut self, preferences: Preferences) {
        self.preferences = preferences.normalized();
        self.entries
            .retain(|entry| entry.update || self.preferences.retains(entry.category));
        self.dismiss_toast();
        self.recent_popups.clear();
    }

    fn expire(&mut self, now: u64) {
        self.recent_popups
            .retain(|entry| entry.recent(now, DEDUP_MS));
        if self
            .toast
            .as_ref()
            .is_some_and(|toast| now >= toast.deadline_ms || now < toast.created_ms)
        {
            self.dismiss_toast();
        }
    }

    pub fn observe(&mut self, context: Context) -> Presentation<'_> {
        self.expire(context.now_ms);
        if !context.foreground {
            self.close();
        }
        let mut play_sound = false;
        if let Some(toast) = &mut self.toast {
            toast.visible = context.foreground
                && !self.open
                && self
                    .preferences
                    .permits_popup(toast.entry.category, context.performing);
            if toast.visible && !toast.displayed {
                toast.displayed = true;
                play_sound = self.preferences.sound;
            }
        }
        Presentation {
            toast: self.toast(),
            play_sound,
            deadline_ms: self.toast.as_ref().map(|toast| toast.deadline_ms),
        }
    }

    /// Ordinary producers provide a category and optional stable identity;
    /// policy never infers meaning or an action from arbitrary message text.
    pub fn record(&mut self, event: Event, context: Context) -> bool {
        if event.category == Category::Updates {
            self.set_update(Some(event), context)
        } else {
            self.insert(event, context, false)
        }
    }

    /// The update producer explicitly withdraws its current action with
    /// None. It remains reachable after Clear or history mask changes.
    pub fn set_update(&mut self, event: Option<Event>, context: Context) -> bool {
        let Some(mut event) = event else {
            let changed = self.update_pending;
            self.update_pending = false;
            self.entries.retain(|entry| !entry.update);
            if self.toast.as_ref().is_some_and(|toast| toast.entry.update) {
                self.dismiss_toast();
            }
            return changed;
        };
        event.category = if event.kind == Kind::Error {
            Category::Errors
        } else {
            Category::Updates
        };
        event.action.get_or_insert(Action::OpenUpdates);
        self.insert(event, context, true)
    }

    fn insert(&mut self, mut event: Event, context: Context, update: bool) -> bool {
        self.expire(context.now_ms);
        if !context.foreground {
            self.close();
        }
        event.source = bounded(event.source, SOURCE_BYTES);
        event.message = bounded(event.message, MESSAGE_BYTES);
        event.key = event
            .key
            .map(|key| bounded(key, KEY_BYTES))
            .filter(|key| !key.is_empty());
        if event.message.is_empty() {
            return false;
        }
        if event.source.is_empty() {
            event.source = "Студия".into();
        }
        if update {
            self.update_pending = true;
        }
        let mut changed = false;
        if event.kind != Kind::Progress && !update {
            // A suppressed completion still retires its source's retained
            // progress. Otherwise the center could remain loading forever.
            let before = self.entries.len();
            self.entries.retain(|entry| {
                !(entry.kind == Kind::Progress
                    && entry.source == event.source
                    && entry.key == event.key)
            });
            changed = before != self.entries.len();
        }
        let retain = update || self.preferences.retains(event.category);
        let popup = event.kind != Kind::Progress
            && self
                .preferences
                .permits_popup(event.category, context.performing);
        if !retain && !popup {
            return changed;
        }
        let mut index = self.entries.iter().position(|entry| {
            entry.matches(&event, update)
                && (update
                    || event.kind == Kind::Progress
                    || entry.recent(context.now_ms, DEDUP_MS))
        });
        // Legacy adjacent surfaces can report the same unkeyed completion
        // twice. Only collapse identical typed destinations from different
        // sources; never discard a distinct explicit identity or action.
        let cross_source =
            if index.is_none() && event.kind != Kind::Progress && !update && event.key.is_none() {
                index = self.entries.iter().position(|entry| {
                    !entry.update
                        && entry.source != event.source
                        && entry.key.is_none()
                        && entry.category == event.category
                        && entry.kind == event.kind
                        && entry.action == event.action
                        && entry.message == event.message
                        && entry.recent(context.now_ms, 2000)
                });
                index.is_some()
            } else {
                false
            };
        let prior = index
            .map(|i| self.entries[i].clone())
            .or_else(|| {
                self.toast
                    .as_ref()
                    .filter(|toast| {
                        toast.entry.matches(&event, update)
                            && toast.entry.recent(context.now_ms, DEDUP_MS)
                    })
                    .map(|toast| toast.entry.clone())
            })
            .or_else(|| {
                self.recent_popups
                    .iter()
                    .find(|entry| entry.matches(&event, update))
                    .cloned()
            });
        let fresh = prior.is_none();
        let update_changed = update
            && prior.as_ref().is_none_or(|entry| {
                entry.message != event.message
                    || entry.kind != event.kind
                    || entry.action != event.action
            });
        let mut entry = if let Some(mut entry) = prior {
            if !cross_source {
                let Some(revision) = entry.revision.checked_add(1) else {
                    return changed;
                };
                entry.revision = revision;
                if !update && event.kind != Kind::Progress {
                    entry.count = entry.count.saturating_add(1).min(9999);
                }
                entry.category = event.category;
                entry.kind = event.kind;
                entry.message = event.message;
                entry.action = event.action;
                entry.at_ms = context.now_ms;
            }
            entry
        } else {
            let Some(next_id) = self.next_id.checked_add(1) else {
                return changed;
            };
            let entry = Entry {
                id: self.next_id,
                revision: 1,
                category: event.category,
                kind: event.kind,
                source: event.source,
                message: event.message,
                count: 1,
                unread: true,
                at_ms: context.now_ms,
                action: event.action,
                key: event.key,
                update,
            };
            self.next_id = next_id;
            entry
        };
        if fresh || update_changed {
            entry.unread = true;
        }
        if let Some(index) = index {
            self.entries[index] = entry.clone();
        } else if retain {
            if self.entries.len() == HISTORY_LIMIT
                && let Some(last) = self.entries.iter().rposition(|entry| !entry.update)
            {
                self.entries.remove(last);
            }
            self.entries.push_front(entry.clone());
        } else if let Some(previous) = self
            .recent_popups
            .iter_mut()
            .find(|prior| prior.id == entry.id)
        {
            *previous = entry.clone();
        } else {
            if self.recent_popups.len() == HISTORY_LIMIT {
                self.recent_popups.pop_back();
            }
            self.recent_popups.push_front(entry.clone());
        }
        if let Some(toast) = &mut self.toast
            && toast.entry.id == entry.id
        {
            toast.entry = entry.clone();
        }
        if (fresh || update_changed)
            && popup
            && !self.open
            && self
                .toast
                .as_ref()
                .is_none_or(|toast| toast.entry.kind != Kind::Error || entry.kind == Kind::Error)
        {
            let displayed = self
                .toast
                .as_ref()
                .is_some_and(|toast| toast.entry.id == entry.id && toast.displayed);
            self.toast = Some(Toast {
                entry,
                created_ms: context.now_ms,
                deadline_ms: context
                    .now_ms
                    .saturating_add(u64::from(self.preferences.seconds) * 1000),
                displayed,
                visible: false,
            });
        }
        true
    }
}
