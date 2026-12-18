//! Immutable legacy ID provenance. The shared grammar is also read by the
//! runtime destination adapter; these CLI checks still validate the full sealed
//! snapshot, sidecars, ordered membership and source hash before activation.
#[path = "../../catalog_destination/mapping.rs"]
mod mapping;
#[cfg(test)]
use super::hex;
use crate::{
    library::{Id, Library},
    profile_manifest::Manifest,
};
use mapping::{BAD, Digest, Group, Mapping, Result, Song, digest};
pub(super) use mapping::{LIMIT, NAME};
use std::collections::{BTreeSet, HashMap, HashSet};

impl Mapping {
    fn validate(
        &self,
        lib: &Library,
        source: Digest,
        deferred: usize,
        origins: &HashMap<Id, String>,
    ) -> Result<()> {
        if self.source != source
            || self.deferred.len() != deferred
            || self.songs.len() != lib.songs().len()
            || self.groups.len() != lib.sets().len()
            || origins.len() != self.songs.len()
        {
            return Err(BAD);
        }
        let order = lib.ordered_ids(None);
        if order.len() != self.songs.len() {
            return Err(BAD);
        }
        let local: HashMap<_, _> = lib.songs().iter().map(|song| (song.id, song)).collect();
        for (id, row) in order.into_iter().zip(&self.songs) {
            if row.native != id
                || local.get(&id).is_none_or(|song| song.digest != row.digest)
                || origins.get(&id) != Some(&row.legacy)
            {
                return Err(BAD);
            }
        }
        for (set, row) in lib.sets().iter().zip(&self.groups) {
            if row.native != set.id || row.members != lib.ordered_ids(Some(set.id)) {
                return Err(BAD);
            }
        }
        Ok(())
    }
}

// Build from the confirmed original document, not inferred numeric IDs or
// filenames. A native ID may differ from both a legacy ID and its row number.
pub(super) fn build(
    source: &str,
    archive: Digest,
    original: &Manifest,
    lib: &Library,
    all: &HashSet<Digest>,
) -> Result<Vec<u8>> {
    let source = digest(source)?;
    if original.tracks.len() != lib.songs().len() || original.groups.len() != lib.sets().len() {
        return Err(BAD);
    }
    let local: HashMap<_, _> = lib.songs().iter().map(|song| (song.digest, song)).collect();
    let mut ids = HashMap::new();
    let mut songs = Vec::new();
    let mut remaining: BTreeSet<_> = all.iter().copied().collect();
    for row in &original.tracks {
        let song = local.get(&row.digest).ok_or(BAD)?;
        if !remaining.remove(&row.digest)
            || ids.insert(row.id.as_str(), song.id).is_some()
            || row.title != song.title
            || row.favorite != song.favorite
            || row.checked != lib.checked(song.id)
            || row.tags != lib.tags(song.id)
        {
            return Err(BAD);
        }
        songs.push(Song {
            legacy: row.id.clone(),
            native: song.id,
            digest: row.digest,
        });
    }
    if lib.ordered_ids(None) != songs.iter().map(|row| row.native).collect::<Vec<_>>() {
        return Err(BAD);
    }
    let mut groups = Vec::new();
    for (row, set) in original.groups.iter().zip(lib.sets()) {
        let members = row
            .members
            .iter()
            .map(|id| ids.get(id.as_str()).copied().ok_or(BAD))
            .collect::<Result<Vec<_>>>()?;
        if row.name != set.title || members != lib.ordered_ids(Some(set.id)) {
            return Err(BAD);
        }
        groups.push(Group {
            legacy: row.id.clone(),
            native: set.id,
            members,
        });
    }
    let map = Mapping {
        source,
        archive,
        songs,
        groups,
        deferred: remaining,
    };
    let bytes = map.encode()?;
    if Mapping::parse(&bytes)? != map {
        return Err(BAD);
    }
    Ok(bytes)
}

pub(super) fn verify(
    bytes: &[u8],
    source: &str,
    deferred: usize,
    lib: &Library,
    origins: &HashMap<Id, String>,
) -> Result<()> {
    Mapping::parse(bytes)?.validate(lib, digest(source)?, deferred, origins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_mapping_rejects_aliases_duplicate_links_and_private_fields() {
        let map = Mapping {
            source: [1; 32],
            archive: [2; 32],
            songs: vec![
                Song {
                    legacy: "a".repeat(32),
                    native: 7,
                    digest: [3; 32],
                },
                Song {
                    legacy: "b".repeat(32),
                    native: 9,
                    digest: [4; 32],
                },
            ],
            groups: vec![
                Group {
                    legacy: "c".repeat(32),
                    native: 5,
                    members: vec![9, 7],
                },
                Group {
                    legacy: "d".repeat(32),
                    native: 6,
                    members: vec![],
                },
            ],
            deferred: BTreeSet::from([[5; 32], [6; 32]]),
        };
        let bytes = map.encode().unwrap();
        assert_eq!(Mapping::parse(&bytes).unwrap(), map);
        let s = String::from_utf8(bytes).unwrap();
        for bad in [
            s.replace("members=9,7", "members=9,9"),
            s.replace("members=9,7", "members=9,8"),
            s.replace(";native=7;", ";native=07;"),
            s.replace(&"b".repeat(32), &"A".repeat(32)),
            s.replace(&hex(&[5; 32]), &hex(&[3; 32])),
            s.replace("tracks=2", "tracks=10001"),
            format!("{s}Source=C:/private/secret.mid\n"),
            s.replace('\n', "\r\n"),
        ] {
            assert!(Mapping::parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
