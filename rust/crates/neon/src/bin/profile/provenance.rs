//! Immutable mapping from legacy IDs to the new native index. Store only
//! validated IDs, hashes and ordered links, not paths, titles, URLs, secrets
//! or the values of unconverted settings. The native manifest binds this
//! mapping to the entire snapshot, including its sidecars.
use super::{hex, revision_check};
use crate::{
    library::{Id, Library},
    profile_manifest::Manifest,
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fmt::Write,
};

pub(super) const NAME: &str = "migration-map.v1";
pub(super) const LIMIT: u64 = 8 * 1024 * 1024;
const BAD: &str = "Карта переноса ID неполна или не соответствует индексу.";
const HEADER: &str = "PIANINO-MIGRATION-MAP-1";
const SCOPE: &str = "scope=indexed-library-and-verified-shortcuts";
type Digest = [u8; 32];
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, PartialEq, Eq)]
struct Song {
    legacy: String,
    native: Id,
    digest: Digest,
}

#[derive(Debug, PartialEq, Eq)]
struct Group {
    legacy: String,
    native: Id,
    members: Vec<Id>,
}

#[derive(Debug, PartialEq, Eq)]
struct Mapping {
    source: Digest,
    archive: Digest,
    songs: Vec<Song>,
    groups: Vec<Group>,
    deferred: BTreeSet<Digest>,
}

fn legacy_id(value: &str) -> Result<String> {
    if value.len() != 32 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    Ok(value.to_owned())
}

fn number<T: std::str::FromStr + ToString>(value: &str) -> Result<T> {
    let n: T = value.parse().map_err(|_| BAD)?;
    if n.to_string() != value {
        return Err(BAD);
    }
    Ok(n)
}

fn native_id(value: &str) -> Result<Id> {
    let id = number(value)?;
    if id == 0 {
        return Err(BAD);
    }
    Ok(id)
}

fn field<'a>(line: Option<&'a str>, prefix: &str) -> Result<&'a str> {
    line.and_then(|s| s.strip_prefix(prefix)).ok_or(BAD)
}

fn digest(value: &str) -> Result<Digest> {
    revision_check::hash(value).map_err(|_| BAD)
}

impl Mapping {
    fn encode(&self) -> Result<Vec<u8>> {
        let mut text = format!(
            "{HEADER}\nsource={}\narchive={}\n{SCOPE}\ntracks={}\ncollections={}\ndeferred={}\n",
            hex(&self.source),
            hex(&self.archive),
            self.songs.len(),
            self.groups.len(),
            self.deferred.len()
        );
        for song in &self.songs {
            writeln!(
                text,
                "song={};native={};sha256={}",
                song.legacy,
                song.native,
                hex(&song.digest)
            )
            .unwrap();
        }
        for group in &self.groups {
            write!(
                text,
                "collection={};native={};members=",
                group.legacy, group.native
            )
            .unwrap();
            if group.members.is_empty() {
                text.push('-');
            } else {
                for (i, id) in group.members.iter().enumerate() {
                    if i != 0 {
                        text.push(',');
                    }
                    write!(text, "{id}").unwrap();
                }
            }
            text.push('\n');
        }
        for hash in &self.deferred {
            writeln!(text, "deferred_sha256={}", hex(hash)).unwrap();
        }
        if text.len() as u64 > LIMIT {
            return Err(BAD);
        }
        Ok(text.into_bytes())
    }

    fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > LIMIT {
            return Err(BAD);
        }
        let mut lines = std::str::from_utf8(bytes).map_err(|_| BAD)?.lines();
        if lines.next() != Some(HEADER) {
            return Err(BAD);
        }
        let source = digest(field(lines.next(), "source=")?)?;
        let archive = digest(field(lines.next(), "archive=")?)?;
        if lines.next() != Some(SCOPE) {
            return Err(BAD);
        }
        let tracks: usize = number(field(lines.next(), "tracks=")?)?;
        let groups: usize = number(field(lines.next(), "collections=")?)?;
        let deferred: usize = number(field(lines.next(), "deferred=")?)?;
        if !(1..=10_000).contains(&tracks)
            || groups > 256
            || deferred > 10_000
            || tracks + deferred > 10_000
        {
            return Err(BAD);
        }
        let mut songs = Vec::with_capacity(tracks);
        let mut old_ids = HashSet::new();
        let mut ids = HashSet::new();
        let mut digests = HashSet::new();
        for _ in 0..tracks {
            let row = field(lines.next(), "song=")?;
            let (legacy, tail) = row.split_once(";native=").ok_or(BAD)?;
            let (native, hash) = tail.split_once(";sha256=").ok_or(BAD)?;
            let legacy = legacy_id(legacy)?;
            let native = native_id(native)?;
            let digest = digest(hash)?;
            if !old_ids.insert(legacy.to_ascii_lowercase())
                || !ids.insert(native)
                || !digests.insert(digest)
            {
                return Err(BAD);
            }
            songs.push(Song {
                legacy,
                native,
                digest,
            });
        }
        let mut collections = Vec::with_capacity(groups);
        old_ids.clear();
        let mut group_ids = HashSet::new();
        let mut links = 0usize;
        for _ in 0..groups {
            let row = field(lines.next(), "collection=")?;
            let (legacy, tail) = row.split_once(";native=").ok_or(BAD)?;
            let (native, list) = tail.split_once(";members=").ok_or(BAD)?;
            let legacy = legacy_id(legacy)?;
            let native = native_id(native)?;
            if !old_ids.insert(legacy.to_ascii_lowercase()) || !group_ids.insert(native) {
                return Err(BAD);
            }
            let mut members = Vec::new();
            let mut seen = HashSet::new();
            if list != "-" {
                for item in list.split(',') {
                    let id = native_id(item)?;
                    links += 1;
                    if links > 100_000 || !ids.contains(&id) || !seen.insert(id) {
                        return Err(BAD);
                    }
                    members.push(id);
                }
            }
            collections.push(Group {
                legacy,
                native,
                members,
            });
        }
        let mut outside = BTreeSet::new();
        for _ in 0..deferred {
            let hash = digest(field(lines.next(), "deferred_sha256=")?)?;
            if digests.contains(&hash) || !outside.insert(hash) {
                return Err(BAD);
            }
        }
        let map = Self {
            source,
            archive,
            songs,
            groups: collections,
            deferred: outside,
        };
        // Enforce one byte-exact representation, including line endings,
        // field order and sorted hashes. No unrecognized or repeated fields.
        if lines.next().is_some() || map.encode()? != bytes {
            return Err(BAD);
        }
        Ok(map)
    }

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
