//! Read-only projection of a caller-verified index snapshot.
//! The CLI supplies the exact captured bytes; never open a referenced song.
use super::*;

pub(crate) struct Snapshot {
    index: Index,
}

impl Snapshot {
    pub(crate) fn decode(dir: &Path, bytes: &[u8]) -> Result<Self, &'static str> {
        if !(56..=MAX_BYTES).contains(&bytes.len())
            || digest(bytes) != sha256(&bytes[..bytes.len() - 32])
        {
            return Err(BAD);
        }
        let index = Index::decode(&bytes[..bytes.len() - 32], dir).ok_or(BAD)?;
        Ok(Self { index })
    }

    pub(crate) fn active(&self) -> &[Song] {
        &self.index.songs
    }

    pub(crate) fn removed(&self) -> &[Song] {
        &self.index.removed
    }

    pub(crate) fn sets(&self) -> &[Set] {
        &self.index.sets
    }

    pub(crate) fn same_details(&self, song: &Song, incoming: &Incoming) -> bool {
        let details = self.index.details.get(&song.id);
        song.title == incoming.title
            && song.favorite == incoming.favorite
            && details.is_some_and(|d| d.checked) == incoming.checked
            && details.map_or(&[][..], |d| d.tags.as_slice()) == incoming.tags
    }

    pub(crate) fn ordered_members(&self, set: &Set) -> Vec<Id> {
        let live: HashSet<_> = self.index.songs.iter().map(|s| s.id).collect();
        if let Some(order) = self.index.orders.get(&set.id) {
            order
                .iter()
                .copied()
                .filter(|id| live.contains(id) && set.members.contains(id))
                .collect()
        } else {
            set.members
                .iter()
                .copied()
                .filter(|id| live.contains(id))
                .collect()
        }
    }
}
