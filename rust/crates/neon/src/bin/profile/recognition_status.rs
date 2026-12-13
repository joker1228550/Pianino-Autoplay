//! Redacted inspection of the pinned 3.18.7 recognition queue DTO.
//! Do not initialize a legacy worker, trust serialized paths, or silently
//! choose a backup. Counts describe recorded states, not a live worker.
use super::{destination, probe};
use crate::{State, checked_path, state, verify};
use pianino_midi::{legacy::JsonReader, project_file::sha256};
use std::{collections::BTreeSet, fmt::Write as _, path::Path};

const LIMIT: u64 = 4 * 1024 * 1024;
const BAD: &str = "Некорректная история распознавания.";
const STATES: [&str; 10] = [
    "queued",
    "preparing",
    "downloading",
    "recognizing",
    "finalizing",
    "ready",
    "no-notes",
    "failed",
    "cancelled",
    "interrupted",
];

pub(super) fn guid(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) fn text(bytes: &[u8]) -> Result<&str, &'static str> {
    std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).map_err(|_| BAD)
}

fn engine(reader: &mut JsonReader<'_>) -> Result<usize, &'static str> {
    match reader.string()?.as_ref() {
        "basic-pitch" => Ok(0),
        "dettato" => Ok(1),
        _ => Err(BAD),
    }
}

#[derive(Default)]
struct Summary {
    states: [usize; 10],
    engines: [usize; 2],
    missing_result: usize,
    ready_unverified: usize,
    attempts: u64,
}

fn parse(bytes: &[u8], root: &Path) -> Result<Summary, &'static str> {
    let mut result = Summary::default();
    let mut ids = BTreeSet::new();
    let mut reader = JsonReader::new(text(bytes)?);
    reader.object(&["Version", "Jobs"], |r, field| {
        match field {
            "Version" if r.number()? == "1" => (),
            "Version" => return Err(BAD),
            "Jobs" => r.array(|r| {
                if ids.len() >= 128 {
                    return Err(BAD);
                }
                let mut id = String::new();
                let mut status = 0usize;
                let mut attempt = 0u64;
                let mut mode = 0usize;
                let mut projection = false;
                r.object(&["Id", "State", "Attempt"], |r, field| {
                    match field {
                        "Id" => id = r.string()?.to_ascii_lowercase(),
                        "State" => status = r.number()?.parse().map_err(|_| BAD)?,
                        "Attempt" => attempt = r.number()?.parse().map_err(|_| BAD)?,
                        "UsesPianoProjection" => projection = r.boolean()?,
                        "NoteCount" => {
                            if r.number()?.parse::<u64>().map_err(|_| BAD)? > 2_000_000 {
                                return Err(BAD);
                            }
                        }
                        "Options" => {
                            if !r.null() {
                                r.object(&[], |r, field| {
                                    if field == "AnalysisEngine" {
                                        mode = engine(r)?;
                                    } else {
                                        r.skip(0)?;
                                    }
                                    Ok(())
                                })?;
                            }
                        }
                        _ => r.skip(0)?,
                    }
                    Ok(())
                })?;
                if !guid(&id)
                    || status >= STATES.len()
                    || attempt > 1_000_000
                    || (projection && mode != 1)
                    || !ids.insert(id.clone())
                {
                    return Err(BAD);
                }
                result.states[status] += 1;
                result.engines[mode] += 1;
                result.attempts += attempt;
                if status == 5 {
                    // Only canonical result names; the serialized paths are
                    // private and never dereferenced or exported.
                    let dir = root.join("results").join(id);
                    let present = |name| matches!(state(&dir.join(name)), State::File(n) if n > 0);
                    if present("transcription.mid") && (!projection || present("studio.mid")) {
                        result.ready_unverified += 1;
                    } else {
                        result.missing_result += 1;
                    }
                }
                Ok(())
            })?,
            _ => r.skip(0)?,
        }
        Ok(())
    })?;
    reader.finish()?;
    Ok(result)
}

pub(super) struct Inspection {
    pub text: String,
    pub binding: Vec<u8>,
}

pub(super) fn inspect(root: &Path) -> Result<Inspection, String> {
    checked_path(root)?;
    let guard = destination::Directory::acquire(root)?;
    let mut text = String::from("PIANINO-LEGACY-RECOGNITION-STATUS-1\norigin=legacy-queue-v1\n");
    let mut binding = Vec::new();
    for (name, role) in [("queue.json", "primary"), ("queue.json.bak", "backup")] {
        let path = root.join(name);
        writeln!(text, "copy={role}").unwrap();
        match state(&path) {
            State::Missing => {
                text.push_str("status=missing\n");
                binding.push(0);
            }
            State::File(size) if size <= LIMIT => {
                if let Ok(bytes) =
                    verify::read_stable_limited(&probe(path, "recognition-queue"), LIMIT)
                {
                    binding.push(1);
                    binding.extend(sha256(&bytes));
                    if let Ok(summary) = parse(&bytes, root) {
                        text.push_str("status=parsed-summary-only\n");
                        for (name, count) in STATES.into_iter().zip(summary.states) {
                            writeln!(text, "{name}={count}").unwrap();
                        }
                        writeln!(
                            text,
                            "basic-pitch={}\ndettato={}\nattempts={}\nready-result-unverified={}\nready-result-missing={}",
                            summary.engines[0], summary.engines[1], summary.attempts,
                            summary.ready_unverified, summary.missing_result
                        ).unwrap();
                    } else {
                        text.push_str("status=needs-review\n");
                    }
                } else {
                    text.push_str("status=busy-or-unavailable\n");
                    binding.push(2);
                }
            }
            _ => {
                text.push_str("status=blocked-or-oversized\n");
                binding.push(3);
            }
        }
        guard.check()?;
    }
    let lock = root.join("queue.lock");
    let lease = match state(&lock) {
        State::Missing => "missing",
        State::File(0) if verify::read_stable_limited(&probe(lock, "queue-lease"), 0).is_ok() => {
            "readable-not-proof-of-idle"
        }
        _ => "busy-or-unavailable",
    };
    writeln!(
        text,
        "lease={lease}\nlive-worker=not-observed\nbackup-selection=none\nwrites=none"
    )
    .unwrap();
    Ok(Inspection { text, binding })
}

pub(super) fn report(root: &Path) -> Result<(), String> {
    print!("{}", inspect(root)?.text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enum_and_projection_are_bounded_and_private_paths_are_ignored() {
        let root = std::env::temp_dir().join("not-a-real-recognition-root");
        let json = br#"{"Version":1,"Jobs":[{"Id":"00000000000000000000000000000001","State":5,"Attempt":2,"Options":{"AnalysisEngine":"dettato"},"UsesPianoProjection":true,"SourceMidiPath":"PRIVATE","SourceUrl":"https://private.invalid"}]}"#;
        let summary = parse(json, &root).unwrap();
        assert_eq!(summary.states[5], 1);
        assert_eq!(summary.engines, [0, 1]);
        assert_eq!(summary.missing_result, 1);
        let invalid = text(json).unwrap().replace("\"State\":5", "\"State\":10");
        assert!(parse(invalid.as_bytes(), &root).is_err());
        let invalid = text(json).unwrap().replace("dettato", "other");
        assert!(parse(invalid.as_bytes(), &root).is_err());
    }
}
