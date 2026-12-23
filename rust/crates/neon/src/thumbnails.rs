//! Thumbnail cache for the UI thread. Only decoded, bounded thumbnails enter this cache.
//! Workers return the original ticket and own the image until complete().
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

pub type Id = u64;
pub type Key = [u8; 32];
pub const EDGE: u16 = 96;
pub const CAPACITY: usize = 96;

/// Active work needs a short completion pump. An idle page sleeps until
/// its next due refresh (at most a minute between watchdog checks).
/// Round up so a sub-millisecond remainder cannot cause a busy loop.
pub fn refresh_delay(active: bool, until_due: Option<std::time::Duration>) -> u32 {
    if active {
        return 25;
    }
    until_due.map_or(0, |delay| {
        delay.as_nanos().div_ceil(1_000_000).clamp(25, 60_000) as u32
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Image {
    width: u16,
    height: u16,
    pixels: Arc<[u32]>,
}

impl Image {
    pub fn new(width: u16, height: u16, pixels: Vec<u32>) -> Option<Self> {
        if !(1..=EDGE).contains(&width)
            || !(1..=EDGE).contains(&height)
            || pixels.len() != usize::from(width) * usize::from(height)
        {
            return None;
        }
        Some(Self {
            width,
            height,
            pixels: Arc::from(pixels),
        })
    }
    pub fn data(&self) -> (u16, u16, &[u32]) {
        (self.width, self.height, &self.pixels)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    pub id: Id,
    pub key: Key,
    serial: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Default)]
pub enum Choice {
    #[default]
    Auto,
    Manual(Key),
    Hidden,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    None,
    Row(Id),
}

#[derive(Default)]
struct Slot {
    automatic: Key,
    requested: Option<Key>,
    pending: Option<Ticket>,
    displayed: Option<Key>,
}

#[derive(Default)]
pub struct Thumbnails {
    visible: BTreeMap<Id, Slot>,
    // A caller may hydrate the persisted choices before the first page.
    choices: BTreeMap<Id, Choice>,
    cache: VecDeque<(Key, Image)>,
    serial: u64,
    changed: BTreeSet<Id>,
}

impl Thumbnails {
    pub fn retain(&mut self, ids: &BTreeSet<Id>) {
        self.visible.retain(|id, _| ids.contains(id));
        self.choices.retain(|id, _| ids.contains(id));
        self.changed.retain(|id| ids.contains(id));
    }

    #[allow(dead_code)]
    pub fn contains(&self, key: Key) -> bool {
        self.find(key).is_some()
    }

    /// A bounded snapshot shares immutable pixel buffers with the page worker.
    /// A result remains usable even if an earlier row evicts its cache entry.
    pub fn snapshot(&self) -> Vec<(Key, Image)> {
        self.cache.iter().cloned().collect()
    }

    // A source is resolved off-thread. Commit it only after matching the page
    // generation and original song digest. The old pixels stay live until then.
    pub fn resolved(
        &mut self,
        id: Id,
        key: Option<Key>,
        manual: bool,
        image: Option<Image>,
    ) -> Change {
        let row = self.visible.entry(id).or_default();
        row.automatic = key.unwrap_or_default();
        let choice = match key {
            None => Choice::Hidden,
            Some(hash) if manual => Choice::Manual(hash),
            Some(_) => Choice::Auto,
        };
        let (change, job) = self.choose(id, choice);
        if let Some(ticket) = job {
            return self.complete(ticket, image);
        }
        if key.is_some() && self.visible[&id].displayed != key {
            let (change, job) = self.retry(id);
            return job.map_or(change, |t| self.complete(t, image));
        }
        change
    }

    pub fn len(&self) -> usize {
        self.cache.len()
    }
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.cache.is_empty()
    }

    fn find(&self, key: Key) -> Option<usize> {
        self.cache.iter().position(|(k, _)| *k == key)
    }
    pub fn get(&self, id: Id) -> Option<&Image> {
        let key = self.visible.get(&id)?.displayed?;
        Some(&self.cache[self.find(key)?].1)
    }

    fn refresh(&mut self, id: Id, retry: bool) -> (Change, Option<Ticket>) {
        let Some(slot) = self.visible.get(&id) else {
            return (Change::None, None);
        };
        let candidate = match self.choices.get(&id).copied().unwrap_or_default() {
            Choice::Auto => Some(slot.automatic),
            Choice::Manual(key) => Some(key),
            Choice::Hidden => None,
        };
        if slot.requested == candidate
            && (!retry || slot.pending.is_some() || slot.displayed == candidate)
        {
            return (Change::None, None);
        }
        let slot = self.visible.get_mut(&id).unwrap();
        slot.requested = candidate;
        slot.pending = None;
        let Some(key) = candidate else {
            return (
                if slot.displayed.take().is_some() {
                    Change::Row(id)
                } else {
                    Change::None
                },
                None,
            );
        };
        if let Some(pos) = self.find(key) {
            let change = if self.get(id) == Some(&self.cache[pos].1) {
                Change::None
            } else {
                Change::Row(id)
            };
            let entry = self.cache.remove(pos).unwrap();
            self.cache.push_back(entry);
            self.visible.get_mut(&id).unwrap().displayed = Some(key);
            return (change, None);
        }
        self.serial = self
            .serial
            .checked_add(1)
            .expect("thumbnail ticket sequence exhausted");
        let ticket = Ticket {
            id,
            key,
            serial: self.serial,
        };
        self.visible.get_mut(&id).unwrap().pending = Some(ticket);
        (Change::None, Some(ticket))
    }

    /// Accept exactly the on-screen slice with stable IDs, never the whole collection.
    /// Rows leaving the page immediately invalidate their tickets, including on return.
    #[allow(dead_code)]
    pub fn page(&mut self, rows: &[(Id, Key)]) -> Vec<Ticket> {
        assert!(rows.len() <= CAPACITY);
        let ids: BTreeSet<_> = rows.iter().map(|r| r.0).collect();
        assert_eq!(ids.len(), rows.len());
        self.visible.retain(|id, _| ids.contains(id));
        self.changed.retain(|id| ids.contains(id));
        let mut work = Vec::new();
        for &(id, key) in rows {
            self.visible.entry(id).or_default().automatic = key;
            let (changed, ticket) = self.refresh(id, false);
            if let Change::Row(row) = changed {
                self.changed.insert(row);
            }
            if let Some(job) = ticket {
                work.push(job);
            }
        }
        work
    }

    /// Synchronous hits from page(). Asynchronous changes come directly from complete().
    #[allow(dead_code)]
    pub fn take_changes(&mut self) -> Vec<Id> {
        std::mem::take(&mut self.changed).into_iter().collect()
    }

    pub fn choose(&mut self, id: Id, choice: Choice) -> (Change, Option<Ticket>) {
        if choice == Choice::Auto {
            self.choices.remove(&id);
        } else {
            self.choices.insert(id, choice);
        }
        self.refresh(id, false)
    }

    pub fn retry(&mut self, id: Id) -> (Change, Option<Ticket>) {
        self.refresh(id, true)
    }

    pub fn pending(&self, ticket: Ticket) -> bool {
        self.visible
            .get(&ticket.id)
            .is_some_and(|s| s.pending == Some(ticket))
    }

    pub fn complete(&mut self, ticket: Ticket, result: Option<Image>) -> Change {
        if !self.pending(ticket) {
            return Change::None;
        }
        let id = ticket.id;
        self.visible.get_mut(&id).unwrap().pending = None;
        let Some(image) = result else {
            return Change::None;
        };
        let change = if self.get(id) == Some(&image) {
            Change::None
        } else {
            Change::Row(id)
        };
        if let Some(pos) = self.find(ticket.key) {
            // Shared source keys must be immutable. Never change someone else's row.
            if self.cache[pos].1 != image {
                return Change::None;
            }
            self.cache.remove(pos);
        }
        // Release this row's old slot first. The remaining rows pin at most 95 entries.
        self.visible.get_mut(&id).unwrap().displayed = Some(ticket.key);
        if self.cache.len() == CAPACITY {
            let pinned: BTreeSet<_> = self.visible.values().filter_map(|s| s.displayed).collect();
            let victim = self
                .cache
                .iter()
                .position(|(k, _)| !pinned.contains(k))
                .unwrap();
            self.cache.remove(victim);
        }
        self.cache.push_back((ticket.key, image));
        change
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retained_and_revisited_rows_reuse_pixels_not_old_choices() {
        let mut cache = Thumbnails::default();
        assert!(cache.is_empty());
        let pixel = Image::new(1, 1, vec![0xff11aacc]).unwrap();
        let key = [5; 32];
        assert_eq!(
            cache.resolved(1, Some(key), true, Some(pixel.clone())),
            Change::Row(1)
        );
        assert_eq!(cache.resolved(1, Some(key), false, None), Change::None);
        assert_eq!(cache.resolved(2, Some(key), false, None), Change::Row(2));
        assert_eq!(cache.len(), 1);
        cache.retain(&BTreeSet::from([2]));
        assert!(cache.get(1).is_none());
        assert_eq!(cache.get(2).unwrap().data(), pixel.data());
        assert!(cache.contains(key));
        assert_eq!(cache.resolved(1, None, false, None), Change::None);
        assert_eq!(cache.resolved(1, Some(key), false, None), Change::Row(1));
        assert_eq!(cache.resolved(2, None, false, None), Change::Row(2));
        assert_eq!(cache.get(1), Some(&pixel));
    }
    #[test]
    fn page_snapshot_keeps_pixels_after_cache_eviction_without_copying() {
        let mut cache = Thumbnails::default();
        let image = Image::new(1, 1, vec![0xff112233]).unwrap();
        cache.resolved(1, Some([1; 32]), true, Some(image.clone()));
        let snapshot = cache.snapshot();
        assert_eq!(snapshot.len(), 1);
        assert!(Arc::ptr_eq(&snapshot[0].1.pixels, &image.pixels));
        for n in 2..=97 {
            cache.retain(&BTreeSet::new());
            cache.resolved(
                n,
                Some([n as u8; 32]),
                true,
                Some(Image::new(1, 1, vec![n as u32]).unwrap()),
            );
        }
        assert_eq!(cache.len(), CAPACITY);
        assert!(!cache.contains([1; 32]));
        cache.retain(&BTreeSet::new());
        assert_eq!(
            cache.resolved(1, Some([1; 32]), true, Some(snapshot[0].1.clone())),
            Change::Row(1)
        );
        assert_eq!(cache.get(1), Some(&image));
        assert_eq!(cache.len(), CAPACITY);
    }
    #[test]
    fn late_results_and_failed_replacement_cannot_repaint_another_row() {
        let mut cache = Thumbnails::default();
        let old = cache.page(&[(7, [1; 32])])[0];
        cache.retain(&BTreeSet::new());
        let key = [2; 32];
        let red = Image::new(1, 1, vec![0xffff0000]).unwrap();
        assert_eq!(
            cache.resolved(7, Some(key), false, Some(red.clone())),
            Change::Row(7)
        );
        assert_eq!(cache.complete(old, Some(red.clone())), Change::None);
        assert!(!cache.contains(old.key));
        assert_eq!(cache.resolved(7, Some([3; 32]), true, None), Change::None);
        assert_eq!(cache.get(7), Some(&red));
        let blue = Image::new(1, 1, vec![0xff0000ff]).unwrap();
        assert_eq!(
            cache.resolved(7, Some([3; 32]), true, Some(blue.clone())),
            Change::Row(7)
        );
        assert_eq!(cache.get(7), Some(&blue));
    }
}

#[cfg(test)]
mod refresh_delay_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn idle_covers_sleep_until_due_without_delaying_active_completion() {
        assert_eq!(refresh_delay(false, None), 0);
        assert_eq!(refresh_delay(true, None), 25);
        assert_eq!(refresh_delay(true, Some(Duration::from_secs(1200))), 25);
        assert_eq!(refresh_delay(false, Some(Duration::ZERO)), 25);
        assert_eq!(
            refresh_delay(false, Some(Duration::from_micros(25_001))),
            26
        );
        assert_eq!(refresh_delay(false, Some(Duration::from_secs(9))), 9000);
        assert_eq!(
            refresh_delay(false, Some(Duration::from_secs(1200))),
            60_000
        );
    }
}
