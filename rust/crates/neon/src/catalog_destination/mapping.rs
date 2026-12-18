//! Canonical migration-map.v1 grammar shared with the profile CLI.
//! Pure bounded decoding only: no paths, current index or migration side effects.
use std::{
    collections::{BTreeSet, HashSet},
    fmt::Write,
};

pub(crate) const NAME: &str = "migration-map.v1";
pub(crate) const LIMIT: u64 = 8 * 1024 * 1024;
pub(crate) const BAD: &str = "Карта переноса ID неполна или не соответствует индексу.";
const HEADER: &str = "PIANINO-MIGRATION-MAP-1";
const SCOPE: &str = "scope=indexed-library-and-verified-shortcuts";
pub(crate) type Digest = [u8; 32];
pub(crate) type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Song {
    pub(crate) legacy: String,
    pub(crate) native: u64,
    pub(crate) digest: Digest,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Group {
    pub(crate) legacy: String,
    pub(crate) native: u64,
    pub(crate) members: Vec<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Mapping {
    pub(crate) source: Digest,
    pub(crate) archive: Digest,
    pub(crate) songs: Vec<Song>,
    pub(crate) groups: Vec<Group>,
    pub(crate) deferred: BTreeSet<Digest>,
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

fn native_id(value: &str) -> Result<u64> {
    let id = number(value)?;
    if id == 0 {
        return Err(BAD);
    }
    Ok(id)
}

fn field<'a>(line: Option<&'a str>, prefix: &str) -> Result<&'a str> {
    line.and_then(|s| s.strip_prefix(prefix)).ok_or(BAD)
}

pub(crate) fn digest(value: &str) -> Result<Digest> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(BAD);
    }
    let mut hash = [0; 32];
    for (i, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).map_err(|_| BAD)?;
    }
    Ok(hash)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Mapping {
    pub(crate) fn encode(&self) -> Result<Vec<u8>> {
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

    pub(crate) fn parse(bytes: &[u8]) -> Result<Self> {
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
}
