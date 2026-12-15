//! Bounded, caller-thread observations for the explicit original-weight host.
//! No row indices, timestamps or model vectors leave the process.
use super::{Decoded, INVALID, WindowPrediction};
use pianino_midi::project_file::sha256;
use std::{cell::RefCell, collections::BTreeMap, marker::PhantomData, rc::Rc};

#[derive(Default)]
struct Segment {
    windows: Vec<String>,
    stages: Vec<String>,
    groups: Vec<String>,
}

#[derive(Default)]
struct Capture {
    current: Segment,
    completed: Vec<String>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

pub struct Guard(PhantomData<Rc<()>>);

impl Guard {
    pub fn begin() -> Result<Self, String> {
        ACTIVE.with_borrow_mut(|slot| {
            if slot.is_some() {
                return Err(INVALID.into());
            }
            *slot = Some(Capture::default());
            Ok(Self(PhantomData))
        })
    }

    pub fn finish(self, segments: usize) -> Result<String, String> {
        ACTIVE.with_borrow_mut(|slot| {
            let data = slot.take().ok_or(INVALID)?;
            if data.completed.len() != segments || !data.current.windows.is_empty() {
                return Err(INVALID.into());
            }
            Ok(format!("[{}]", data.completed.join(",")))
        })
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        ACTIVE.with_borrow_mut(|slot| *slot = None);
    }
}

fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in sha256(bytes) {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

fn indices(ids: &[usize]) -> String {
    let mut bytes = Vec::with_capacity(ids.len() * 8);
    for &id in ids {
        bytes.extend((id as u64).to_le_bytes());
    }
    digest(&bytes)
}

// Number clusters in first-occurrence order. A pure renaming must be invisible.
fn partition(labels: &[usize]) -> String {
    let mut seen = BTreeMap::new();
    let mut canonical = Vec::with_capacity(labels.len());
    for label in labels {
        let next = seen.len();
        canonical.push(*seen.entry(*label).or_insert(next));
    }
    format!(
        r#"{{"count":{},"sha":"{}"}}"#,
        seen.len(),
        indices(&canonical)
    )
}

pub(super) fn window(w: &WindowPrediction, labels: &[usize]) -> Result<(), String> {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(data) = slot {
            if data.current.windows.len() >= 1024 || labels.len() > 4096 {
                return Err(INVALID.into());
            }
            let hash = |v: &[u16]| {
                let bytes: Vec<_> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
                digest(&bytes)
            };
            data.current.windows.push(format!(
                r#"{{"start":{},"end":{},"prob":"{}","embedding":"{}","partition":{}}}"#,
                w.rows.start,
                w.rows.end,
                hash(&w.probabilities),
                hash(&w.embeddings),
                partition(labels)
            ));
        }
        Ok(())
    })
}

pub(super) fn stage(labels: &[usize]) -> Result<(), String> {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(data) = slot {
            if labels.len() > 4096 || data.current.stages.len() >= 4 {
                return Err(INVALID.into());
            }
            data.current.stages.push(partition(labels));
        }
        Ok(())
    })
}

pub(super) fn group(ids: &[usize], chosen: u8, raw: u8, note: u8, head: u8) {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(data) = slot {
            data.current.groups.push(format!(
                r#"{{"size":{},"sha":"{}","gm":{chosen},"argmax":{raw},"note":{note},"head":{head}}}"#,
                ids.len(),
                indices(ids)
            ));
        }
    });
}

pub(super) fn active() -> bool {
    ACTIVE.with_borrow(Option::is_some)
}

pub(super) fn rendered(decoded: &Decoded) -> Result<(), String> {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(data) = slot {
            let row = std::mem::take(&mut data.current);
            if data.completed.len() >= 2 || row.stages.len() != 4 {
                return Err(INVALID.into());
            }
            let mut total = 0;
            let mut gm42 = 0;
            for track in &decoded.tracks {
                total += track.notes.len();
                if track.program == 42 {
                    gm42 += track.notes.len();
                }
            }
            data.completed.push(format!(
                r#"{{"windows":[{}],"stages":[{}],"groups":[{}],"rendered":{total},"gm42":{gm42},"duplicates":{}}}"#,
                row.windows.join(","),
                row.stages.join(","),
                row.groups.join(","),
                decoded.merged_duplicates
            ));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renumbering_is_invisible_but_membership_is_not() {
        assert_eq!(partition(&[7, 2, 7]), partition(&[0, 1, 0]));
        assert_ne!(partition(&[7, 2, 7]), partition(&[7, 2, 2]));
    }

    #[test]
    fn reject_nested_partial_and_oversized_captures() {
        let guard = Guard::begin().unwrap();
        assert!(Guard::begin().is_err());
        assert!(stage(&[1; 4097]).is_err());
        assert!(guard.finish(1).is_err());
        assert!(!active());
        drop(Guard::begin().unwrap());
        assert!(!active());
    }
}
