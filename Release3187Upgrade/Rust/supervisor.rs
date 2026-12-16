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
    // The exclusive lease protects normal operation. This separate durable
    // intent also covers a supervisor crash before the child's PID is known.
    // Ambiguous starts require inspection, never automatic re-execution.
    let pending = root.join(selector::PENDING);
    let mut intent = std::fs::File::create_new(&pending).ok()?;
    writeln!(intent, "PNLAUNCH1 {PACKAGE} {nonce:032x}").ok()?;
    intent.sync_all().ok()?;
    drop(intent);
    let started = Command::new(slot.join("Pianino_Studio.exe"))
        .current_dir(slot)
        .arg("--ci")
        .env("LOCALAPPDATA", profile)
        .env("APPDATA", profile)
        .env("PIANINO_LIBRARY_DIR", library)
        .env("PIANINO_TRIAL", token)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(_) => {
            std::fs::remove_file(&pending).ok()?;
            return None;
        }
    };
    let pid = child.id();
    #[cfg(trial_fault)]
    {
        report(&format!("PENDING {pid}"))?;
        let mut signal = [0u8; 1];
        io::stdin().read_exact(&mut signal).ok()?;
    }
    let attempt = Attempt { pid, nonce };
    let record = |event| trial::route(root, PACKAGE, Some((attempt, event))).ok();
    if record(Event::Started) != Some(Route::Waiting) {
        let _ = child.wait();
        return None;
    }
    std::fs::remove_file(&pending).ok()?;
    let stdout = child.stdout.take()?;
    report(&format!("STARTED {pid}"))?;
    // Library opening is user-initiated. Read one bounded frame until the
    // real action or EOF. Idle time cannot invalidate a later receipt.
    let mut frame = Vec::new();
    let mut input = BufReader::new(stdout.take(161));
    let received = input.read_until(b'\n', &mut frame).is_ok();
    let expected = challenge.reply(pid);
    if received && frame == expected && child.try_wait().ok()?.is_none() {
        if record(Event::Ready) != Some(Route::Accepted) {
            return None;
        }
        report("ACCEPTED")?;
        child.wait().ok()?;
    } else {
        // EOF alone cannot convert a live process into a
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
