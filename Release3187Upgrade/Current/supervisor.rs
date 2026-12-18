//! Internal-test PNUP4 launcher, never a production publisher/installer.
//! Compile with PN_CURRENT_ANCHOR = SHA256(the test RSA3072 modulus).
//! The trust anchor is not obtained from a candidate, signature or child.
//!
//! Single: first|manual-retry|run-accepted|recover JOURNAL PROFILE SLOT
//!         PUBLIC MANIFEST SIGNATURE PORTABLE FLOOR
//! Pair: select|rollback|launch-selected JOURNAL PROFILE PUBLIC
//!       A_SLOT A_MANIFEST A_SIGNATURE A_PORTABLE
//!       B_SLOT B_MANIFEST B_SIGNATURE B_PORTABLE
//!
//! Only an explicit Home -> My Music action in the real app emits PNREADY1.
//! current_native_proof adds --ci solely to a separate instrumented helper;
//! current_trial_fault adds owned-process interruption points, never shipped.

#[cfg(windows)]
mod journal;
#[cfg(windows)]
#[path = "../Rust/liveness.rs"]
mod liveness;
#[cfg(not(windows))]
mod manifest;
#[cfg(windows)]
mod process;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "../Rust/selector.rs"]
mod selector;
#[cfg(windows)]
#[allow(dead_code)]
mod signed;
mod trial;
#[path = "../../rust/crates/neon/src/trial_receipt.rs"]
mod trial_receipt;

#[cfg(windows)]
mod native {
    use super::{journal, process, selector, signed, trial, trial_receipt};
    use std::{
        fs::File,
        io::{self, Write},
        path::Path,
        time::{Duration, Instant},
    };
    use trial::{Attempt, Event, Route};
    const ANCHOR: &str = env!("PN_CURRENT_ANCHOR");

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(algorithm: usize, buffer: *mut u8, length: u32, flags: u32) -> i32;
    }

    fn bad() -> io::Error {
        io::ErrorKind::InvalidData.into()
    }
    fn require(value: bool) -> io::Result<()> {
        if value { Ok(()) } else { Err(bad()) }
    }

    fn nonce() -> io::Result<u128> {
        let mut bytes = [0_u8; 16];
        // SAFETY: the system-preferred provider writes exactly this buffer.
        let status = unsafe { BCryptGenRandom(0, bytes.as_mut_ptr(), 16, 2) };
        let value = u128::from_le_bytes(bytes);
        require(status >= 0 && value != 0)?;
        Ok(value)
    }

    fn report(text: &str) -> io::Result<()> {
        let mut out = io::stdout().lock();
        writeln!(out, "{text}")?;
        out.flush()
    }

    fn boundary(phase: &str, pid: u32) -> io::Result<()> {
        #[cfg(current_trial_fault)]
        if std::env::var("PN_CURRENT_STOP").as_deref() == Ok(phase) {
            use std::io::Read;
            report(&format!("PAUSED {phase} {pid}"))?;
            let mut signal = [0_u8; 1];
            io::stdin().read_exact(&mut signal)?;
            require(signal == [1])?;
        }
        let _ = (phase, pid);
        Ok(())
    }

    fn verify(
        public: &str,
        slot: &str,
        manifest: &str,
        signature: &str,
        portable: &str,
        floor: &str,
    ) -> io::Result<(signed::Verified, Vec<File>)> {
        let fields = [ANCHOR, public, manifest, signature, portable, floor].map(str::to_owned);
        signed::pinned(&fields, slot).ok_or_else(bad)
    }

    fn separate(slot: &Path, root: &Path, profile: &Path) -> io::Result<()> {
        let slot = std::fs::canonicalize(slot)?;
        let root = std::fs::canonicalize(root)?;
        let profile = std::fs::canonicalize(profile)?;
        require(
            !slot.starts_with(&profile)
                && !profile.starts_with(&slot)
                && !slot.starts_with(&root)
                && !root.starts_with(&slot),
        )
    }

    // Observe actual Job completion, not an arbitrary grace period. A Job
    // which remains active stays pending and blocks the next launch.
    fn completed(root: &Path, package: &str) -> io::Result<Route> {
        let until = Instant::now() + Duration::from_secs(2);
        loop {
            let route = journal::recover(root, package)?;
            if route != Route::Waiting {
                return Ok(route);
            }
            if Instant::now() >= until {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn launch(
        root: &Path,
        profile: &Path,
        slot: &Path,
        verified: &signed::Verified,
        trial_start: bool,
    ) -> io::Result<()> {
        let package = &verified.package;
        let nonce = nonce()?;
        let token = format!("{package}:{nonce:032x}");
        let challenge = trial_receipt::Challenge::parse(&token).ok_or_else(bad)?;
        let kind = if trial_start {
            journal::Kind::Trial
        } else {
            journal::Kind::Accepted
        };
        journal::begin(root, package, nonce, kind)?;
        let mut child = process::Process::suspended(
            &slot.join("Pianino_Studio.exe"),
            profile,
            trial_start.then_some(token.as_str()),
            package,
            nonce,
        )?;
        boundary("prepid", child.pid())?;
        let attempt = Attempt {
            pid: child.pid(),
            nonce,
        };
        if trial_start {
            require(
                trial::route(root, package, Some((attempt, Event::Started)))? == Route::Waiting,
            )?;
        }
        boundary("recorded", child.pid())?;
        child.resume()?;
        report(&format!("STARTED {}", child.pid()))?;
        boundary("resumed", child.pid())?;
        let status = if trial_start {
            let frame = child.frame()?;
            if frame == challenge.reply(child.pid()) && child.try_wait()?.is_none() {
                require(
                    trial::route(root, package, Some((attempt, Event::Ready)))? == Route::Accepted,
                )?;
                // Echo the actual pipe bytes, not an expected/generated frame.
                let mut out = io::stdout().lock();
                out.write_all(&frame)?;
                out.flush()?;
                drop(out);
                report("ACCEPTED")?;
                let (status, extra) = child.finish()?;
                require(extra.is_empty())?;
                status
            } else {
                let status = child.wait()?;
                let route = trial::route(root, package, Some((attempt, Event::EarlyExit)))?;
                report(&format!("{route:?}"))?;
                status
            }
        } else {
            let (status, extra) = child.finish()?;
            require(extra.is_empty())?;
            status
        };
        completed(root, package)?;
        report(&format!("EXIT {}", status.code().unwrap_or(-1)))
    }

    fn single(args: &[String]) -> io::Result<()> {
        let [
            mode,
            journal,
            profile,
            slot,
            public,
            manifest,
            signature,
            portable,
            floor,
        ] = args
        else {
            return Err(bad());
        };
        require(matches!(
            mode.as_str(),
            "first" | "manual-retry" | "run-accepted" | "recover"
        ))?;
        let (verified, _pins) = verify(public, slot, manifest, signature, portable, floor)?;
        let (root, profile, slot) = (Path::new(journal), Path::new(profile), Path::new(slot));
        separate(slot, root, profile)?;
        let _lease = journal::lease(root, profile)?;
        report(&verified.receipt())?;
        let state = journal::recover(root, &verified.package)?;
        if mode == "recover" {
            return report(&format!("{state:?}"));
        }
        if mode == "run-accepted" {
            // Once an A/B selection exists, all ordinary starts must pass
            // through launch-selected. A direct single-slot launch must not
            // bypass a durable rollback to A.
            for name in ["selection", "rollback"] {
                match std::fs::symlink_metadata(root.join(name)) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    _ => return Err(bad()),
                }
            }
        }
        require(matches!(
            (mode.as_str(), state),
            ("first", Route::Trial)
                | ("manual-retry", Route::RetryManually)
                | ("run-accepted", Route::Accepted)
        ))?;
        launch(root, profile, slot, &verified, mode != "run-accepted")
    }

    fn pair(args: &[String]) -> io::Result<()> {
        let [
            mode,
            journal,
            profile,
            public,
            a_slot,
            a_manifest,
            a_signature,
            a_zip,
            b_slot,
            b_manifest,
            b_signature,
            b_zip,
        ] = args
        else {
            return Err(bad());
        };
        require(matches!(
            mode.as_str(),
            "select" | "rollback" | "launch-selected"
        ))?;
        let (a, _a_pins) = verify(public, a_slot, a_manifest, a_signature, a_zip, "0")?;
        let (b, _b_pins) = verify(
            public,
            b_slot,
            b_manifest,
            b_signature,
            b_zip,
            &a.sequence.to_string(),
        )?;
        require(a.package != b.package)?;
        let (root, profile) = (Path::new(journal), Path::new(profile));
        separate(Path::new(a_slot), root, profile)?;
        separate(Path::new(b_slot), root, profile)?;
        let _lease = journal::lease(root, profile)?;
        report(&a.receipt())?;
        report(&b.receipt())?;
        if let Some(pending) = journal::pending(root)? {
            require(pending.package == a.package || pending.package == b.package)?;
            if journal::recover(root, &pending.package)? == Route::Waiting {
                return report("Waiting");
            }
        }
        require(journal::recover(root, &a.package)? == Route::Accepted)?;
        journal::recover(root, &b.package)?;
        let selection = selector::select(root, &a.package, &b.package, mode == "rollback")?;
        let (slot, verified) = match selection {
            "A" => (a_slot, &a),
            "B" => (b_slot, &b),
            _ => return Err(bad()),
        };
        report(&format!("SELECTED {selection} {}", verified.package))?;
        if mode == "launch-selected" {
            launch(root, profile, Path::new(slot), verified, false)?;
        }
        Ok(())
    }

    pub fn run(args: &[String]) -> io::Result<()> {
        match args.len() {
            9 => single(args),
            12 => pair(args),
            _ => Err(bad()),
        }
    }
}

#[cfg(windows)]
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Err(error) = native::run(&args) {
        eprintln!("PNUP4 refused: {error}");
        std::process::exit(3);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("PNUP4 native launcher requires Windows 10 or later.");
    std::process::exit(3);
}
