//! Private corpus acceptance for the shared production codecs and library.
//! Args: exact extracted playlist directory, verified original-midi directory,
//! and a new private output directory. Stdout is aggregate JSON only.
//! This does not create a native migration seal or activate the pending queue.
#![allow(dead_code)]

#[path = "../../crates/neon/src/legacy_restore/archive.rs"]
mod archive;
#[path = "../../crates/neon/src/library.rs"]
mod library;
#[path = "../../crates/neon/src/bundle/manifest.rs"]
pub(crate) mod manifest;
#[path = "../../crates/neon/src/catalog_destination/mapping.rs"]
pub(crate) mod mapping;
#[path = "../../crates/neon/src/bundle/zip.rs"]
pub(crate) mod zip;
mod bundle {
    pub(crate) use crate::{manifest, zip};
}
mod catalog_destination {
    pub(crate) use crate::mapping;
}

use library::{Library, restore::Entry};
use pianino_midi::{Project, legacy_export, project_file, project_file::sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::Path,
    sync::atomic::AtomicBool,
};

type Result<T> = std::result::Result<T, String>;
type Digest = [u8; 32];
const STOP: AtomicBool = AtomicBool::new(false);
const MIB: usize = 1024 * 1024;

fn require(condition: bool, reason: &str) -> Result<()> {
    condition.then_some(()).ok_or_else(|| reason.into())
}

fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    let metadata = fs::symlink_metadata(path).map_err(|_| "private input unavailable")?;
    require(metadata.is_file(), "input must be an ordinary file")?;
    require(metadata.len() <= max as u64, "input size exceeds budget")?;
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|_| "private input unavailable")?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "private input read failed")?;
    require(bytes.len() <= max, "input changed beyond budget")?;
    Ok(bytes)
}

fn create(path: &Path, bytes: &[u8]) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| "private output already exists or is inaccessible")?
        .write_all(bytes)
        .map_err(|_| "private output write failed".into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn entries(
    index: &manifest::disk::DiskIndex,
    wrappers: &[Vec<u8>],
    selected: &[usize],
) -> Vec<Entry> {
    selected
        .iter()
        .map(|&i| {
            let track = &index.removed[i].track;
            Entry {
                bytes: wrappers[i].clone(),
                title: track.title.clone(),
                favorite: track.favorite,
                checked: track.checked,
                tags: track.tags.clone(),
                identity: None,
            }
        })
        .collect()
}

fn check_restored(
    library: &Library,
    index: &manifest::disk::DiskIndex,
    wrappers: &[Vec<u8>],
    selected: &[usize],
    ids: &[u64],
) -> Result<()> {
    require(
        selected.len() == ids.len(),
        "restored selection count changed",
    )?;
    for (&i, &id) in selected.iter().zip(ids) {
        let row = &index.removed[i].track;
        let song = library
            .songs()
            .iter()
            .find(|song| song.id == id)
            .ok_or("restored row is missing")?;
        require(
            song.title == row.title
                && song.favorite == row.favorite
                && library.checked(id) == row.checked
                && library.tags(id) == row.tags,
            "restored metadata changed",
        )?;
        require(
            read(&song.path, 32 * MIB)? == wrappers[i],
            "restored snapshot bytes changed",
        )?;
    }
    Ok(())
}

fn run(source: &Path, originals: &Path, output: &Path) -> Result<()> {
    let index_bytes = read(&source.join("library.json"), 8 * MIB)?;
    let workspace_bytes = read(&source.join("workspace.json"), 4 * MIB)?;
    let index = manifest::disk::index(&index_bytes)?;
    require(
        index.tracks.len() == 65 && index.removed.len() == 90,
        "this acceptance expects the supplied 65 active and 90 trash records",
    )?;
    let (summary, report) = archive::report(&index, Some(&workspace_bytes))?;
    fs::create_dir(output).map_err(|_| "use a new private output directory")?;
    let roundtrip = output.join("roundtrip");
    fs::create_dir(&roundtrip).map_err(|_| "private roundtrip directory failed")?;
    let mut files = BTreeMap::from([
        ("library.json".into(), index_bytes.clone()),
        ("workspace.json".into(), workspace_bytes.clone()),
        ("report.txt".into(), report),
    ]);
    let mut hashes = String::from("PIANINO-LEGACY-FILES-1\n");
    let mut sources = BTreeMap::<String, Vec<u8>>::new();
    let mut active = BTreeMap::new();
    let mut budget = 128 * MIB;
    for (kind, rows) in [("active", &index.tracks), ("trash", &index.removed)] {
        for row in rows {
            let id = &row.track.id;
            let raw = read(&source.join(format!("{id}.autoplay")), 16 * MIB)?;
            budget = budget
                .checked_sub(raw.len())
                .ok_or("total input budget exceeded")?;
            hashes.push_str(&format!("{kind}={id};sha256={}\n", hex(&sha256(&raw))));
            if kind == "active" {
                active.insert(id.clone(), raw.clone());
            } else {
                files.insert(format!("trash/{id}.autoplay"), raw.clone());
            }
            sources.insert(id.clone(), raw);
        }
    }
    files.insert("files.sha256".into(), hashes.into_bytes());
    require(
        archive::inspect_files(&files)? == summary,
        "archive summary changed",
    )?;
    let packed = zip::write_preservation(&files)?;
    create(&output.join(archive::NAME), &packed)?;
    let disk_archive = read(&output.join(archive::NAME), archive::LIMIT as usize)?;
    require(
        disk_archive == packed,
        "preservation archive disk bytes changed",
    )?;
    let contents = archive::Contents::read(&disk_archive)?;
    require(
        contents.files == files,
        "preservation archive readback changed",
    )?;
    let active_hashes: HashMap<_, _> = active
        .iter()
        .map(|(id, raw)| (id.clone(), sha256(raw)))
        .collect();
    contents.verify_active(&active_hashes)?;
    require(
        archive::validate(&packed)? == summary,
        "production archive validation changed summary",
    )?;

    let mut versions = BTreeMap::<String, usize>::new();
    let mut first_version = BTreeMap::<String, usize>::new();
    let mut duplicate_groups = HashMap::<Digest, Vec<usize>>::new();
    let mut wrappers = Vec::new();
    let mut wrapper_digests = HashSet::new();
    let mut notes = 0;
    let mut events = 0;
    let mut song_bytes = 0;
    let mut original_references = 0;
    let mut originals_found = 0;
    let mut originals_unpaired = 0;
    let mut originals_missing = 0;
    let mut original_hashes = HashSet::new();
    for (i, row) in index.removed.iter().enumerate() {
        let raw = &sources[&row.track.id];
        let project = Project::open(raw)?;
        let sheet = project.sheet().ok_or("trash record has no legacy score")?;
        require(!project.song().notes.is_empty(), "trash record is empty")?;
        require(
            project.bytes() == raw && legacy_export::encode(&project)? == *raw,
            "legacy source export changed bytes",
        )?;
        let version = sheet.version.to_string();
        *versions.entry(version.clone()).or_default() += 1;
        first_version.entry(version).or_insert(i);
        duplicate_groups.entry(sha256(raw)).or_default().push(i);
        notes += project.song().notes.len();
        events += sheet.events.len();
        song_bytes += raw.len();
        // Match the production Snapshot::wrapped source label: distinct old
        // IDs remain distinct even when their original score bytes are equal.
        let wrapped = project_file::encode_layers(
            &project,
            [None, None],
            0,
            &format!("{}.autoplay", row.track.id),
        )?;
        require(
            wrapper_digests.insert(sha256(&wrapped)),
            "distinct trash IDs collapsed",
        )?;
        let path = roundtrip.join(format!("{i:03}.pianino"));
        create(&path, &wrapped)?;
        let loaded = project_file::load(&path)?;
        require(
            loaded.project.bytes() == raw
                && loaded.project.sheet() == project.sheet()
                && loaded.project.song() == project.song()
                && legacy_export::encode(&loaded.project)? == *raw,
            "project save/readback changed source or score semantics",
        )?;
        if let Some(hash) = row.track.original_hash() {
            original_references += 1;
            let path = originals.join(format!("{}.mid", hex(&hash)));
            if path.exists() {
                let bytes = read(&path, 16 * MIB)?;
                require(sha256(&bytes) == hash, "original attachment hash mismatch")?;
                require(
                    sheet.workspace.as_ref().is_some_and(|workspace| {
                        workspace
                            .original_midi_sha256
                            .eq_ignore_ascii_case(&hex(&hash))
                    }),
                    "original attachment workspace link mismatch",
                )?;
                pianino_midi::validate_source_smf(&bytes).map_err(|_| "invalid source SMF")?;
                originals_found += 1;
                originals_unpaired += usize::from(pianino_midi::parse(&bytes).is_err());
                original_hashes.insert(hash);
            } else {
                originals_missing += 1;
            }
        }
        wrappers.push(wrapped);
    }
    let mut selection: BTreeSet<usize> = first_version.values().copied().collect();
    for group in duplicate_groups.values().filter(|group| group.len() > 1) {
        selection.extend(group);
    }
    for id in contents.links.queue.iter().chain(&contents.links.at_end) {
        if let Some(i) = index.removed.iter().position(|row| &row.track.id == id) {
            selection.insert(i);
        }
    }
    let selected: Vec<usize> = selection.into_iter().collect();
    require(
        !selected.is_empty() && selected.len() < 90,
        "selection is not selective",
    )?;
    let all: Vec<usize> = (0..90).collect();
    let native_path = output.join("Native");
    let mut native = Library::open(native_path.clone())?;
    require(
        !native_path.exists(),
        "opening an empty profile wrote files",
    )?;
    let cancelled_path = output.join("Cancelled");
    let mut cancelled = Library::open(cancelled_path.clone())?;
    require(
        cancelled
            .restore_snapshots(
                &entries(&index, &wrappers, &selected),
                &AtomicBool::new(true),
            )
            .is_err()
            && !cancelled_path.exists(),
        "cancelled restore published files",
    )?;
    let first = native.restore_snapshots(&entries(&index, &wrappers, &selected), &STOP)?;
    require(
        first.added == selected.len() && first.existing == 0,
        "selective restore count",
    )?;
    drop(native);
    let mut native = Library::open(native_path.clone())?;
    check_restored(&native, &index, &wrappers, &selected, &first.ids)?;
    let again = native.restore_snapshots(&entries(&index, &wrappers, &selected), &STOP)?;
    require(
        again.added == 0 && again.existing == selected.len() && again.ids == first.ids,
        "selective retry duplicated rows or changed identity",
    )?;
    let full = native.restore_snapshots(&entries(&index, &wrappers, &all), &STOP)?;
    require(
        full.added == 90 - selected.len() && full.existing == selected.len(),
        "complete restore count changed",
    )?;
    drop(native);
    let mut native = Library::open(native_path.clone())?;
    check_restored(&native, &index, &wrappers, &all, &full.ids)?;
    require(
        native.songs().len() == 90,
        "full restore lost or added rows",
    )?;
    let id = full.ids[0];
    native.rename(id, "Private acceptance edit")?;
    native.favorite(&[id], !index.removed[0].track.favorite)?;
    native.verify(&[id], !index.removed[0].track.checked)?;
    native.edit_tags(&[id], "acceptance", library::TagEdit::Replace)?;
    drop(native);
    let mut native = Library::open(native_path.clone())?;
    let repeated = native.restore_snapshots(&entries(&index, &wrappers, &all), &STOP)?;
    require(
        repeated.added == 0 && repeated.existing == 90 && repeated.ids == full.ids,
        "full retry duplicated rows or changed identity",
    )?;
    let edited = native
        .songs()
        .iter()
        .find(|song| song.id == id)
        .ok_or("edited row missing")?;
    require(
        edited.title == "Private acceptance edit"
            && edited.favorite != index.removed[0].track.favorite
            && native.checked(id) != index.removed[0].track.checked
            && native.tags(id) == ["acceptance"],
        "retry overwrote later user edits",
    )?;
    native.remove(&[id])?;
    drop(native);
    let mut native = Library::open(native_path.clone())?;
    require(native.songs().len() == 89, "removal count changed")?;
    let restored = native.restore_snapshots(&entries(&index, &wrappers, &[0]), &STOP)?;
    require(
        restored.added == 1 && restored.ids == [id],
        "removal restore changed identity",
    )?;
    drop(native);
    let native = Library::open(native_path.clone())?;
    require(native.songs().len() == 90, "final restart count changed")?;
    let snapshots = fs::read_dir(&native_path)
        .map_err(|_| "native snapshot directory unreadable")?
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "pianino")
        })
        .count();
    require(snapshots == 90, "retry created duplicate snapshot files")?;
    require(
        !native_path.join("queue.pnq").exists(),
        "pending queue became active",
    )?;

    // Exercise the production layout reconstruction codec directly. The full
    // sealed-profile CLI is separately required and is not claimed by this run.
    let recovered = archive::recovery_files(&packed, active.clone())?;
    let export = output.join("Recovered");
    fs::create_dir(&export).map_err(|_| "private export directory failed")?;
    for (name, raw) in &recovered {
        create(&export.join(name), raw)?;
    }
    require(
        read(&export.join("library.json"), 8 * MIB)? == index_bytes
            && read(&export.join("workspace.json"), 4 * MIB)? == workspace_bytes,
        "back export changed exact legacy metadata",
    )?;
    for (id, raw) in &sources {
        require(
            read(&export.join(format!("{id}.autoplay")), 16 * MIB)? == *raw,
            "back export changed a score",
        )?;
        require(
            read(&source.join(format!("{id}.autoplay")), 16 * MIB)? == *raw,
            "source score changed during acceptance",
        )?;
    }
    require(
        read(&source.join("library.json"), 8 * MIB)? == index_bytes
            && read(&source.join("workspace.json"), 4 * MIB)? == workspace_bytes,
        "source metadata changed during acceptance",
    )?;

    let first_trash = format!("trash/{}.autoplay", index.removed[0].track.id);
    let mut missing = files.clone();
    missing.remove(&first_trash);
    require(
        archive::inspect_files(&missing).is_err(),
        "missing trash entry accepted",
    )?;
    let mut changed = files.clone();
    changed.get_mut(&first_trash).unwrap()[0] ^= 1;
    require(
        archive::inspect_files(&changed).is_err(),
        "changed trash entry accepted",
    )?;
    let active_id = index.tracks[0].track.id.clone();
    active.get_mut(&active_id).unwrap()[0] ^= 1;
    require(
        archive::recovery_files(&packed, active).is_err(),
        "changed active score accepted during back export",
    )?;

    println!(
        concat!(
            "{{\"scope\":\"production-codecs-and-library-backend\",",
            "\"active\":65,\"trash\":90,\"versions\":{:?},",
            "\"trash_source_bytes\":{},\"prepared_notes\":{},\"channel_events\":{},",
            "\"source_unique_digests\":{},\"duplicate_groups\":{},",
            "\"preserved_entries\":{},\"preservation_bytes\":{},",
            "\"preservation_sha256\":\"{}\",\"preservation_exact_readback\":true,",
            "\"project_roundtrips\":90,\"legacy_export_exact\":90,",
            "\"selective_restored\":{},\"selective_repeat_added\":0,",
            "\"full_restored\":90,\"full_repeat_added\":0,\"native_snapshots\":90,",
            "\"distinct_old_ids_preserved\":true,\"metadata_equal_before_edits\":90,",
            "\"later_user_edits_preserved\":true,\"removed_identity_reused\":true,",
            "\"back_export_scores_exact\":155,\"back_export_metadata_exact\":2,",
            "\"pending_queue\":{},\"pending_unavailable\":{},\"active_queue_created\":false,",
            "\"original_references\":{},\"originals_found\":{},\"originals_unique\":{},",
            "\"originals_unpaired\":{},\"originals_missing\":{},",
            "\"cancellation_without_writes\":true,\"integrity_negative_controls\":3,",
            "\"source_unchanged\":true,\"native_sealed_migration_claimed\":false,",
            "\"physical_playback_claimed\":false}}"
        ),
        versions,
        song_bytes,
        notes,
        events,
        duplicate_groups.len(),
        duplicate_groups
            .values()
            .filter(|group| group.len() > 1)
            .count(),
        files.len(),
        packed.len(),
        hex(&sha256(&packed)),
        selected.len(),
        summary.queue,
        summary.unavailable,
        original_references,
        originals_found,
        original_hashes.len(),
        originals_unpaired,
        originals_missing,
    );
    Ok(())
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        eprintln!("expected playlist directory, original-midi directory, new private output");
        std::process::exit(2);
    }
    if let Err(error) = run(
        Path::new(&args[0]),
        Path::new(&args[1]),
        Path::new(&args[2]),
    ) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
