//! PNUP4 restart ledger. Historical PNTRIAL1 frame bytes remain strict.
//! Final records are published only after the complete bytes are synced.
//! Restart policy for a verified local Rust candidate. The caller owns the
//! exclusive installation lock and a private state directory, verifies the
//! channel, signature and package before selection, and monitors the child.
//! Never consider elapsed time, window creation or file presence a receipt.
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Trial,
    Waiting,
    RetryManually,
    Previous,
    Accepted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Event {
    Started,
    EarlyExit,
    Ready,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Attempt {
    pub pid: u32,
    pub nonce: u128,
}

#[derive(Default)]
struct Ledger {
    attempts: Vec<Attempt>,
    outstanding: bool,
    accepted: bool,
}

fn ensure(condition: bool) -> io::Result<()> {
    if condition {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

impl Ledger {
    fn route(&self) -> Route {
        if self.accepted {
            Route::Accepted
        } else if self.outstanding {
            Route::Waiting
        } else {
            match self.attempts.len() {
                0 => Route::Trial,
                1 => Route::RetryManually,
                _ => Route::Previous,
            }
        }
    }

    fn step(&mut self, attempt: Attempt, event: Event) -> io::Result<()> {
        ensure(attempt.pid != 0 && attempt.nonce != 0)?;
        match event {
            Event::Started => {
                ensure(matches!(self.route(), Route::Trial | Route::RetryManually))?;
                ensure(!self.attempts.iter().any(|a| a.nonce == attempt.nonce))?;
                self.attempts.push(attempt);
                self.outstanding = true;
            }
            Event::EarlyExit | Event::Ready => {
                ensure(self.outstanding && self.attempts.last() == Some(&attempt))?;
                self.outstanding = false;
                self.accepted = event == Event::Ready;
            }
        }
        Ok(())
    }
}

fn frame(sha: &str, seq: usize, attempt: Attempt, event: Event) -> String {
    format!(
        "PNTRIAL1 {sha} {seq} {} {:032x} {event:?}\n",
        attempt.pid, attempt.nonce
    )
}

fn safe(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

/// One bounded journal per package digest, outside both application slots.
/// Entries are immutable. A torn record disables automatic selection until
/// recovery rather than making the candidate fresh. The supervisor refuses
/// a launch on errors; it does not silently start A. Ready requires a verified
/// in-process handshake at the caller.
pub fn route(root: &Path, sha: &str, event: Option<(Attempt, Event)>) -> io::Result<Route> {
    let (mut ledger, count) = load(root, sha)?;
    if let Some((attempt, kind)) = event {
        ledger.step(attempt, kind)?;
        publish_new(
            root,
            &format!("{sha}.{count}.trial"),
            frame(sha, count, attempt, kind).as_bytes(),
        )?;
    }
    Ok(ledger.route())
}

/// A staged record cannot become a torn final journal entry after the helper
/// is interrupted. The caller holds the exclusive journal lease throughout.
pub fn publish_new(root: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    ensure(!name.is_empty() && !name.contains(['/', '\\', ':']) && name != "." && name != "..")?;
    let target = root.join(name);
    match fs::symlink_metadata(&target) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(io::ErrorKind::AlreadyExists.into()),
    }
    for index in 0..128 {
        let temporary = root.join(format!("current-{}-{index}.pending", std::process::id()));
        let mut file = match File::create_new(&temporary) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            other => other?,
        };
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        let mut observed = Vec::new();
        File::open(&temporary)?
            .take(bytes.len() as u64 + 1)
            .read_to_end(&mut observed)?;
        ensure(observed == bytes)?;
        fs::rename(&temporary, &target)?;
        return Ok(());
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

pub fn outstanding(root: &Path, sha: &str) -> io::Result<Option<Attempt>> {
    let (ledger, _) = load(root, sha)?;
    Ok(ledger.outstanding.then(|| *ledger.attempts.last().unwrap()))
}

pub fn last_attempt(root: &Path, sha: &str) -> io::Result<Option<Attempt>> {
    let (ledger, _) = load(root, sha)?;
    Ok(ledger.attempts.last().copied())
}

/// Called under the same exclusive lease as route. Only a confirmed exit
/// may close an abandoned attempt. A lost receipt cannot authorize B.
pub fn recover(
    root: &Path,
    sha: &str,
    exited: impl FnOnce(u32) -> io::Result<bool>,
) -> io::Result<Route> {
    let (ledger, _) = load(root, sha)?;
    if ledger.outstanding {
        let attempt = *ledger.attempts.last().ok_or(io::ErrorKind::InvalidData)?;
        if exited(attempt.pid)? {
            return route(root, sha, Some((attempt, Event::EarlyExit)));
        }
    }
    Ok(ledger.route())
}

fn load(root: &Path, sha: &str) -> io::Result<(Ledger, usize)> {
    let hex = |b: u8| b.is_ascii_hexdigit() && !b.is_ascii_uppercase();
    ensure(sha.len() == 64 && sha.bytes().all(hex))?;
    let dir = fs::symlink_metadata(root)?;
    ensure(dir.is_dir() && safe(&dir))?;
    let path = |n: usize| root.join(format!("{sha}.{n}.trial"));
    let mut ledger = Ledger::default();
    let mut count = 0;
    for seq in 0..=4 {
        let file = path(seq);
        let meta = match fs::symlink_metadata(&file) {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        ensure(seq == count && seq < 4 && safe(&meta) && meta.is_file() && meta.len() <= 160)?;
        let mut line = String::new();
        File::open(file)?.take(161).read_to_string(&mut line)?;
        let fields: Vec<_> = line.split_ascii_whitespace().collect();
        ensure(fields.len() == 6)?;
        let attempt = Attempt {
            pid: fields[3].parse().map_err(|_| io::ErrorKind::InvalidData)?,
            nonce: u128::from_str_radix(fields[4], 16).map_err(|_| io::ErrorKind::InvalidData)?,
        };
        let kind = match fields[5] {
            "Started" => Event::Started,
            "EarlyExit" => Event::EarlyExit,
            "Ready" => Event::Ready,
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        ensure(line == frame(sha, seq, attempt, kind))?;
        ledger.step(attempt, kind)?;
        count += 1;
    }
    Ok((ledger, count))
}

#[test]
fn only_a_matched_handshake_can_commit() {
    let a = Attempt { pid: 1, nonce: 2 };
    let b = Attempt { pid: 1, nonce: 3 };
    let mut ledger = Ledger::default();
    assert!(ledger.step(a, Event::Ready).is_err());
    ledger.step(a, Event::Started).unwrap();
    assert!(ledger.step(b, Event::Ready).is_err());
    assert_eq!(ledger.route(), Route::Waiting);
    ledger.step(a, Event::EarlyExit).unwrap();
    assert!(ledger.step(a, Event::Started).is_err());
    ledger.step(b, Event::Started).unwrap();
    assert!(ledger.step(a, Event::Ready).is_err());
    ledger.step(b, Event::Ready).unwrap();
    assert_eq!(ledger.route(), Route::Accepted);
    assert!(ledger.step(b, Event::EarlyExit).is_err());
    assert!(ledger.step(b, Event::Ready).is_err());
}

#[test]
fn uncertain_process_status_does_not_modify_the_journal() {
    let dir = std::env::temp_dir().join(format!("pn-orphan-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let hash = "f".repeat(64);
    let attempt = Attempt { pid: 42, nonce: 19 };
    route(&dir, &hash, Some((attempt, Event::Started))).unwrap();
    let error = recover(&dir, &hash, |pid| {
        assert_eq!(pid, 42);
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert_eq!(error.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    let alive = recover(&dir, &hash, |_| Ok(false)).unwrap();
    assert_eq!(alive, Route::Waiting);
    let gone = recover(&dir, &hash, |_| Ok(true)).unwrap();
    assert_eq!(gone, Route::RetryManually);
    let repeated = recover(&dir, &hash, |_| panic!()).unwrap();
    assert_eq!(repeated, gone);
    for n in 0..2 {
        fs::remove_file(dir.join(format!("{hash}.{n}.trial"))).unwrap();
    }
    fs::remove_dir(dir).unwrap();
}

#[test]
fn abandoned_staging_bytes_do_not_turn_into_a_receipt_or_consume_an_attempt() {
    let root = std::env::temp_dir().join(format!("pn-current-stage-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    fs::write(
        root.join(format!("current-{}-0.pending", std::process::id())),
        b"PNTRI",
    )
    .unwrap();
    let sha = "a".repeat(64);
    let attempt = Attempt { pid: 51, nonce: 52 };
    assert_eq!(route(&root, &sha, None).unwrap(), Route::Trial);
    assert_eq!(outstanding(&root, &sha).unwrap(), None);
    assert_eq!(
        route(&root, &sha, Some((attempt, Event::Started))).unwrap(),
        Route::Waiting
    );
    assert_eq!(outstanding(&root, &sha).unwrap(), Some(attempt));
    assert_eq!(last_attempt(&root, &sha).unwrap(), Some(attempt));
    let final_file = root.join(format!("{sha}.0.trial"));
    let recorded = fs::read(&final_file).unwrap();
    assert!(publish_new(&root, &format!("{sha}.0.trial"), b"replacement").is_err());
    assert_eq!(fs::read(final_file).unwrap(), recorded);
    assert_eq!(
        recover(&root, &sha, |_| Ok(true)).unwrap(),
        Route::RetryManually
    );
    assert_eq!(outstanding(&root, &sha).unwrap(), None);
    assert_eq!(last_attempt(&root, &sha).unwrap(), Some(attempt));
    fs::remove_dir_all(root).unwrap();
}
