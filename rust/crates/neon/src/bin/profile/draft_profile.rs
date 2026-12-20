//! Assemble selected saved V2 projects into an independent mutable profile.
//! Input inspection and initial-copy verification have separate lifetimes.
//! Reopen consults the package's own immutable Reference and receipts only.
use super::{
    comparable, destination, directory_identity, draft_archive, first_start, hex, native, probe,
    publication, recovery_offer, revision_check, stage_once, switch_lab,
};
use crate::{State, bundle, checked_path, state, verify};
use pianino_midi::project_file::sha256;
use pianino_neon::{
    draft_profile::{MAX_ARCHIVES, MAX_PROJECTS, Plan, REPORT_LIMIT, Selection, SessionReceipt},
    saved_draft,
};
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

const BAD: &str = "Пакет проектов неполон или изменён. Повторите проверку.";
const MARKER: &str = "draft-profile.manifest";
const PROFILE: &str = "PianinoStudio/NeonPreview";
type Result<T> = std::result::Result<T, String>;

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "draft-profile"),
        limit,
    )?)
}

fn arg(args: &[OsString], index: usize) -> Result<&str> {
    args.get(index)
        .and_then(|value| value.to_str())
        .ok_or_else(|| BAD.into())
}

#[derive(Clone, Debug)]
struct ArchiveChoice {
    path: PathBuf,
    digest: [u8; 32],
    names: Vec<String>,
}

fn choices(args: &[OsString]) -> Result<Vec<ArchiveChoice>> {
    if args.is_empty() || args.len() % 3 != 0 || args.len() / 3 > MAX_PROJECTS {
        return Err("Выберите от одного до восьми архивов и не более 32 проектов.".into());
    }
    let mut result: Vec<ArchiveChoice> = Vec::new();
    let mut pairs = BTreeSet::new();
    for group in args.chunks_exact(3) {
        let path = checked_path(Path::new(&group[0]))?;
        let digest = revision_check::hash(arg(group, 1)?)?;
        let members = arg(group, 2)?;
        if members.len() > 1024 {
            return Err(BAD.into());
        }
        let mut names = Vec::new();
        for member in members.split(',') {
            if pianino_neon::draft_profile::member_label(member).is_none()
                || !pairs.insert((digest, member.to_owned()))
                || pairs.len() > MAX_PROJECTS
            {
                return Err("Недопустимый или повторный проект в пакете.".into());
            }
            names.push(member.to_owned());
        }
        if let Some(previous) = result.iter_mut().find(|entry| entry.digest == digest) {
            if comparable(directory_identity(&previous.path)?)
                != comparable(directory_identity(&path)?)
            {
                return Err(
                    "Один архив выбран из разных папок. Оставьте одну проверенную копию.".into(),
                );
            }
            previous.names.extend(names);
        } else {
            if result.len() == MAX_ARCHIVES {
                return Err("Пакет ограничен восемью архивами.".into());
            }
            result.push(ArchiveChoice {
                path,
                digest,
                names,
            });
        }
    }
    Ok(result)
}

struct Base {
    batch: PathBuf,
    candidate: PathBuf,
    plan: [u8; 32],
    revision: [u8; 32],
    root: destination::Directory,
    sealed: destination::Directory,
    _lease: switch_lab::Lock,
}

impl Base {
    fn load(batch: &Path) -> Result<Self> {
        let batch = checked_path(batch)?;
        let plan = revision_check::hash(
            batch
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("pianino-"))
                .ok_or(BAD)?,
        )?;
        let root = destination::Directory::acquire(&batch)?;
        let lease = switch_lab::acquire_lock(&batch.join(stage_once::LOCK), b"")?;
        let (candidate, ready) = stage_once::inspect(&batch)?;
        if !ready {
            return Err("Основа переноса ещё не опубликована.".into());
        }
        let sealed = destination::Directory::acquire(&candidate)?;
        let marker = verify::read_stable(&probe(
            candidate.join("candidate.manifest"),
            "candidate-manifest",
        ))?;
        let revision = sha256(&marker);
        let verified = revision_check::load_quiet(&candidate, &hex(&revision))?;
        if verified.plan != plan {
            return Err("Опубликованная ревизия относится к другому плану.".into());
        }
        if verified.library.is_none() {
            return Err("В основе нет структурированной библиотеки для отдельного профиля.".into());
        }
        root.check()?;
        sealed.check()?;
        Ok(Self {
            batch,
            candidate,
            plan,
            revision,
            root,
            sealed,
            _lease: lease,
        })
    }

    fn recheck(&self) -> Result<()> {
        let (candidate, ready) = stage_once::inspect(&self.batch)?;
        if !ready
            || candidate != self.candidate
            || revision_check::load_quiet(&candidate, &hex(&self.revision))?.plan != self.plan
        {
            return Err(BAD.into());
        }
        self.sealed.check()?;
        self.root.check()?;
        Ok(())
    }
}

struct Captured {
    base: Base,
    choices: Vec<ArchiveChoice>,
    guards: Vec<destination::Directory>,
    plan: Plan,
    projects: Vec<Vec<u8>>,
}

fn isolated_output(output: &Path) -> Result<()> {
    first_start::isolated(output)?;
    if std::env::var_os("PIANINO_DRAFT_PROFILE").is_some()
        || std::env::var_os("PIANINO_COPY").is_some()
    {
        // Both independent launchers own the entire package around Working.
        // Adding even a sibling of PianinoStudio would invalidate its receipts.
        let working = checked_path(Path::new(&std::env::var_os("LOCALAPPDATA").ok_or(BAD)?))?;
        if !working
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Working"))
        {
            return Err(BAD.into());
        }
        first_start::outside_lab(working.parent().ok_or(BAD)?, output)?;
    }
    Ok(())
}

impl Captured {
    fn load(batch: &Path, choices: Vec<ArchiveChoice>, output: Option<&Path>) -> Result<Self> {
        if let Some(output) = output {
            isolated_output(output)?;
            if state(output) != State::Missing {
                return Err(
                    "Для пакета нужна новая отдельная папка; существующая не заменяется.".into(),
                );
            }
            destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
            first_start::outside_lab(batch, output)?;
        }
        let base = Base::load(batch)?;
        let mut guards = Vec::new();
        let mut plan = Plan {
            base_plan: base.plan,
            revision: base.revision,
            selections: Vec::new(),
        };
        let mut projects = Vec::new();
        for (index, choice) in choices.iter().enumerate() {
            first_start::outside_lab(batch, &choice.path)?;
            for other in &choices[..index] {
                first_start::outside_lab(&other.path, &choice.path)?;
            }
            if let Some(output) = output {
                first_start::outside_lab(&choice.path, output)?;
            }
            guards.push(destination::Directory::acquire(&choice.path)?);
            let saved = draft_archive::saved(&choice.path)?;
            if saved.plan.digest != hex(&choice.digest) {
                return Err(BAD.into());
            }
            let origin = match &saved.origin {
                saved_draft::Origin::Previous => "previous".to_owned(),
                saved_draft::Origin::History(selection) => selection.origin(),
            };
            let first_project = plan.selections.len();
            for name in &choice.names {
                let project = saved
                    .plan
                    .projects
                    .iter()
                    .find(|project| project.name == *name)
                    .ok_or(BAD)?;
                plan.selections.push(Selection {
                    archive: choice.digest,
                    origin: origin.clone(),
                    member: name.clone(),
                    bytes: project.bytes,
                    project: project.digest,
                });
            }
            // Apply the total selected-data bound before allocating the next
            // selected byte buffers. The complete archive checker has its
            // own independent per-source budget.
            plan.encode()?;
            let names: Vec<_> = choice.names.iter().map(String::as_str).collect();
            let bytes = draft_archive::selected(&choice.path, &hex(&choice.digest), &names)?;
            for (selection, bytes) in plan.selections[first_project..].iter().zip(bytes) {
                if bytes.len() as u64 != selection.bytes || sha256(&bytes) != selection.project {
                    return Err(BAD.into());
                }
                projects.push(bytes);
            }
        }
        let captured = Self {
            base,
            choices,
            guards,
            plan,
            projects,
        };
        captured.recheck()?;
        Ok(captured)
    }

    fn recheck(&self) -> Result<()> {
        self.base.recheck()?;
        for (choice, guard) in self.choices.iter().zip(&self.guards) {
            let saved = draft_archive::saved(&choice.path)?;
            if saved.plan.digest != hex(&choice.digest) {
                return Err(BAD.into());
            }
            guard.check()?;
        }
        Ok(())
    }
}

fn prepare(captured: &Captured, output: &Path, confirmation: &str) -> Result<SessionReceipt> {
    isolated_output(output)?;
    if revision_check::hash(confirmation)? != sha256(&captured.plan.encode()?) {
        return Err("Выбор или основа изменились. Повторите просмотр плана.".into());
    }
    if state(output) != State::Missing {
        return Err("Папка назначения уже занята.".into());
    }
    captured.recheck()?;
    let parent_path = output.parent().ok_or(BAD)?;
    let parent = destination::Directory::acquire(parent_path)?;
    // Retain incomplete preparations for inspection. A new invocation always
    // allocates a different pending root and never promotes an old one.
    let pending = parent_path.join(format!(
        ".pn-draft-profile-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| BAD)?
            .as_nanos()
    ));
    fs::create_dir(&pending).map_err(|_| BAD)?;
    let receipt;
    {
        let root = destination::Directory::acquire(&pending)?;
        publication::boundary(MARKER, "root-created")?;
        let reference = pending.join("Reference");
        let (native_digest, _) = native::materialize_sealed(
            &captured.base.candidate,
            &hex(&captured.base.revision),
            &reference,
        )?;
        let applied = recovery_offer::publish_profile(
            &reference,
            &hex(&native_digest),
            &pending.join("Working"),
            &captured.plan,
            &captured.projects,
            || captured.recheck(),
        )?;
        receipt = SessionReceipt {
            plan: captured.plan.clone(),
            native: native_digest,
            applied,
        };
        bundle::create(&pending.join("session.lock"), b"")?;
        // Initial-copy exactness was checked by the shared publisher. This
        // second check establishes the separate reusable session contract.
        verify_package(&pending, &receipt, false)?;
        captured.recheck()?;
        parent.check()?;
        root.check()?;
        publication::ready(&root, &pending, MARKER, &receipt.encode()?)?;
        verify_package(&pending, &receipt, true)?;
        captured.recheck()?;
        parent.check()?;
        root.check()?;
        publication::sync_dir(&pending)?;
    }
    publication::boundary(MARKER, "before-rename")?;
    parent.check()?;
    publication::move_new(&pending, output)?;
    publication::boundary(MARKER, "after-rename")?;
    publication::sync_dir(parent_path)?;
    parent.check()?;
    verify_package(output, &receipt, true)?;
    Ok(receipt)
}

fn verify_root(
    path: &Path,
    receipt: &SessionReceipt,
    ready: bool,
) -> Result<destination::Directory> {
    let root = destination::Directory::acquire(path)?;
    let mut expected: BTreeSet<_> = ["Reference", "Working", "session.lock"]
        .into_iter()
        .collect();
    if ready {
        expected.insert(MARKER);
    }
    for entry in fs::read_dir(path).map_err(|_| BAD)? {
        let entry = entry.map_err(|_| BAD)?;
        let name = entry.file_name();
        let name = name.to_str().ok_or(BAD)?;
        if !expected.remove(name) {
            return Err(BAD.into());
        }
        let wanted = match name {
            "Reference" | "Working" => State::Directory,
            "session.lock" => State::File(0),
            MARKER => State::File(receipt.encode()?.len() as u64),
            _ => return Err(BAD.into()),
        };
        if state(&entry.path()) != wanted {
            return Err(BAD.into());
        }
    }
    if !expected.is_empty() {
        return Err(BAD.into());
    }
    if ready && read(&path.join(MARKER), REPORT_LIMIT as u64)? != receipt.encode()? {
        return Err(BAD.into());
    }
    root.check()?;
    Ok(root)
}

fn verify_package(path: &Path, receipt: &SessionReceipt, ready: bool) -> Result<()> {
    checked_path(path)?;
    receipt.encode()?;
    let root = verify_root(path, receipt, ready)?;
    let reference = path.join("Reference");
    let reference_guard = destination::Directory::acquire(&reference)?;
    let native = native::Initial::load(&reference, &hex(&receipt.native))?;
    if std::str::from_utf8(native.manifest())
        .map_err(|_| BAD)?
        .lines()
        .nth(1)
        != Some(format!("source={}", hex(&receipt.plan.revision)).as_str())
    {
        return Err(BAD.into());
    }
    let working = path.join("Working");
    let working_guard = destination::Directory::acquire(&working)?;
    let wrapper = destination::Directory::acquire(&working.join("PianinoStudio"))?;
    let mut files = destination::Files::default();
    let initial = read(&working.join("initial-native.manifest"), 4096)?;
    let applied = read(
        &working.join("applied-recovery.manifest"),
        REPORT_LIMIT as u64,
    )?;
    if initial != native.manifest()
        || applied != receipt.plan.applied_manifest(receipt.native)?
        || sha256(&applied) != receipt.applied
    {
        return Err(BAD.into());
    }
    files.record("initial-native.manifest", &initial)?;
    files.record("applied-recovery.manifest", &applied)?;
    files.confirm_with(&working_guard, Some("PianinoStudio"), None)?;
    destination::Files::default().confirm_with(&wrapper, Some("NeonPreview"), None)?;
    verify_live(&working.join(PROFILE))?;
    files.confirm_with(&working_guard, Some("PianinoStudio"), None)?;
    reference_guard.check()?;
    wrapper.check()?;
    root.check()?;
    verify_root(path, receipt, ready)?;
    Ok(())
}

/// Validate current mutable roots without equating them with the initial
/// inventory, rewriting user settings, or creating missing stores. Directory
/// redirects are refused even if the referenced file is not currently open.
fn verify_live(profile: &Path) -> Result<()> {
    let root = destination::Directory::acquire(profile)?;
    let music_path = profile.join("Music");
    let music = destination::Directory::acquire(&music_path)?;
    let versions = destination::Directory::acquire(&profile.join("Versions"))?;
    if crate::shortcut_bindings::Bindings::decode(&read(&profile.join("shortcuts.v1"), 4096)?)
        .is_none()
        || !matches!(state(&music_path.join("music.pnlib")), State::File(_))
    {
        return Err(BAD.into());
    }
    crate::library::Library::open(music_path)?.verify_current()?;
    // A package owns these data roots. Unlike library song references (which
    // may deliberately point at user-selected external files), directory
    // entries inside the package must never redirect a later write outside.
    let mut pending = vec![(profile.to_owned(), 0usize)];
    let mut visited = 0usize;
    while let Some((directory, depth)) = pending.pop() {
        if depth > 16 {
            return Err("Рабочий профиль содержит слишком глубокое дерево.".into());
        }
        let guard = destination::Directory::acquire(&directory)?;
        for entry in fs::read_dir(&directory).map_err(|_| BAD)? {
            let entry = entry.map_err(|_| BAD)?;
            visited += 1;
            if visited > 65536 {
                return Err("Рабочий профиль превышает предел проверки пакета.".into());
            }
            match state(&entry.path()) {
                State::Directory => pending.push((entry.path(), depth + 1)),
                State::File(_) => (),
                _ => {
                    return Err(
                        "В рабочем профиле обнаружено перенаправление или недоступная запись."
                            .into(),
                    );
                }
            }
        }
        guard.check()?;
    }
    versions.check()?;
    music.check()?;
    root.check()?;
    Ok(())
}

fn inspect(path: &Path) -> Result<SessionReceipt> {
    checked_path(path)?;
    let bytes = read(&path.join(MARKER), REPORT_LIMIT as u64)?;
    let receipt = SessionReceipt::parse_report(std::str::from_utf8(&bytes).map_err(|_| BAD)?)?;
    verify_package(path, &receipt, true)?;
    Ok(receipt)
}

pub(super) fn command(args: &[OsString]) -> Option<Result<()>> {
    let command = args.first()?.to_str()?;
    if !matches!(
        command,
        "--plan-draft-profile"
            | "--create-draft-profile"
            | "--inspect-draft-profile"
            | "--resume-draft-profile"
    ) {
        return None;
    }
    Some((|| {
        let path = Path::new(args.get(1).ok_or(BAD)?);
        let output = match command {
            "--plan-draft-profile" => {
                let request = Captured::load(path, choices(args.get(2..).ok_or(BAD)?)?, None)?;
                request.plan.encode()?
            }
            "--create-draft-profile" => {
                let output = Path::new(args.get(2).ok_or(BAD)?);
                let confirmation = arg(args, 3)?;
                let request =
                    Captured::load(path, choices(args.get(4..).ok_or(BAD)?)?, Some(output))?;
                prepare(&request, output, confirmation)?.encode()?
            }
            "--inspect-draft-profile" if args.len() == 2 => inspect(path)?.encode()?,
            "--resume-draft-profile" if args.len() == 3 => {
                checked_path(path)?;
                let guard = destination::Directory::acquire(path)?;
                let _lease = switch_lab::acquire_lock(&path.join("session.lock"), b"")?;
                let receipt = inspect(path)?;
                if revision_check::hash(arg(args, 2)?)? != sha256(&receipt.encode()?) {
                    return Err("Профиль изменился после просмотра. Повторите его проверку.".into());
                }
                guard.check()?;
                receipt.encode()?
            }
            _ => return Err("Неверное число аргументов пакета проектов.".into()),
        };
        print!("{}", std::str::from_utf8(&output).map_err(|_| BAD)?);
        Ok(())
    })())
}

#[cfg(test)]
#[path = "draft_profile_tests.rs"]
mod tests;
