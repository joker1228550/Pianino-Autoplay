//! Read a closed legacy library, build a portable candidate using the
//! existing checked manifest and ZIP codecs, never activate or follow Source.
#[path = "metadata.rs"]
mod metadata;
#[path = "music_transfer.rs"]
mod music_export;
use super::{Budget, Plan, hex, probe};
use crate::{Roots, State, profile_manifest as manifest, profile_zip as zip, state};
use manifest::{Manifest, disk};
use pianino_midi::{Project, project_file::sha256};
use pianino_neon::migration_diagnostics::{Component, Index, Record, Report, Source};
use std::{
    collections::{BTreeMap, HashSet, btree_map::Entry},
    path::Path,
};

type Read<T> = Result<T, &'static str>;
type Files = BTreeMap<String, Vec<u8>>;

pub(super) fn stage_initial_music(
    root: &Path,
    archive: &[u8],
) -> Result<std::path::PathBuf, String> {
    music_export::stage_embedded(root, archive)
}

#[cfg(test)]
pub(super) use music_export::tests::Fixture as MusicFixture;

pub(super) fn music_command(args: &[std::ffi::OsString]) -> Option<Result<(), String>> {
    music_export::command(args)
}

fn required(path: &Path, budget: &mut Budget) -> Read<Vec<u8>> {
    budget.read(&probe(path.to_owned(), "legacy-library-attachment"))
}

fn track(
    roots: &Roots,
    row: &mut disk::DiskTrack,
    files: &mut Files,
    budget: &mut Budget,
    seen: &mut HashSet<[u8; 32]>,
    evidence: &mut metadata::Evidence,
    record: &mut Record,
) -> Read<()> {
    let filename = format!("{}.autoplay", row.track.id);
    let data = required(&roots.playlist.join(&filename), budget)?;
    let project = Project::open(&data).map_err(|_| "Документ библиотеки повреждён.")?;
    if project.sheet().is_none() || project.bytes() != data || project.song().notes.is_empty() {
        return Err("Документ библиотеки не является исходной партией.");
    }
    let digest = sha256(&data);
    if !seen.insert(digest) {
        record.problems.push((
            Component::Identity,
            "Разные ID имеют одинаковые байты; необходимо отдельное решение о слиянии.".into(),
        ));
    }
    row.track.digest = digest;
    row.track.notes = project.song().notes.len();
    row.track.duration_ms = project.song().duration_us as f64 / 1000.;
    record.source = Some(Source {
        bytes: data.len(),
        sha256: hex(&digest),
        notes: row.track.notes,
    });
    // Original MIDI and metadata are independent dependencies. Inventory both
    // even when one is absent. Nothing from this in-memory candidate is
    // published unless every selected record is complete.
    if let Err(reason) = original(roots, row, &project, files, budget) {
        record.problems.push((Component::Original, reason.into()));
    }
    files.insert(format!("songs/{filename}"), data);
    if let Err(reason) = metadata::apply(roots, row, files, budget, evidence) {
        record.problems.push((Component::Metadata, reason.into()));
    }
    Ok(())
}

fn original(
    roots: &Roots,
    row: &mut disk::DiskTrack,
    project: &Project,
    files: &mut Files,
    budget: &mut Budget,
) -> Read<()> {
    if let Some(hash) = row.track.original_hash() {
        let reference = project
            .sheet()
            .and_then(|s| s.workspace.as_ref())
            .map(|w| w.original_midi_sha256.as_str());
        let key = format!("originals/{}.mid", hex(&hash));
        if reference.is_none_or(|s| !s.eq_ignore_ascii_case(&hex(&hash))) {
            return Err("Оригинал MIDI не соответствует документу библиотеки.");
        }
        if let Entry::Vacant(slot) = files.entry(key) {
            let data = required(
                &roots
                    .settings
                    .join("workspace/original-midi")
                    .join(format!("{}.mid", hex(&hash))),
                budget,
            )?;
            // This is an exact archival attachment, not the playable score.
            // Keep its SMF structure strict without requiring paired notes.
            if sha256(&data) != hash || pianino_midi::validate_source_smf(&data).is_err() {
                return Err("Оригинал MIDI не прошёл проверку.");
            }
            slot.insert(data);
        }
        row.track.original = Some(hash);
    }
    Ok(())
}

// Native library limits are intentionally checked before offering a ZIP.
// The importer deduplicates tags/group titles; never silently collapse them.
fn compatible(m: &Manifest) -> Read<()> {
    let mut names = HashSet::new();
    for group in &m.groups {
        if group.name != group.name.trim()
            || group.name.chars().count() > 64
            || !names.insert(group.name.to_lowercase())
        {
            return Err("Название подборки требует согласования.");
        }
    }
    for track in &m.tracks {
        let mut tags = HashSet::new();
        if track.tags.len() > 16
            || track.tags.iter().any(|tag| {
                tag != tag.trim()
                    || tag.contains(',')
                    || tag.chars().count() > 32
                    || !tags.insert(tag.to_lowercase())
            })
        {
            return Err("Теги превышают возможности текущего индекса Rust.");
        }
    }
    Ok(())
}

struct Archive {
    bytes: Vec<u8>,
    tracks: usize,
    sets: usize,
    covers: usize,
    originals: usize,
    trash: usize,
    evidence: metadata::Evidence,
    manifest: Manifest,
}

fn archive_report(
    roots: &Roots,
    index: &[u8],
    workspace: Option<&[u8]>,
    budget: &mut Budget,
    report: &mut Report,
) -> Read<Archive> {
    let mut index = disk::index(index)?;
    let groups = match workspace.map(disk::groups).transpose() {
        Ok(groups) => groups.unwrap_or_default(),
        Err(reason) => {
            report.notes.push(format!("Рабочая область: {reason}"));
            Vec::new()
        }
    };
    let mut files = Files::new();
    let mut seen = HashSet::new();
    let mut evidence = metadata::Evidence::default();
    for row in &mut index.tracks {
        let mut record = Record {
            id: row.track.id.clone(),
            source: None,
            problems: Vec::new(),
        };
        if let Err(reason) = track(
            roots,
            row,
            &mut files,
            budget,
            &mut seen,
            &mut evidence,
            &mut record,
        ) {
            record.problems.push((Component::Document, reason.into()));
        }
        report.records.push(record);
    }
    if report.blocked() {
        return Err("Не все активные записи и необходимые вложения прошли проверку.");
    }
    let m = Manifest {
        tracks: index.tracks.into_iter().map(|row| row.track).collect(),
        groups,
    };
    compatible(&m)?;
    let tracks = m.tracks.len();
    let sets = m.groups.len();
    let covers = m.tracks.iter().filter(|t| t.cover.is_some()).count();
    let originals = files.keys().filter(|s| s.starts_with("originals/")).count();
    let data = manifest::encode(&m).map_err(|_| "Индекс или связи подборок не поддерживаются.")?;
    // Reuse the proven portable reader and deterministic writer.
    let parsed =
        manifest::parse(&data).map_err(|_| "Не удалось перечитать описание библиотеки.")?;
    if manifest::encode(&parsed).ok().as_ref() != Some(&data) {
        return Err("Описание библиотеки изменилось после перечитывания.");
    }
    files.insert("library.json".into(), data);
    let bytes = zip::write(&files).map_err(|_| "Не удалось собрать ZIP библиотеки.")?;
    if zip::read(&bytes).ok().as_ref() != Some(&files) {
        return Err("ZIP библиотеки не прошёл повторное чтение.");
    }
    Ok(Archive {
        bytes,
        tracks,
        sets,
        covers,
        originals,
        trash: index.trash,
        evidence,
        manifest: m,
    })
}

fn diagnostics(plan: &mut Plan, report: &Report) {
    plan.add(report.summary());
    if report.blocked() {
        plan.blocked = true;
    }
    match report.encode() {
        Ok(text) => {
            for line in text.lines() {
                plan.add(line.into());
            }
        }
        Err(reason) => plan.block(reason.into()),
    }
}

#[cfg(test)]
fn archive(
    roots: &Roots,
    index: &[u8],
    workspace: Option<&[u8]>,
    budget: &mut Budget,
) -> Read<Archive> {
    archive_report(
        roots,
        index,
        workspace,
        budget,
        &mut Report::new(Index::Ready),
    )
}

pub(super) fn prepare(
    roots: &Roots,
    index: Option<&[u8]>,
    workspace: Option<&[u8]>,
    plan: &mut Plan,
    budget: &mut Budget,
) -> Option<Manifest> {
    let mut report = Report::new(Index::Ready);
    if (index.is_none() && state(&roots.playlist.join("library.json.bak")) != State::Missing)
        || (workspace.is_none()
            && state(&roots.playlist.join("workspace.json.bak")) != State::Missing)
    {
        report.index = Index::Unselected;
        report
            .notes
            .push("Библиотека: резервный индекс требует явного решения.".into());
        diagnostics(plan, &report);
        return None;
    }
    let Some(index) = index else {
        report.index = if state(&roots.playlist.join("library.json")) == State::Missing {
            Index::Missing
        } else {
            Index::Unselected
        };
        if workspace.is_some() {
            report
                .notes
                .push("Библиотека: подборки без выбранного индекса.".into());
        }
        diagnostics(plan, &report);
        return None;
    };
    let selected = match disk::index(index) {
        Ok(selected) => selected,
        Err(reason) => {
            report.index = Index::Invalid;
            report.notes.push(reason.into());
            diagnostics(plan, &report);
            return None;
        }
    };
    // The established bundle format requires at least one composition.
    // A genuinely empty library needs no archive; empty named collections
    // cannot be represented on their own and must not disappear silently.
    if selected.tracks.is_empty() {
        match workspace.map(disk::groups).transpose() {
            Ok(None) => plan.add(format!(
                "Библиотека пуста; trash_deferred={}",
                selected.trash
            )),
            Ok(Some(groups)) if groups.is_empty() => {
                plan.add(format!(
                    "Библиотека пуста; trash_deferred={}",
                    selected.trash
                ));
            }
            _ => {
                report
                    .notes
                    .push("Пустая библиотека с подборками требует отдельного переноса.".into());
            }
        }
        diagnostics(plan, &report);
        return None;
    }
    let result = match archive_report(roots, index, workspace, budget, &mut report) {
        Ok(Archive {
            bytes,
            tracks,
            sets,
            covers,
            originals,
            trash,
            evidence,
            manifest,
        }) => {
            plan.add(format!(
                "Библиотека ZIP: tracks={tracks}; collections={sets}; covers={covers}; originals={originals}; trash_deferred={trash}; bytes={}; SHA-256={}",
                bytes.len(), hex(&sha256(&bytes))
            ));
            plan.add(format!(
                "Сведения: fallback={}; automatic={}; SHA-256={}",
                evidence.fallback,
                evidence.automatic,
                hex(&evidence.digest())
            ));
            for notice in evidence.notices() {
                plan.add(notice);
            }
            if let Some(payload) = &mut plan.payload {
                payload.library = Some(bytes);
            }
            Some(manifest)
        }
        Err(reason) => {
            plan.block(format!("Библиотека: {reason}"));
            if !report.blocked() {
                report.notes.push(reason.into());
            }
            None
        }
    };
    diagnostics(plan, &report);
    result
}

#[cfg(test)]
#[path = "legacy_library_diagnostics_tests.rs"]
mod diagnostics_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Overrides;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const A: &str = "00000000000000000000000000000001";
    const B: &str = "00000000000000000000000000000002";
    const C: &str = "00000000000000000000000000000003";
    const D: &str = "00000000000000000000000000000004";
    const SONG: &[u8] = include_bytes!("../../../../../fixtures/t08-tail.autoplay");
    const OTHER: &[u8] = include_bytes!("../../../../../fixtures/t05-streams.autoplay");
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2,
        0, 0, 0, 144, 119, 83, 222, 0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, 152, 107, 240, 12,
        0, 3, 33, 1, 180, 144, 122, 174, 97, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "pn-disk-library-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            fs::create_dir_all(dir.join("App/UserData/playlist")).unwrap();
            fs::create_dir_all(dir.join("App/UserData/workspace/metadata/covers")).unwrap();
            fs::create_dir(dir.join("Local")).unwrap();
            Self(dir)
        }
        fn roots(&self) -> Roots {
            Roots::new(
                self.0.join("App"),
                self.0.join("Local"),
                Overrides::default(),
            )
            .unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn index(cover: bool) -> String {
        format!(
            r#"{{"Version":1,"LegacyImported":true,"Repeat":"None","Shuffle":false,
            "Entries":[
            {{"Id":"{A}","FileName":"{A}.autoplay","Title":"Первый","ContentHash":"{}","Tags":["тема"],"IsFavourite":true,"HasCover":{cover},"Source":"C:/Music/private-path.mid"}},
            {{"Id":"{B}","FileName":"{B}.autoplay","Title":"Второй","ContentHash":"{}"}}],
            "Trash":[]}}"#,
            hex(&sha256(SONG)),
            hex(&sha256(OTHER))
        )
    }

    fn workspace() -> String {
        format!(
            r#"{{"Version":1,"Collections":[{{"Id":"{C}","Name":"Сцена","EntryIds":["{B}","{A}"]}},{{"Id":"{D}","Name":"Пауза","EntryIds":[]}}],"Queue":["{A}"]}}"#
        )
    }

    #[test]
    fn archived_unpaired_source_original_is_preserved_but_not_played() {
        let original = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk\0\0\0\x08\0\x80\x3c\0\0\xff\x2f\0";
        assert!(pianino_midi::validate_source_smf(original).is_ok());
        assert!(pianino_midi::parse(original).is_err());
        for (midi, valid) in [
            (original.as_slice(), true),
            (&original[..original.len() - 1], false),
            (&b"MThd broken"[..], false),
        ] {
            let fixture = Fixture::new();
            let roots = fixture.roots();
            let hash = hex(&sha256(midi));
            let song = std::str::from_utf8(OTHER).unwrap().replace(
                "\"SourceDurationMs\"",
                &format!("\"OriginalMidiSha256\":\"{hash}\",\"SourceDurationMs\""),
            );
            fs::write(roots.playlist.join(format!("{A}.autoplay")), &song).unwrap();
            let originals = roots.settings.join("workspace/original-midi");
            fs::create_dir_all(&originals).unwrap();
            fs::write(originals.join(format!("{hash}.mid")), midi).unwrap();
            // Recompute both the declared hash and the workspace reference for
            // malformed cases, so only the real SMF decoder can refuse them.
            let index = format!(
                r#"{{"Version":1,"LegacyImported":true,"Repeat":"None","Shuffle":false,"Entries":[{{"Id":"{A}","FileName":"{A}.autoplay","Title":"Архивный источник","ContentHash":"{hash}","OriginalMidiSha256":"{hash}"}}],"Trash":[]}}"#
            );
            let candidate = archive(
                &roots,
                index.as_bytes(),
                None,
                &mut Budget(128 * 1024 * 1024),
            );
            if valid {
                let candidate = candidate.unwrap();
                assert_eq!((candidate.tracks, candidate.originals), (1, 1));
                let files = zip::read(&candidate.bytes).unwrap();
                assert_eq!(files[&format!("songs/{A}.autoplay")], song.as_bytes());
                assert_eq!(files[&format!("originals/{hash}.mid")], midi);
                let manifest = manifest::parse(&files["library.json"]).unwrap();
                assert_eq!(manifest.tracks[0].original, Some(sha256(midi)));
            } else {
                assert!(candidate.is_err());
            }
            assert_eq!(
                fs::read(originals.join(format!("{hash}.mid"))).unwrap(),
                midi
            );
        }
    }

    #[test]
    fn disk_order_attachments_and_empty_groups_round_trip_without_source_paths() {
        let fixture = Fixture::new();
        let roots = fixture.roots();
        fs::write(roots.playlist.join(format!("{A}.autoplay")), SONG).unwrap();
        fs::write(roots.playlist.join(format!("{B}.autoplay")), OTHER).unwrap();
        let identity = format!("entry:{A}");
        let key = hex(&sha256(identity.as_bytes()));
        let name = format!("user-{key}-{}.image", &hex(&sha256(PNG))[..16]);
        let metadata = roots.settings.join("workspace/metadata");
        fs::write(metadata.join("covers").join(&name), PNG).unwrap();
        fs::write(metadata.join(format!("{key}.json")), format!(
            r#"{{"Version":1,"Identity":"{identity}","Revision":1,"UserTitle":"Первый","UserCoverFile":"{name}","CoverHidden":false}}"#
        )).unwrap();
        let run = || {
            archive(
                &roots,
                index(true).as_bytes(),
                Some(workspace().as_bytes()),
                &mut Budget(128 * 1024 * 1024),
            )
            .unwrap()
        };
        let a = run();
        assert_eq!(
            (a.tracks, a.sets, a.covers, a.originals, a.trash),
            (2, 2, 1, 0, 0)
        );
        assert_eq!(run().bytes, a.bytes);
        let files = zip::read(&a.bytes).unwrap();
        assert_eq!(files[&format!("songs/{A}.autoplay")], SONG);
        assert_eq!(files[&format!("songs/{B}.autoplay")], OTHER);
        assert_eq!(files[&format!("covers/{A}.image")], PNG);
        let parsed = manifest::parse(&files["library.json"]).unwrap();
        assert_eq!(parsed.tracks[0].id, A);
        assert_eq!(parsed.tracks[1].id, B);
        assert!(parsed.tracks[0].favorite);
        assert_eq!(parsed.tracks[0].tags, ["тема"]);
        assert_eq!(parsed.groups[0].members, [B, A]);
        assert!(parsed.groups[1].members.is_empty());
        let text = std::str::from_utf8(&files["library.json"]).unwrap();
        assert!(!text.contains("private-path"));
        assert!(!text.contains("Queue"));
        // A changed attachment can never silently produce a successful plan.
        fs::write(metadata.join("covers").join(name), b"bad").unwrap();
        assert!(
            archive(
                &roots,
                index(true).as_bytes(),
                Some(workspace().as_bytes()),
                &mut Budget(128 * 1024 * 1024)
            )
            .is_err()
        );
    }

    #[test]
    fn fallback_automatic_cover_is_scoped_and_stable_record_wins() {
        let fixture = Fixture::new();
        let roots = fixture.roots();
        fs::write(roots.playlist.join(format!("{A}.autoplay")), SONG).unwrap();
        fs::write(roots.playlist.join(format!("{B}.autoplay")), OTHER).unwrap();
        let old = "file:C:/MUSIC/PRIVATE-PATH.MID";
        let key = hex(&sha256(old.as_bytes()));
        let name = format!("auto-{key}-{}.image", &hex(&sha256(PNG))[..16]);
        let root = roots.settings.join("workspace/metadata");
        let cache = roots
            .app
            .join("Cache/profiles")
            .join(metadata::cache_scope(&roots).unwrap())
            .join("covers");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join(&name), PNG).unwrap();
        let record = root.join(format!("{key}.json"));
        let old_json = format!(
            r#"{{"Version":1,"Identity":"{old}","Revision":1,"KnownTitle":"Прежнее","AutoCoverFile":"{name}"}}"#
        );
        fs::write(&record, &old_json).unwrap();
        let run = || {
            archive(
                &roots,
                index(true).as_bytes(),
                Some(workspace().as_bytes()),
                &mut Budget(128 * 1024 * 1024),
            )
        };
        let result = run().unwrap();
        assert_eq!(
            (result.evidence.fallback, result.evidence.automatic),
            (1, 1)
        );
        assert_eq!(
            zip::read(&result.bytes).unwrap()[&format!("covers/{A}.image")],
            PNG
        );
        // Even a semantically irrelevant metadata change changes the proof.
        fs::write(&record, format!("{old_json} ")).unwrap();
        let changed = run().unwrap();
        assert_eq!(changed.bytes, result.bytes);
        assert_ne!(changed.evidence.digest(), result.evidence.digest());
        // A different profile's cache cannot satisfy the selected cache.
        // Missing automatic images are optional and are explicitly reported.
        let wrong = roots.app.join("Cache/profiles/wrong/covers");
        fs::create_dir_all(&wrong).unwrap();
        fs::rename(cache.join(&name), wrong.join(&name)).unwrap();
        let missing = run().unwrap();
        assert_eq!((missing.covers, missing.evidence.automatic), (0, 0));
        assert_eq!(missing.evidence.missing_automatic.len(), 1);
        assert_ne!(missing.evidence.digest(), changed.evidence.digest());
        // A committed hide supersedes the old record and requires no cache.
        let stable = format!("entry:{A}");
        let stable_key = hex(&sha256(stable.as_bytes()));
        fs::write(
            root.join(format!("{stable_key}.json")),
            format!(r#"{{"Version":1,"Identity":"{stable}","Revision":2,"CoverHidden":true}}"#),
        )
        .unwrap();
        let hidden = run().unwrap();
        assert_eq!(
            (
                hidden.covers,
                hidden.evidence.fallback,
                hidden.evidence.automatic
            ),
            (0, 0, 0)
        );
        let files = zip::read(&hidden.bytes).unwrap();
        assert!(!files.contains_key(&format!("covers/{A}.image")));
        assert!(
            std::str::from_utf8(&files["library.json"])
                .unwrap()
                .contains(r#""CoverHidden":true"#)
        );
        assert_eq!(
            fs::read(&record).unwrap(),
            format!("{old_json} ").as_bytes()
        );
    }

    #[test]
    fn invalid_links_paths_duplicate_scores_and_incompatible_tags_are_rejected() {
        let fixture = Fixture::new();
        let roots = fixture.roots();
        fs::write(roots.playlist.join(format!("{A}.autoplay")), SONG).unwrap();
        fs::write(roots.playlist.join(format!("{B}.autoplay")), OTHER).unwrap();
        let run = |index: &str, ws: &str| {
            archive(
                &roots,
                index.as_bytes(),
                Some(ws.as_bytes()),
                &mut Budget(128 * 1024 * 1024),
            )
        };
        assert!(run(&index(false), &workspace()).is_ok());
        assert!(
            run(
                &index(false),
                &workspace().replace(B, "ffffffffffffffffffffffffffffffff")
            )
            .is_err()
        );
        assert!(
            run(
                &index(false).replace(&format!("{A}.autoplay"), "../secret.autoplay"),
                &workspace()
            )
            .is_err()
        );
        assert!(run(&index(false).replace("тема", "a,b"), &workspace()).is_err());
        fs::write(roots.playlist.join(format!("{B}.autoplay")), SONG).unwrap();
        assert!(run(&index(false), &workspace()).is_err());
    }
}
