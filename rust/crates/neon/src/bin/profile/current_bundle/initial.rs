//! Initial Full handoff into one absent Music directory. Existing profiles
//! are never merged or replaced. The installer's explicit Plan confirmation
//! calls this ordinary companion from the already authenticated release.
use super::*;
use crate::library::Library;
use std::sync::atomic::AtomicBool;

const NEW: &str =
    "Начальная музыка требует отсутствующей папки Music. Существующая библиотека не заменяется.";
const MARKER: &str = "initial-full.v1";
const PERSONAL_MARKER: &str = "initial-full.v2";

fn target_path(path: &Path) -> Result<PathBuf, String> {
    let path = checked_path(path)?;
    if path.file_name().and_then(|name| name.to_str()) != Some("Music")
        || path
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            != Some("NeonPreview")
        || path
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
            != Some("PianinoStudio")
    {
        return Err(NEW.into());
    }
    Ok(path)
}

pub(super) fn install(
    build: &Path,
    resources: &Path,
    target: &Path,
    preview: &str,
) -> Result<(Pin, Summary), String> {
    install_observed(build, resources, target, preview, |_| Ok(()))
}

pub(super) fn install_observed(
    build: &Path,
    resources: &Path,
    target: &Path,
    preview: &str,
    before_publish: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(Pin, Summary), String> {
    let expected = pin(build)?;
    if preview != contract::hex(&expected.manifest.sha256) {
        return Err("Начальный комплект изменился после просмотра плана.".into());
    }
    let resources = checked_path(resources)?;
    let source_guard = Directory::acquire(&resources)?;
    members(&resources, &[(MANIFEST_NAME, false), (ARCHIVE_NAME, false)])?;
    let manifest = read(&resources.join(MANIFEST_NAME), MAX_MANIFEST)?;
    let archive_path = resources.join(ARCHIVE_NAME);
    let archive = read(&archive_path, MAX_ARCHIVE)?;
    let summary = contract::verify(&manifest, &archive, expected)?;
    let target = target_path(target)?;
    if state(&target) != State::Missing {
        return Err(NEW.into());
    }
    let parent_path = target.parent().ok_or(NEW)?;
    let parent = Directory::acquire(parent_path)?;
    let canonical_parent = fs::canonicalize(parent_path).map_err(|_| NEW)?;
    let canonical_source = fs::canonicalize(&resources).map_err(|_| BAD)?;
    if canonical_parent.starts_with(&canonical_source) {
        return Err(NEW.into());
    }
    let mut destination = crate::catalog_destination::files::ReadSet::default();
    if summary.personal.is_some() {
        crate::music_transfer::working::new_embedded_parent(&target, &mut destination)?;
    }
    let active_archive = if summary.personal.is_some() {
        bundle::zip::read_music_transfer(&archive)?
            .remove(crate::music_transfer::LIBRARY)
            .ok_or(BAD)?
    } else {
        archive.clone()
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| BAD)?
        .as_nanos();
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let pending = parent_path.join(format!(
        ".pn-full-initial-{}-{now:x}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&pending).map_err(|_| BAD)?;
    let prepared = if summary.personal.is_some() {
        super::super::legacy_library::stage_initial_music(&pending, &archive)?
    } else {
        pending.clone()
    };
    // Incomplete private preparations are retained for inspection. A retry
    // allocates a fresh directory and never adopts an old partial import.
    // No recursive cleanup can remove foreign files after a concurrent change.
    let prepared_marker;
    {
        let guard = Directory::acquire(&prepared)?;
        let stop = AtomicBool::new(false);
        let mut library = Library::open(prepared.clone())?;
        if summary.personal.is_none() {
            let plan = bundle::import_verified(
                &library,
                archive_path.clone(),
                &stop,
                Some(summary.archive_sha256),
            )?;
            if plan.summary.added != summary.tracks
                || plan.summary.existing != 0
                || plan.summary.conflicts != 0
            {
                return Err(BAD.into());
            }
            let result = plan.apply(&mut library)?;
            if result.added != summary.tracks || result.existing != 0 || result.conflicts != 0 {
                return Err(BAD.into());
            }
        }
        bundle::verify_initial(&library, &active_archive, &stop)?;
        let index = read(&prepared.join("music.pnlib"), 32 * 1024 * 1024)?;
        prepared_marker = if let Some(personal) = &summary.personal {
            (
                PERSONAL_MARKER,
                format!(
                    "PNINITIAL2\n{}\n{}\n{}\n{}\n{}\n{}\nEND PNINITIAL2\n",
                    contract::hex(&expected.manifest.sha256),
                    contract::hex(&summary.archive_sha256),
                    contract::hex(&personal.manifest_sha256),
                    summary.tracks,
                    personal.trash,
                    contract::hex(&FilePin::of(&index).sha256),
                ),
            )
        } else {
            (
                MARKER,
                format!(
                    "PNINITIAL1\n{}\n{}\n{}\n{}\nEND PNINITIAL1\n",
                    contract::hex(&expected.manifest.sha256),
                    contract::hex(&summary.archive_sha256),
                    summary.tracks,
                    contract::hex(&FilePin::of(&index).sha256),
                ),
            )
        };
        let (marker_name, marker) = &prepared_marker;
        bundle::create(&prepared.join(marker_name), marker.as_bytes())?;
        if read(&prepared.join(marker_name), 1024)? != marker.as_bytes() {
            return Err(BAD.into());
        }
        if pin(build)? != expected
            || read(&resources.join(MANIFEST_NAME), MAX_MANIFEST)? != manifest
            || read(&archive_path, MAX_ARCHIVE)? != archive
        {
            return Err(BAD.into());
        }
        source_guard.check()?;
        parent.check()?;
        guard.check()?;
        publication::sync_dir(&prepared)?;
    }
    before_publish(&prepared)?;
    destination.verify().map_err(|_| BAD)?;
    if pin(build)? != expected
        || read(&resources.join(MANIFEST_NAME), MAX_MANIFEST)? != manifest
        || read(&archive_path, MAX_ARCHIVE)? != archive
    {
        return Err(BAD.into());
    }
    {
        let guard = Directory::acquire(&prepared)?;
        let complete = Library::open(prepared.clone())?;
        bundle::verify_initial(&complete, &active_archive, &AtomicBool::new(false))?;
        if read(&prepared.join(prepared_marker.0), 1024)? != prepared_marker.1.as_bytes() {
            return Err(BAD.into());
        }
        if let Some(personal) = &summary.personal {
            let mut proof = crate::catalog_destination::files::ReadSet::default();
            let origin = crate::music_transfer::working::inspect(&prepared, &mut proof)?;
            if origin.package != personal.manifest_sha256 {
                return Err(BAD.into());
            }
            proof.verify().map_err(|_| BAD)?;
        }
        guard.check()?;
    }
    parent.check()?;
    source_guard.check()?;
    if state(&target) != State::Missing {
        return Err(NEW.into());
    }
    publication::move_new(&prepared, &target)?;
    publication::sync_dir(parent_path)?;
    parent.check()?;
    let published = Directory::acquire(&target)?;
    let reopened = Library::open(target.clone())?;
    bundle::verify_initial(&reopened, &active_archive, &AtomicBool::new(false))?;
    if let Some(personal) = &summary.personal {
        let mut proof = crate::catalog_destination::files::ReadSet::default();
        let origin = crate::music_transfer::working::inspect(&target, &mut proof)?;
        if origin.package != personal.manifest_sha256
            || origin.tracks != summary.tracks
            || origin.trash != personal.trash
        {
            return Err(BAD.into());
        }
        proof.verify().map_err(|_| BAD)?;
        // Remove empty private scaffolding only. A concurrent foreign entry
        // leaves a visible private stage for inspection, never recursive cleanup.
        let local = pending.join("Working");
        for path in [
            local.join("PianinoStudio/NeonPreview"),
            local.join("PianinoStudio"),
            local,
            pending,
        ] {
            if fs::remove_dir(path).is_err() {
                break;
            }
        }
    }
    published.check()?;
    Ok((expected, summary))
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;

    fn setup() -> (Fixture, PathBuf, PathBuf, PathBuf, Pin) {
        let fixture = Fixture::new();
        let (full, build, pin) = fixture.delivery();
        let target = fixture.0.join("Profile/PianinoStudio/NeonPreview/Music");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        (fixture, full.join(RESOURCE_DIRECTORY), build, target, pin)
    }

    #[test]
    fn initial_library_is_atomic_reopens_after_move_and_never_reseeds_existing_music() {
        let (fixture, resources, build, target, expected) = setup();
        let marker = target.parent().unwrap().join("preferences.v1");
        fs::write(&marker, b"unrelated user preferences").unwrap();
        let before = fs::read(resources.join(ARCHIVE_NAME)).unwrap();
        let (_, summary) = install(
            &build,
            &resources,
            &target,
            &contract::hex(&expected.manifest.sha256),
        )
        .unwrap();
        assert_eq!(summary.tracks, 1);
        let library = Library::open(target.clone()).unwrap();
        assert_eq!(library.songs().len(), 1);
        assert!(library.songs()[0].path.starts_with(&target));
        assert!(library.songs()[0].path.is_file());
        let index = fs::read(target.join("music.pnlib")).unwrap();
        assert!(
            install(
                &build,
                &resources,
                &target,
                &contract::hex(&expected.manifest.sha256)
            )
            .is_err()
        );
        assert_eq!(fs::read(target.join("music.pnlib")).unwrap(), index);
        assert_eq!(fs::read(marker).unwrap(), b"unrelated user preferences");
        assert_eq!(fs::read(resources.join(ARCHIVE_NAME)).unwrap(), before);
        let moved = fixture.0.join("MovedProfile");
        fs::rename(fixture.0.join("Profile"), &moved).unwrap();
        let moved_music = moved.join("PianinoStudio/NeonPreview/Music");
        let library = Library::open(moved_music.clone()).unwrap();
        assert!(library.songs()[0].path.starts_with(&moved_music));
        bundle::verify_initial(&library, &before, &AtomicBool::new(false)).unwrap();
    }

    #[test]
    fn initial_library_refuses_stale_confirmation_changed_resources_and_any_existing_target() {
        let (_fixture, resources, build, target, expected) = setup();
        assert!(install(&build, &resources, &target, &"0".repeat(64)).is_err());
        assert!(!target.exists());
        let archive = resources.join(ARCHIVE_NAME);
        let original = fs::read(&archive).unwrap();
        fs::write(&archive, b"changed").unwrap();
        assert!(
            install(
                &build,
                &resources,
                &target,
                &contract::hex(&expected.manifest.sha256)
            )
            .is_err()
        );
        assert!(!target.exists());
        fs::write(&archive, original).unwrap();
        fs::create_dir(&target).unwrap();
        fs::write(target.join("my-song.mid"), b"existing user file").unwrap();
        assert!(
            install(
                &build,
                &resources,
                &target,
                &contract::hex(&expected.manifest.sha256)
            )
            .is_err()
        );
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        assert_eq!(
            fs::read(target.join("my-song.mid")).unwrap(),
            b"existing user file"
        );
    }

    #[test]
    fn initial_library_refuses_publication_race_and_does_not_promote_partial_stage() {
        let (_fixture, resources, build, target, expected) = setup();
        let result = install_observed(
            &build,
            &resources,
            &target,
            &contract::hex(&expected.manifest.sha256),
            |_| {
                fs::create_dir(&target).unwrap();
                fs::write(target.join("foreign.txt"), b"owner").unwrap();
                Ok(())
            },
        );
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
        assert_eq!(fs::read(target.join("foreign.txt")).unwrap(), b"owner");
        assert!(!target.join("music.pnlib").exists());
    }

    #[cfg(unix)]
    #[test]
    fn initial_library_refuses_redirected_resources_and_profile_parent() {
        use std::os::unix::fs::symlink;
        let (fixture, resources, build, target, expected) = setup();
        let redirected = fixture.0.join("redirected");
        symlink(&resources, &redirected).unwrap();
        assert!(
            install(
                &build,
                &redirected,
                &target,
                &contract::hex(&expected.manifest.sha256)
            )
            .is_err()
        );
        let parent = target.parent().unwrap();
        fs::remove_dir(parent).unwrap();
        let elsewhere = fixture.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        symlink(&elsewhere, parent).unwrap();
        assert!(
            install(
                &build,
                &resources,
                &target,
                &contract::hex(&expected.manifest.sha256)
            )
            .is_err()
        );
        assert_eq!(fs::read_dir(elsewhere).unwrap().count(), 0);
    }
}
