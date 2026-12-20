//! Persistent selection across successive, already authenticated PNUP4 releases.
//! The caller holds journal::lease and the exact signature/file read leases.
//! An offered sequence is consumed even after cancellation or rollback. Trial
//! readiness remains the process-bound PNREADY1 receipt; this log cannot invent it.
#[cfg(not(windows))]
use crate::manifest::Verified;
#[cfg(windows)]
use crate::signed::Verified;
use crate::trial::{self, Route};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

const ENABLED: &str = "deployment.enabled";
const PREFIX: &str = "deployment-";
const MAX_RECORDS: usize = 4096;
const MAX_RECORD: u64 = 320;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    pub current: Verified,
    pub previous: Option<Verified>,
    pub pending: Option<Verified>,
    pub high_water: u64,
    pub records: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Initialize,
    Offer,
    Activate,
    Reject,
    Rollback,
}

#[derive(Default)]
struct Ledger {
    current: Option<Verified>,
    history: Vec<Verified>,
    pending: Option<Verified>,
    high_water: u64,
    packages: BTreeSet<String>,
    builds: BTreeSet<String>,
    records: usize,
}

fn bad() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn require(ok: bool) -> io::Result<()> {
    if ok { Ok(()) } else { Err(bad()) }
}

fn valid(release: &Verified) -> bool {
    let hex = |text: &str, width| {
        text.len() == width
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    release.sequence > 0
        && (1..=512 << 20).contains(&release.length)
        && hex(&release.build, 40)
        && hex(&release.package, 64)
        && hex(&release.inventory, 64)
}

impl Ledger {
    fn remember(&mut self, release: &Verified) -> io::Result<()> {
        require(valid(release) && release.sequence > self.high_water)?;
        require(
            !self.packages.contains(&release.package) && !self.builds.contains(&release.build),
        )?;
        self.high_water = release.sequence;
        self.packages.insert(release.package.clone());
        self.builds.insert(release.build.clone());
        Ok(())
    }

    fn step(&mut self, action: Action, release: &Verified) -> io::Result<()> {
        require(self.records < MAX_RECORDS && valid(release))?;
        match action {
            Action::Initialize => {
                require(self.records == 0 && self.current.is_none())?;
                self.remember(release)?;
                self.current = Some(release.clone());
            }
            Action::Offer => {
                // Reserve the terminal decision and one explicit rollback;
                // a full bounded journal must not strand a running trial.
                require(
                    self.current.is_some()
                        && self.pending.is_none()
                        && self.records + 3 <= MAX_RECORDS,
                )?;
                self.remember(release)?;
                self.pending = Some(release.clone());
            }
            Action::Activate => {
                require(self.pending.as_ref() == Some(release))?;
                self.history.push(self.current.take().ok_or_else(bad)?);
                self.current = self.pending.take();
            }
            Action::Reject => {
                require(self.pending.as_ref() == Some(release))?;
                self.pending = None;
            }
            Action::Rollback => {
                require(self.current.as_ref() == Some(release) && self.pending.is_none())?;
                self.current = Some(self.history.pop().ok_or_else(bad)?);
            }
        }
        self.records += 1;
        Ok(())
    }

    fn selection(&self) -> io::Result<Selection> {
        Ok(Selection {
            current: self.current.clone().ok_or_else(bad)?,
            previous: self.history.last().cloned(),
            pending: self.pending.clone(),
            high_water: self.high_water,
            records: self.records,
        })
    }
}

fn frame(index: usize, action: Action, release: &Verified) -> String {
    format!(
        "PNDEPLOY1 {index} {action:?} {} {} {} {} {}\n",
        release.sequence, release.build, release.length, release.package, release.inventory,
    )
}

fn read(path: &Path, maximum: u64) -> io::Result<Option<Vec<u8>>> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(0x0020_0000);
    }
    let meta = match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    require(meta.is_file() && !meta.is_symlink() && meta.len() <= maximum)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        require(meta.file_attributes() & 0x400 == 0)?;
    }
    let file = options.open(path)?;
    let opened = file.metadata()?;
    require(opened.is_file() && opened.len() == meta.len())?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        require(opened.file_attributes() & 0x400 == 0)?;
    }
    let mut bytes = Vec::new();
    file.take(maximum + 1).read_to_end(&mut bytes)?;
    require(bytes.len() as u64 == meta.len())?;
    Ok(Some(bytes))
}

fn name(index: usize) -> String {
    format!("{PREFIX}{index:08}.record")
}

fn parse(raw: &[u8], index: usize) -> io::Result<(Action, Verified)> {
    let text = std::str::from_utf8(raw).map_err(|_| bad())?;
    let fields: Vec<_> = text.split_ascii_whitespace().collect();
    let [
        "PNDEPLOY1",
        _,
        action,
        sequence,
        build,
        length,
        package,
        inventory,
    ] = fields.as_slice()
    else {
        return Err(bad());
    };
    let action = match *action {
        "Initialize" => Action::Initialize,
        "Offer" => Action::Offer,
        "Activate" => Action::Activate,
        "Reject" => Action::Reject,
        "Rollback" => Action::Rollback,
        _ => return Err(bad()),
    };
    let release = Verified {
        sequence: sequence.parse().map_err(|_| bad())?,
        build: (*build).to_owned(),
        length: length.parse().map_err(|_| bad())?,
        package: (*package).to_owned(),
        inventory: (*inventory).to_owned(),
    };
    require(valid(&release) && frame(index, action, &release).as_bytes() == raw)?;
    Ok((action, release))
}

fn record_names(root: &Path) -> io::Result<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let Some(text) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if text.starts_with(PREFIX) {
            require(names.len() < MAX_RECORDS && text.ends_with(".record"))?;
            names.insert(text);
        }
    }
    Ok(names)
}

fn load(root: &Path) -> io::Result<Option<Ledger>> {
    let enabled = read(&root.join(ENABLED), MAX_RECORD)?;
    let names = record_names(root)?;
    let Some(enabled) = enabled else {
        require(names.is_empty())?;
        return Ok(None);
    };
    let (action, _) = parse(&enabled, 0)?;
    require(action == Action::Initialize && !names.is_empty())?;
    let mut ledger = Ledger::default();
    for (index, actual_name) in names.into_iter().enumerate() {
        require(actual_name == name(index))?;
        let raw = read(&root.join(actual_name), MAX_RECORD)?.ok_or_else(bad)?;
        require(index != 0 || raw == enabled)?;
        let (action, release) = parse(&raw, index)?;
        ledger.step(action, &release)?;
    }
    Ok(Some(ledger))
}

pub fn selection(root: &Path) -> io::Result<Option<Selection>> {
    load(root)?.map(|ledger| ledger.selection()).transpose()
}

/// A partial initialization also fences off the old A/B and single-slot paths.
pub fn present(root: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(root.join(ENABLED)) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(load(root)?.is_some()),
        Err(error) => Err(error),
    }
}

/// An intact, immutable initial identity can be completed only by an explicit
/// install-init of that exact reauthenticated, already accepted release.
pub fn initialization_pending(root: &Path) -> io::Result<bool> {
    let Some(enabled) = read(&root.join(ENABLED), MAX_RECORD)? else {
        return Ok(false);
    };
    let (action, _) = parse(&enabled, 0)?;
    require(action == Action::Initialize)?;
    Ok(record_names(root)?.is_empty())
}

fn append(
    root: &Path,
    mut ledger: Ledger,
    action: Action,
    release: &Verified,
) -> io::Result<Selection> {
    let index = ledger.records;
    ledger.step(action, release)?;
    let raw = frame(index, action, release);
    // Immutable records are published after a synced, complete staging write.
    // An orphaned .pending file is inert; a torn/gapped final record fails closed.
    trial::publish_new(root, &name(index), raw.as_bytes())?;
    let observed = selection(root)?.ok_or_else(bad)?;
    require(observed == ledger.selection()?)?;
    Ok(observed)
}

fn required(root: &Path) -> io::Result<Ledger> {
    load(root)?.ok_or_else(bad)
}

pub fn initialize(root: &Path, release: &Verified) -> io::Result<Selection> {
    require(valid(release) && trial::route(root, &release.package, None)? == Route::Accepted)?;
    let intent = frame(0, Action::Initialize, release);
    let pending = initialization_pending(root)?;
    if pending {
        require(read(&root.join(ENABLED), MAX_RECORD)?.as_deref() == Some(intent.as_bytes()))?;
        for legacy in ["selection", "rollback"] {
            require(read(&root.join(legacy), MAX_RECORD)?.is_none())?;
        }
        return append(root, Ledger::default(), Action::Initialize, release);
    }
    if let Some(ledger) = load(root)? {
        let selection = ledger.selection()?;
        require(selection.records == 1 && selection.current == *release)?;
        return Ok(selection);
    }
    for legacy in ["selection", "rollback"] {
        require(read(&root.join(legacy), MAX_RECORD)?.is_none())?;
    }
    trial::publish_new(root, ENABLED, intent.as_bytes())?;
    append(root, Ledger::default(), Action::Initialize, release)
}

pub fn offer(root: &Path, current: &Verified, candidate: &Verified) -> io::Result<Selection> {
    let ledger = required(root)?;
    require(ledger.current.as_ref() == Some(current))?;
    require(trial::route(root, &current.package, None)? == Route::Accepted)?;
    if ledger.pending.as_ref() == Some(candidate) {
        return ledger.selection();
    }
    require(trial::route(root, &candidate.package, None)? == Route::Trial)?;
    append(root, ledger, Action::Offer, candidate)
}

/// Replays only a previously authenticated pending identity. The caller first
/// recovers its own process Job; an unfinished live attempt remains pending.
pub fn settle(root: &Path) -> io::Result<Selection> {
    let ledger = required(root)?;
    if let Some(candidate) = ledger.pending.clone() {
        match trial::route(root, &candidate.package, None)? {
            Route::Accepted => return append(root, ledger, Action::Activate, &candidate),
            Route::Previous => return append(root, ledger, Action::Reject, &candidate),
            _ => {}
        }
    }
    ledger.selection()
}

pub fn rollback(root: &Path, current: &Verified, previous: &Verified) -> io::Result<Selection> {
    let ledger = required(root)?;
    require(ledger.current.as_ref() == Some(current) && ledger.history.last() == Some(previous))?;
    require(trial::route(root, &previous.package, None)? == Route::Accepted)?;
    append(root, ledger, Action::Rollback, current)
}

#[cfg(test)]
#[path = "deployment_tests.rs"]
mod tests;
