//! Explicit music-only origin for the existing saved-trash panel. It is not a
//! native profile migration and never falls back from a damaged native seal.
use super::*;
use crate::{catalog_destination::Preserved, library::migration::Snapshot};

pub(crate) const NAME: &str = "music-transfer.receipt";
pub(crate) const MAP: &str = "music-transfer.mapping";
pub(crate) const INITIAL: &str = "music-transfer.initial.pnlib";
pub(crate) const SOURCE: &str = "MusicTransferSource";
pub(crate) const EMBEDDED: &str = "MusicTransferOrigin";
const HEADER: &str = "PIANINO-MUSIC-WORKING-1";
const END: &str = "END-PIANINO-MUSIC-WORKING-1";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Receipt {
    pub package: Digest,
    pub mapping: Digest,
    pub initial: Digest,
    pub tracks: usize,
    pub trash: usize,
}

impl Receipt {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if !(1..=10_000).contains(&self.tracks) || self.trash > 10_000 {
            return Err(BAD.into());
        }
        Ok(format!(
            "{HEADER}\nscope=music-only\nprofile=PianinoStudio/NeonPreview\npackage.sha256={}\nmapping.sha256={}\ninitial.sha256={}\ntracks={}\ntrash={}\n{END}\n",
            hex(&self.package), hex(&self.mapping), hex(&self.initial), self.tracks, self.trash
        ).into_bytes())
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 4096 {
            return Err(BAD.into());
        }
        let mut lines = std::str::from_utf8(bytes).map_err(|_| BAD)?.lines();
        if lines.next() != Some(HEADER)
            || lines.next() != Some("scope=music-only")
            || lines.next() != Some("profile=PianinoStudio/NeonPreview")
        {
            return Err(BAD.into());
        }
        let mut field = |prefix: &str| -> Result<&str, String> {
            lines
                .next()
                .and_then(|line| line.strip_prefix(prefix))
                .ok_or_else(|| BAD.into())
        };
        let package = mapping::digest(field("package.sha256=")?)?;
        let mapping = mapping::digest(field("mapping.sha256=")?)?;
        let initial = mapping::digest(field("initial.sha256=")?)?;
        let tracks = field("tracks=")?.parse().map_err(|_| BAD)?;
        let trash = field("trash=")?.parse().map_err(|_| BAD)?;
        if lines.next() != Some(END) || lines.next().is_some() {
            return Err(BAD.into());
        }
        let value = Self {
            package,
            mapping,
            initial,
            tracks,
            trash,
        };
        if value.encode()? != bytes {
            return Err(BAD.into());
        }
        Ok(value)
    }
}

fn named(path: &Path, name: &str) -> bool {
    path.file_name().is_some_and(|part| part == name)
}

/// Pin the unrelated destination before a v2 initial handoff. Music itself
/// is still absent; a native seal or another music-only origin forbids mixing.
#[allow(dead_code)] // Only the authenticated Full companion creates this origin.
pub(crate) fn new_embedded_parent(music: &Path, proof: &mut ReadSet) -> Result<(), String> {
    let root = music.parent().ok_or(BAD)?;
    if !named(music, "Music")
        || !named(root, "NeonPreview")
        || root
            .parent()
            .is_none_or(|parent| !named(parent, "PianinoStudio"))
    {
        return Err(BAD.into());
    }
    let local = root.parent().and_then(Path::parent).ok_or(BAD)?;
    proof.directory(root).map_err(|_| BAD)?;
    proof.directory(local).map_err(|_| BAD)?;
    for path in [
        root.join("native.manifest"),
        root.join(mapping::NAME),
        local.join("first-start.manifest"),
        local.join("initial-native.manifest"),
        local.join("applied-recovery.manifest"),
        root.join(NAME),
        root.join(MAP),
        root.join(INITIAL),
        root.join(SOURCE),
    ] {
        if proof.optional(&path, 0).map_err(|_| BAD)?.is_some() {
            return Err(BAD.into());
        }
    }
    proof.verify().map_err(|_| BAD)?;
    Ok(())
}

struct Verified {
    receipt: Receipt,
    package: Manifest,
    files: Files,
    mapping: mapping::Mapping,
}

fn verified(music: &Path, proof: &mut ReadSet) -> Result<Option<Verified>, String> {
    if !named(music, "Music") {
        return Ok(None);
    }
    let root = music.parent().ok_or(BAD)?;
    proof.directory(root).map_err(|_| BAD)?;
    let sibling = proof.optional(&root.join(NAME), 4096).map_err(|_| BAD)?;
    let embedded = music.join(EMBEDDED);
    let (origin, bytes) = if let Some(bytes) = sibling {
        // Even an incomplete second location is ambiguous. Do not fall back
        // from one damaged origin to another one that happens to validate.
        if proof.optional(&embedded, 0).map_err(|_| BAD)?.is_some() {
            return Err(BAD.into());
        }
        (root.to_owned(), bytes)
    } else {
        match fs::symlink_metadata(&embedded) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                proof.optional(&embedded, 0).map_err(|_| BAD)?;
                return Ok(None);
            }
            Err(_) => return Err(BAD.into()),
            Ok(_) => proof.directory(&embedded).map_err(|_| BAD)?,
        }
        for name in [MAP, INITIAL, SOURCE] {
            if proof
                .optional(&root.join(name), 0)
                .map_err(|_| BAD)?
                .is_some()
            {
                return Err(BAD.into());
            }
        }
        let names = fs::read_dir(&embedded)
            .map_err(|_| BAD)?
            .map(|entry| entry.map(|value| value.file_name()))
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(|_| BAD)?;
        if names != BTreeSet::from([NAME.into(), MAP.into(), INITIAL.into(), SOURCE.into()]) {
            return Err(BAD.into());
        }
        let bytes = proof.read(&embedded.join(NAME), 4096).map_err(|_| BAD)?;
        (embedded, bytes)
    };
    if !named(root, "NeonPreview")
        || root
            .parent()
            .is_none_or(|parent| !named(parent, "PianinoStudio"))
    {
        return Err(BAD.into());
    }
    let local = root.parent().and_then(Path::parent).ok_or(BAD)?;
    proof.directory(local).map_err(|_| BAD)?;
    proof.directory(music).map_err(|_| BAD)?;
    // One explicit origin only. A new receipt never repairs or bypasses
    // first-start/recovery/native metadata already present in this profile.
    for path in [
        root.join("native.manifest"),
        root.join(mapping::NAME),
        local.join("first-start.manifest"),
        local.join("initial-native.manifest"),
        local.join("applied-recovery.manifest"),
    ] {
        if proof
            .optional(&path, mapping::LIMIT)
            .map_err(|_| BAD)?
            .is_some()
        {
            return Err(BAD.into());
        }
    }
    let receipt = Receipt::parse(&bytes)?;
    let source = origin.join(SOURCE);
    proof.directory(&source).map_err(|_| BAD)?;
    // The working origin promises the complete retained music package, not
    // merely an archive that survived after other source assets disappeared.
    // Keep every observed member in the same ReadSet used by RestorePlan.
    let (package, retained_files) = super::read(&source, Some(receipt.package), proof)?;
    if package.tracks != receipt.tracks || package.trash != receipt.trash {
        return Err(BAD.into());
    }
    let map_bytes = proof
        .read(&origin.join(MAP), mapping::LIMIT)
        .map_err(|_| BAD)?;
    if sha256(&map_bytes) != receipt.mapping {
        return Err(BAD.into());
    }
    let map = mapping::Mapping::parse(&map_bytes)?;
    if map.source != receipt.package
        || map.archive != package.files.get(LIBRARY).ok_or(BAD)?.digest
        || map.songs.len() != receipt.tracks
        || !map.deferred.is_empty()
    {
        return Err(BAD.into());
    }
    let initial_bytes = proof
        .read(&origin.join(INITIAL), 32 * 1024 * 1024)
        .map_err(|_| BAD)?;
    if sha256(&initial_bytes) != receipt.initial {
        return Err(BAD.into());
    }
    let initial = Snapshot::decode(music, &initial_bytes)?;
    if !initial.removed().is_empty()
        || initial.active().len() != map.songs.len()
        || initial.sets().len() != map.groups.len()
        || map.songs.iter().any(|row| {
            initial
                .active()
                .iter()
                .find(|song| song.id == row.native)
                .is_none_or(|song| song.digest != row.digest)
        })
        || map.groups.iter().any(|row| {
            initial
                .sets()
                .iter()
                .find(|set| set.id == row.native)
                .is_none_or(|set| initial.ordered_members(set) != row.members)
        })
    {
        return Err(BAD.into());
    }
    proof.verify().map_err(|_| BAD)?;
    Ok(Some(Verified {
        receipt,
        package,
        files: retained_files,
        mapping: map,
    }))
}

/// Validate the immutable origin even for a library without a saved trash.
/// This does not require the current live library to equal its initial index.
#[allow(dead_code)] // The companion owns creation; Studio opens through it.
pub(crate) fn inspect(music: &Path, proof: &mut ReadSet) -> Result<Receipt, String> {
    Ok(verified(music, proof)?.ok_or(BAD)?.receipt)
}

pub(crate) fn read(music: &Path, proof: &mut ReadSet) -> Result<Option<Preserved>, String> {
    let Some(verified) = verified(music, proof)? else {
        return Ok(None);
    };
    let Verified {
        receipt,
        package,
        files,
        mapping: map,
    } = verified;
    if receipt.trash == 0 {
        return Err("В этой копии нет сохранённой прежней корзины.".into());
    }
    let pin = package.files.get(archive::NAME).ok_or(BAD)?;
    let bytes = files.get(archive::NAME).ok_or(BAD)?;
    if bytes.len() as u64 != pin.bytes || sha256(bytes) != pin.digest {
        return Err(BAD.into());
    }
    let archive = archive::Contents::read(bytes)?;
    if archive.summary.active != receipt.tracks || archive.summary.trash != receipt.trash {
        return Err(BAD.into());
    }
    let active = map
        .songs
        .iter()
        .map(|row| (row.legacy.clone(), row.digest))
        .collect();
    archive.verify_active(&active)?;
    proof.verify().map_err(|_| BAD)?;
    Ok(Some(Preserved {
        archive,
        archive_digest: pin.digest,
        mapping: map,
        writable: true,
    }))
}
