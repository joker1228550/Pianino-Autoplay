//! Create a disposable working LocalAppData root from a confirmed native
//! snapshot. Never point the running studio at the immutable source. The
//! first-start receipt proves only the pristine copy, not later live edits.
use super::{comparable, destination, directory_identity, hex, native, probe, revision_check};
use crate::{State, bundle, checked_path, state, verify};
use pianino_midi::project_file::sha256;
use std::{
    fs,
    path::{Path, PathBuf},
};

const BAD: &str = "Изолированная копия первого запуска неполна или изменена.";
const INITIAL: &str = "initial-native.manifest";
const READY: &str = "first-start.manifest";
const HEADER: &str = "PIANINO-FIRST-START-1";
type Result<T> = std::result::Result<T, String>;

fn read(path: &Path) -> Result<Vec<u8>> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "first-start"),
        4096,
    )?)
}

fn disjoint(a: &Path, b: &Path) -> Result<()> {
    let a = comparable(directory_identity(a)?);
    let b = comparable(directory_identity(b)?);
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err("Каталоги снимка, стенда и рабочего профиля должны быть раздельными.".into());
    }
    Ok(())
}

pub(super) fn isolated(path: &Path) -> Result<()> {
    checked_path(path)?;
    if path
        .file_name()
        .is_none_or(|name| name.eq_ignore_ascii_case("NeonPreview"))
    {
        return Err("Укажите отдельный корень первого запуска.".into());
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        if !local.is_absolute() {
            return Err(BAD.into());
        }
        for protected in ["PianinoStudio", "PianinoAutoplay"] {
            disjoint(path, &local.join(protected))?;
        }
    }
    Ok(())
}

pub(super) fn outside_lab(lab: &Path, output: &Path) -> Result<()> {
    disjoint(lab, output)
}

fn receipt(native: [u8; 32], head: Option<[u8; 32]>) -> Vec<u8> {
    let selection = head.map_or_else(|| "direct".into(), |hash| hex(&hash));
    format!(
        "{HEADER}\nnative.sha256={}\nselection={selection}\nprofile=PianinoStudio/NeonPreview\nstartup=empty-studio\nactive-jobs=excluded\nscope=initial-copy-only\n",
        hex(&native)
    ).into_bytes()
}

fn parse(bytes: &[u8]) -> Result<([u8; 32], Option<[u8; 32]>)> {
    let mut lines = std::str::from_utf8(bytes).map_err(|_| BAD)?.lines();
    if lines.next() != Some(HEADER) {
        return Err(BAD.into());
    }
    let native = revision_check::hash(
        lines
            .next()
            .and_then(|s| s.strip_prefix("native.sha256="))
            .ok_or(BAD)?,
    )?;
    let selection = lines
        .next()
        .and_then(|s| s.strip_prefix("selection="))
        .ok_or(BAD)?;
    let head = if selection == "direct" {
        None
    } else {
        let hash = revision_check::hash(selection)?;
        if hash == [0; 32] {
            return Err(BAD.into());
        }
        Some(hash)
    };
    if receipt(native, head) != bytes {
        return Err(BAD.into());
    }
    Ok((native, head))
}

fn inspect(path: &Path, bytes: &[u8], ready: bool) -> Result<()> {
    let (expected, _) = parse(bytes)?;
    let root = destination::Directory::acquire(path)?;
    let wrapper = destination::Directory::acquire(&path.join("PianinoStudio"))?;
    let initial = read(&path.join(INITIAL))?;
    if sha256(&initial) != expected {
        return Err(BAD.into());
    }
    let mut files = destination::Files::default();
    files.record(INITIAL, &initial)?;
    files.confirm_with(&root, Some("PianinoStudio"), ready.then_some(READY))?;
    destination::Files::default().confirm_with(&wrapper, Some("NeonPreview"), None)?;
    native::check_initial(&path.join("PianinoStudio/NeonPreview"), &initial)?;
    files.confirm_with(&root, Some("PianinoStudio"), ready.then_some(READY))?;
    wrapper.check()?;
    Ok(())
}

pub(super) fn check(path: &Path, expected: &str) -> Result<()> {
    isolated(path)?;
    let expected = revision_check::hash(expected)?;
    let bytes = read(&path.join(READY))?;
    if sha256(&bytes) != expected {
        return Err(BAD.into());
    }
    inspect(path, &bytes, true)?;
    if read(&path.join(READY))? != bytes {
        return Err(BAD.into());
    }
    println!(
        "Первоначальная рабочая копия проверена. Программа не запущена; рабочий профиль не выбран."
    );
    Ok(())
}

pub(super) fn prepare(
    source: &Path,
    expected: &str,
    output: &Path,
    head: Option<[u8; 32]>,
) -> Result<()> {
    isolated(output)?;
    checked_path(source)?;
    disjoint(source, output)?;
    if state(output) != State::Missing {
        return Err("Для первого запуска нужен новый каталог.".into());
    }
    let initial = native::Initial::load(source, expected)?;
    let bytes = receipt(revision_check::hash(expected)?, head);
    parse(&bytes)?;
    let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let root = destination::Directory::acquire(output)?;
    super::publication::boundary(READY, "root-created")?;
    let wrapper_path = output.join("PianinoStudio");
    fs::create_dir(&wrapper_path).map_err(|_| BAD)?;
    let wrapper = destination::Directory::acquire(&wrapper_path)?;
    let target = wrapper_path.join("NeonPreview");
    fs::create_dir(&target).map_err(|_| BAD)?;
    let target_guard = destination::Directory::acquire(&target)?;
    initial.copy_into(source, &target)?;
    parent.check()?;
    root.check()?;
    wrapper.check()?;
    target_guard.check()?;
    bundle::create(&output.join(INITIAL), initial.manifest())?;
    inspect(output, &bytes, false)?;
    root.check()?;
    super::publication::ready(&root, output, READY, &bytes)?;
    let hash = hex(&sha256(&bytes));
    check(output, &hash)?;
    println!("Первый запуск SHA-256: {hash}");
    println!(
        "Создана отдельная копия. Использовать только с её собственным LOCALAPPDATA; исходная ревизия не изменена."
    );
    Ok(())
}

// A session has one immutable reference and a mutable LocalAppData tree.
// Check the original receipts on reopen, never reset the musician's edits.
fn reference_hash(path: &Path, revision: &str) -> Result<[u8; 32]> {
    let data = read(&path.join("native.manifest"))?;
    let source = std::str::from_utf8(&data)
        .map_err(|_| BAD)?
        .lines()
        .nth(1)
        .and_then(|s| s.strip_prefix("source="));
    if source != Some(revision) {
        return Err(BAD.into());
    }
    let hash = sha256(&data);
    native::check(path, &hex(&hash))?;
    Ok(hash)
}

fn initialize(parent: &Path, source: &Path, revision: &str, target: &Path) -> Result<()> {
    let pending = parent.join(format!(
        ".pn-start-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| BAD)?
            .as_nanos()
    ));
    fs::create_dir(&pending).map_err(|_| BAD)?;
    {
        let guard = destination::Directory::acquire(&pending)?;
        let reference = pending.join("Reference");
        native::materialize(source, revision, &reference)?;
        let hash = reference_hash(&reference, revision)?;
        prepare(&reference, &hex(&hash), &pending.join("Working"), None)?;
        bundle::create(&pending.join("session.lock"), b"")?;
        guard.check()?;
        super::publication::sync_dir(&pending)?;
    }
    super::publication::boundary("session", "before-rename")?;
    super::publication::move_new(&pending, target)?;
    super::publication::boundary("session", "after-rename")?;
    super::publication::sync_dir(parent)?;
    Ok(())
}

// Select exactly one published plan. Never search siblings or follow a path
// supplied by a receipt. Revalidation before launch pins both full digests.
pub(super) fn inspect_session(batch: &Path) -> Result<()> {
    checked_path(batch)?;
    let parent = batch.parent().ok_or(BAD)?;
    let plan = batch
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("pianino-"))
        .ok_or(BAD)?;
    session(parent, plan, None, false)
}

pub(super) fn session(
    parent: &Path,
    plan: &str,
    confirmed: Option<&str>,
    create: bool,
) -> Result<()> {
    use super::{stage_once, switch_lab};
    let expected = revision_check::hash(plan)?;
    if let Some(value) = confirmed {
        revision_check::hash(value)?;
    } else if create {
        return Err(BAD.into());
    }
    let root = destination::Directory::acquire(parent)?;
    let batch = parent.join(format!("pianino-{plan}"));
    let sealed = destination::Directory::acquire(&batch)?;
    let _lease = switch_lab::acquire_lock(&batch.join(stage_once::LOCK), b"")?;
    let (candidate, ready) = stage_once::inspect(&batch)?;
    if !ready {
        return Err(BAD.into());
    }
    let observed;
    let revision = match confirmed {
        Some(value) => value,
        None => {
            let marker = probe(candidate.join("candidate.manifest"), "candidate-manifest");
            observed = hex(&sha256(&verify::read_stable(&marker)?));
            &observed
        }
    };
    if revision_check::load(&candidate, revision)?.plan != expected {
        return Err(BAD.into());
    }
    let path = parent.join(format!("Studio-{}", &revision[..16]));
    isolated(&path)?;
    if create && state(&path) == State::Missing {
        initialize(parent, &candidate, revision, &path)?;
    }
    let guard = destination::Directory::acquire(&path)?;
    let _session = switch_lab::acquire_lock(&path.join("session.lock"), b"")?;
    let hash = reference_hash(&path.join("Reference"), revision)?;
    let working = path.join("Working");
    let profile = working.join("PianinoStudio/NeonPreview");
    for dir in [
        &working,
        &working.join("PianinoStudio"),
        &profile,
        &profile.join("Music"),
    ] {
        destination::Directory::acquire(dir)?.check()?;
    }
    if read(&working.join(READY))? != receipt(hash, None)
        || sha256(&read(&working.join(INITIAL))?) != hash
        || crate::shortcut_bindings::Bindings::decode(&read(&profile.join("shortcuts.v1"))?)
            .is_none()
    {
        return Err(BAD.into());
    }
    let music = profile.join("Music");
    if !matches!(state(&music.join("music.pnlib")), State::File(_)) {
        return Err(BAD.into());
    }
    crate::library::Library::open(music)?.verify_current()?;
    guard.check()?;
    sealed.check()?;
    root.check()?;
    if confirmed.is_none() {
        println!("План SHA-256: {plan}");
    }
    println!("Копия Studio SHA-256: {revision}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_binds_source_and_selection_and_never_accepts_paths_or_commands() {
        let bytes = receipt([1; 32], Some([2; 32]));
        assert_eq!(parse(&bytes).unwrap(), ([1; 32], Some([2; 32])));
        assert_eq!(parse(&receipt([1; 32], None)).unwrap(), ([1; 32], None));
        assert!(parse(&receipt([1; 32], Some([0; 32]))).is_err());
        let text = String::from_utf8(bytes).unwrap();
        for invalid in [
            text.replace("startup=empty-studio", "startup=play"),
            text.replace("PianinoStudio/NeonPreview", "../active"),
            format!("{text}command=resume\n"),
            text.replace('\n', "\r\n"),
        ] {
            assert!(parse(invalid.as_bytes()).is_err());
        }
    }
}
