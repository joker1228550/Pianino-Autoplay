//! One private installation lease, bound to its exact user-data directory.
//! A launch intent remains present until the whole owned Job is inactive.
use crate::{process, signed, trial};
use std::{
    fs::{self, File},
    io::{self, Read},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::Path,
};
use trial::{Event, Route};

const PENDING: &str = "launch.pending";

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub struct Lease {
    _lock: File,
    _directories: Vec<File>,
}

fn read(root: &Path, name: &str, maximum: u64) -> io::Result<Option<String>> {
    let path = root.join(name);
    let file = match File::options()
        .read(true)
        .share_mode(1)
        .custom_flags(0x0020_0000)
        .open(path)
    {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        other => other?,
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > maximum {
        return Err(invalid());
    }
    let mut text = String::new();
    file.take(maximum + 1).read_to_string(&mut text)?;
    if text.len() as u64 != meta.len() {
        return Err(invalid());
    }
    Ok(Some(text))
}

pub fn lease(root: &Path, profile: &Path) -> io::Result<Lease> {
    let mut directories = signed::pin_directory(root).ok_or_else(invalid)?;
    directories.extend(signed::pin_directory(profile).ok_or_else(invalid)?);
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(0x0020_0000)
        .open(root.join("selection.lock"))?;
    let meta = lock.metadata()?;
    if !meta.is_file() || meta.len() != 0 || meta.file_attributes() & 0x400 != 0 {
        return Err(invalid());
    }
    let canonical = fs::canonicalize(profile)?;
    let raw: Vec<u8> = canonical
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect();
    let expected = format!("PNPROFILE1 {}\n", signed::hex(&raw).ok_or_else(invalid)?);
    match read(root, "profile.identity", 80)? {
        Some(value) if value == expected => {}
        Some(_) => return Err(invalid()),
        None => trial::publish_new(root, "profile.identity", expected.as_bytes())?,
    }
    Ok(Lease {
        _lock: lock,
        _directories: directories,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Trial,
    Accepted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pending {
    pub package: String,
    pub nonce: u128,
    pub kind: Kind,
}

impl Pending {
    fn frame(&self) -> String {
        format!(
            "PNLAUNCH2 {} {:032x} {:?}\n",
            self.package, self.nonce, self.kind
        )
    }

    fn parse(text: &str) -> io::Result<Self> {
        let fields: Vec<_> = text.split_ascii_whitespace().collect();
        let ["PNLAUNCH2", package, nonce, kind] = fields.as_slice() else {
            return Err(invalid());
        };
        let nonce = u128::from_str_radix(nonce, 16).map_err(|_| invalid())?;
        process::job_name(package, nonce)?;
        let kind = match *kind {
            "Trial" => Kind::Trial,
            "Accepted" => Kind::Accepted,
            _ => return Err(invalid()),
        };
        let value = Self {
            package: package.to_string(),
            nonce,
            kind,
        };
        if value.frame() != text {
            return Err(invalid());
        }
        Ok(value)
    }
}

pub fn pending(root: &Path) -> io::Result<Option<Pending>> {
    read(root, PENDING, 160)?
        .map(|text| Pending::parse(&text))
        .transpose()
}

pub fn begin(root: &Path, package: &str, nonce: u128, kind: Kind) -> io::Result<()> {
    process::job_name(package, nonce)?;
    let intent = Pending {
        package: package.to_owned(),
        nonce,
        kind,
    };
    trial::publish_new(root, PENDING, intent.frame().as_bytes())
}

/// Acquiring the journal lease proves that the previous supervisor is gone.
/// Its never-inherited Job handle has therefore closed. A still terminating
/// Job may remain observable: leave the intent intact until ActiveProcesses=0.
pub fn recover(root: &Path, package: &str) -> io::Result<Route> {
    let state = trial::route(root, package, None)?;
    let outstanding = trial::outstanding(root, package)?;
    let Some(intent) = pending(root)? else {
        return if outstanding.is_none() {
            Ok(state)
        } else {
            Err(invalid())
        };
    };
    if intent.package != package {
        return Err(invalid());
    }
    if process::job_active(package, intent.nonce)? {
        return Ok(Route::Waiting);
    }
    let route = match (intent.kind, outstanding) {
        (Kind::Trial, Some(attempt)) if attempt.nonce == intent.nonce => {
            // The exact private Job is now empty, so this cannot kill or
            // mistake a later unrelated process which reused its numeric PID.
            trial::route(root, package, Some((attempt, Event::EarlyExit)))?
        }
        (Kind::Trial, Some(_)) => return Err(invalid()),
        (Kind::Trial, None) => {
            if matches!(state, Route::Accepted | Route::Previous)
                && trial::last_attempt(root, package)?.is_none_or(|a| a.nonce != intent.nonce)
            {
                return Err(invalid());
            }
            // No Started record means the initial thread was never resumed.
            // No PID, fake receipt or extra failure is invented for that case.
            state
        }
        (Kind::Accepted, None) if state == Route::Accepted => state,
        _ => return Err(invalid()),
    };
    fs::remove_file(root.join(PENDING))?;
    Ok(route)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intent_cannot_reference_an_arbitrary_job_or_noncanonical_nonce() {
        let value = Pending {
            package: "a".repeat(64),
            nonce: 11,
            kind: Kind::Trial,
        };
        assert_eq!(Pending::parse(&value.frame()).unwrap(), value);
        for text in [
            value.frame().replace("PNLAUNCH2", "PNLAUNCH1"),
            value
                .frame()
                .replace("0000000000000000000000000000000b", "b"),
            value.frame().replace(
                "0000000000000000000000000000000b",
                "00000000000000000000000000000000",
            ),
            value.frame().replace("Trial", "Ready"),
            value.frame().replace('\n', "\r\n"),
            format!("{} arbitrary-job\n", value.frame().trim_end()),
        ] {
            assert!(Pending::parse(&text).is_err());
        }
    }

    #[test]
    fn lease_is_exclusive_and_a_journal_cannot_silently_switch_profiles() {
        let base = std::env::temp_dir().join(format!("pn-current-lease-{}", std::process::id()));
        let root = base.join("journal");
        let profile = base.join("profile");
        let other = base.join("other");
        for directory in [&root, &profile, &other] {
            fs::create_dir_all(directory).unwrap();
        }
        let first = lease(&root, &profile).unwrap();
        assert!(lease(&root, &profile).is_err());
        drop(first);
        assert!(lease(&root, &other).is_err());
        let again = lease(&root, &profile).unwrap();
        let package = "b".repeat(64);
        let nonce = u128::from(std::process::id()) + 1;
        begin(&root, &package, nonce, Kind::Trial).unwrap();
        assert!(recover(&root, &"c".repeat(64)).is_err());
        assert!(pending(&root).unwrap().is_some());
        // No child has been created: recovery must not invent a Started or
        // Ready record, and the caller may explicitly launch its first trial.
        assert_eq!(recover(&root, &package).unwrap(), Route::Trial);
        assert!(pending(&root).unwrap().is_none());
        assert_eq!(trial::last_attempt(&root, &package).unwrap(), None);
        drop(again);
        fs::remove_dir_all(base).unwrap();
    }
}
