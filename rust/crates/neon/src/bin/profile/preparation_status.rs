//! Read-only diagnosis of a single explicitly named migration attempt.
//! The presence of a receipt is not proof of readiness or permission to use
//! a profile. Never delete, repair or resume a previous output here.
use super::{
    destination, draft_archive, first_start, hex, native, probe, publication, recovery_offer,
    revision_check,
};
use crate::{State, checked_path, state, verify};
use pianino_midi::project_file::sha256;
use std::path::Path;

#[derive(Clone, Copy)]
enum Kind {
    Candidate,
    Native,
    FirstStart,
    Recovery,
    Draft,
    Applied,
}

impl Kind {
    fn parse(value: &str) -> Result<Self, &'static str> {
        Ok(match value {
            "candidate" => Self::Candidate,
            "native" => Self::Native,
            "first-start" => Self::FirstStart,
            "recovery" => Self::Recovery,
            "draft" => Self::Draft,
            "applied" => Self::Applied,
            _ => return Err("Неизвестный тип попытки переноса."),
        })
    }

    fn marker(self) -> &'static str {
        match self {
            Self::Candidate => "candidate.manifest",
            Self::Native => "native.manifest",
            Self::FirstStart => "first-start.manifest",
            Self::Recovery => "recovery.manifest",
            Self::Draft => "draft.manifest",
            Self::Applied => publication::APPLIED,
        }
    }

    fn limit(self) -> u64 {
        match self {
            Self::Candidate => 16 * 1024 * 1024,
            Self::Draft => draft_archive::MANIFEST_LIMIT,
            Self::Applied => 16 * 1024,
            _ => 4096,
        }
    }

    fn verify(self, path: &Path, expected: &str) -> bool {
        match self {
            Self::Candidate => revision_check::check(path, expected).is_ok(),
            Self::Native => native::check(path, expected).is_ok(),
            Self::FirstStart => first_start::check(path, expected).is_ok(),
            Self::Recovery => recovery_offer::check(path, expected).is_ok(),
            Self::Draft => draft_archive::check(path, expected).is_ok(),
            Self::Applied => false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Status {
    code: &'static str,
    pending: Option<u64>,
    receipt: Option<(u64, [u8; 32])>,
}

impl Status {
    fn new(code: &'static str) -> Self {
        Self {
            code,
            pending: None,
            receipt: None,
        }
    }
}

fn inspect(path: &Path, kind: Kind, expected: Option<[u8; 32]>) -> Status {
    match state(path) {
        State::Missing => return Status::new("missing"),
        State::Directory => (),
        _ => return Status::new("blocked"),
    }
    let Ok(root) = destination::Directory::acquire(path) else {
        return Status::new("blocked");
    };
    let marker = path.join(kind.marker());
    let pending = path.join(format!("{}.pending", kind.marker()));
    let mut result = Status::new("incomplete");
    let p = state(&pending);
    let m = state(&marker);
    match p {
        State::File(size) => {
            result.pending = Some(size);
            result.code = if m == State::Missing {
                "pending"
            } else {
                "conflict"
            };
        }
        State::Missing => (),
        _ => return Status::new("blocked"),
    }
    if m == State::Missing {
        if root.check().is_err() {
            return Status::new("blocked");
        }
        return result;
    }
    let entry = probe(marker, "preparation-receipt");
    let Ok(bytes) = verify::read_stable_limited(&entry, kind.limit()) else {
        result.code = "needs-review";
        return result;
    };
    let digest = sha256(&bytes);
    result.receipt = Some((bytes.len() as u64, digest));
    if p != State::Missing {
        return result;
    }
    result.code = match expected {
        None => "unconfirmed",
        Some(expected) if digest != expected => "receipt-mismatch",
        Some(_) if matches!(kind, Kind::Applied) => "source-verification-required",
        Some(_) if kind.verify(path, &hex(&digest)) => "verified-initial",
        Some(_) => "needs-review",
    };
    if root.check().is_err()
        || state(&pending) != State::Missing
        || verify::read_stable_limited(&entry, kind.limit()).as_deref() != Ok(bytes.as_slice())
    {
        result.code = "needs-review";
    }
    result
}

/// A redacted diagnostic section. No receipt or path identifiers leave
/// the selected attempt. Without external confirmation no marker is trusted.
pub(super) fn diagnostic_summary(path: &Path) -> Result<String, String> {
    use std::fmt::Write as _;
    checked_path(path)?;
    let mut report = String::from("origin=explicit-preparation-root\n");
    for kind in [
        Kind::Candidate,
        Kind::Native,
        Kind::FirstStart,
        Kind::Recovery,
        Kind::Draft,
        Kind::Applied,
    ] {
        let status = inspect(path, kind, None);
        writeln!(
            report,
            "kind={};status={};pending-bytes={}",
            kind.marker(),
            status.code,
            status.pending.unwrap_or(0)
        )
        .unwrap();
    }
    Ok(report)
}

/// A successful report means the diagnostic ran, not that migration passed.
/// Only an independent --check command can authorize an initial-copy gate.
pub(super) fn report(path: &Path, kind: &str, expected: &str) -> Result<(), String> {
    checked_path(path)?;
    let kind = Kind::parse(kind)?;
    let expected = if expected == "-" {
        None
    } else {
        Some(revision_check::hash(expected)?)
    };
    let status = inspect(path, kind, expected);
    println!("PIANINO-PREPARATION-STATUS-1");
    println!("marker={}", kind.marker());
    println!("status={}", status.code);
    if let Some(size) = status.pending {
        println!("pending.bytes={size}");
    }
    if let Some((size, digest)) = status.receipt {
        println!("receipt.bytes={size}");
        println!("receipt.sha256={}", hex(&digest));
    }
    println!("activation=none");
    println!("resume=never");
    println!("writes=none");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_never_adopt_an_unconfirmed_or_partial_receipt() {
        let root = std::env::temp_dir().join(format!("pn-status-{}", std::process::id()));
        let kind = Kind::FirstStart;
        assert_eq!(inspect(&root, kind, None).code, "missing");
        std::fs::create_dir(&root).unwrap();
        assert_eq!(inspect(&root, kind, None).code, "incomplete");
        let pending = root.join("first-start.manifest.pending");
        let final_path = root.join(kind.marker());
        std::fs::write(&pending, b"partial").unwrap();
        assert_eq!(inspect(&root, kind, None).code, "pending");
        std::fs::write(&final_path, b"not a receipt").unwrap();
        assert_eq!(inspect(&root, kind, None).code, "conflict");
        std::fs::remove_file(&pending).unwrap();
        assert_eq!(inspect(&root, kind, None).code, "unconfirmed");
        assert_eq!(inspect(&root, kind, Some([0; 32])).code, "receipt-mismatch");
        let digest = sha256(b"not a receipt");
        assert_eq!(inspect(&root, kind, Some(digest)).code, "needs-review");
        assert_eq!(std::fs::read(&final_path).unwrap(), b"not a receipt");
        std::fs::remove_dir_all(root).unwrap();
    }
}
