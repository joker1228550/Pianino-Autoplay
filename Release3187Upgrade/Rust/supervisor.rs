//! Internal PNUP3 test channel only. Both trust pins are supplied when the
//! test runner builds this executable, never by a slot or its child.
mod liveness;
#[allow(dead_code)]
mod selector;
#[allow(dead_code)]
mod signed;
mod trial;
#[path = "../../rust/crates/neon/src/trial_receipt.rs"]
mod trial_receipt;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use trial::{Attempt, Event, Route};

const PACKAGE: &str = env!("PN_TEST_DIGEST");
const ANCHOR: &str = env!("PN_INTERNAL_ANCHOR");

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(algorithm: usize, buffer: *mut u8, length: u32, flags: u32) -> i32;
}

fn nonce() -> Option<u128> {
    let mut buf = [0; 16];
    // SAFETY: the system-preferred RNG takes a null provider and writes at
    // most the specified number of bytes into the live stack allocation.
    let status = unsafe { BCryptGenRandom(0, buf.as_mut_ptr(), 16, 2) };
    let value = u128::from_le_bytes(buf);
    (status >= 0 && value != 0).then_some(value)
}

fn report(line: &str) -> Option<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{line}").ok()?;
    out.flush().ok()
}

fn run(args: &[String]) -> Option<()> {
    let [
        mode,
        journal,
        profile,
        folder,
        public,
        manifest,
        signature,
        archive,
    ] = args
    else {
        return None;
    };
    let root = Path::new(journal);
    let profile = Path::new(profile);
    let slot = Path::new(folder);
    if !root.is_absolute() || !profile.is_absolute() || !slot.is_absolute() {
        return None;
    }
    let _lease = selector::lease(root).ok()?;
    let state = trial::recover(root, PACKAGE, liveness::exited).ok()?;
    match (mode.as_str(), state) {
        ("first", Route::Trial) | ("manual-retry", Route::RetryManually) => {}
        _ => return None,
    }
    let fields = [
        ANCHOR.to_owned(),
        public.clone(),
        manifest.clone(),
        signature.clone(),
        archive.clone(),
        "2".to_owned(),
    ];
    let (receipt, _locks) = signed::pinned(&fields, folder)?;
    if !receipt.starts_with("VERIFIED 3 ") || !receipt.ends_with(&format!(" {PACKAGE}")) {
        return None;
    }
    let nonce = nonce()?;
    let token = format!("{PACKAGE}:{nonce:032x}");
    let challenge = trial_receipt::Challenge::parse(&token)?;
    let library = profile.join("PianinoStudio/NeonPreview/Music");
    let mut child = Command::new(slot.join("Pianino_Studio.exe"))
        .current_dir(slot)
        .arg("--ci")
        .env("LOCALAPPDATA", profile)
        .env("APPDATA", profile)
        .env("PIANINO_LIBRARY_DIR", library)
        .env("PIANINO_TRIAL", token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let pid = child.id();
    let attempt = Attempt { pid, nonce };
    let record = |event| trial::route(root, PACKAGE, Some((attempt, event))).ok();
    if record(Event::Started) != Some(Route::Waiting) {
        let _ = child.wait();
        return None;
    }
    let stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut frame = Vec::new();
        let mut input = BufReader::new(stdout.take(161));
        if input.read_until(b'\n', &mut frame).is_ok() {
            let _ = tx.send(frame);
        }
    });
    report(&format!("STARTED {pid}"))?;
    // Only the handle returned by spawn can establish whether this child
    // exited. No PID supplied by the caller can acknowledge a trial.
    let frame = rx.recv_timeout(Duration::from_secs(30)).ok();
    let expected = challenge.reply(pid);
    if frame.as_deref() == Some(expected.as_slice()) && child.try_wait().ok()?.is_none() {
        if record(Event::Ready) != Some(Route::Accepted) {
            return None;
        }
        report("ACCEPTED")?;
        child.wait().ok()?;
    } else {
        // EOF alone (or a timeout) cannot convert a live process into a
        // failed one. Keep the lease until the actual process closes.
        child.wait().ok()?;
        report(&format!("{:?}", record(Event::EarlyExit)?))?;
    }
    Some(())
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if run(&args).is_none() {
        std::process::exit(3);
    }
}
