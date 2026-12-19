//! Explicit, source-bound legacy text migration. The checked .NET Snapshot
//! owns both the old Document and its manual pause markers. No global settings
//! or live editor participate, and incomplete raw text never replaces a score.
use super::{BAD, Files, Input, Result, decode_with_markers, raw_draft, score};
use crate::notes::Book;
use pianino_midi::{
    legacy::{self, timing::Rules},
    project_file::writing,
};
use std::{collections::BTreeSet, fmt::Write, path::Path};

const MAX_MARKER_UNITS: usize = 65_536;

#[derive(Default)]
pub(super) enum Markers {
    #[default]
    Absent,
    Symbols(BTreeSet<char>),
    Unsupported,
    TooLong,
}

impl Markers {
    pub(super) fn read(value: &str) -> Self {
        // Count input units before deduplication. Repeated characters do not
        // allow an unbounded string to masquerade as a small set.
        if value.encode_utf16().take(MAX_MARKER_UNITS + 1).count() > MAX_MARKER_UNITS {
            return Self::TooLong;
        }
        if value.chars().any(|c| c.len_utf16() != 1) {
            return Self::Unsupported;
        }
        if value.is_empty() {
            Self::Absent
        } else {
            Self::Symbols(value.chars().collect())
        }
    }

    fn apply(&self, rules: &mut Rules) -> MarkerCheck {
        let symbols = match self {
            Self::Absent => {
                return MarkerCheck {
                    status: MarkerStatus::Absent,
                    unmatched: 0,
                };
            }
            Self::Symbols(symbols) => symbols,
            Self::Unsupported => {
                return MarkerCheck {
                    status: MarkerStatus::Unsupported,
                    unmatched: 0,
                };
            }
            Self::TooLong => {
                return MarkerCheck {
                    status: MarkerStatus::TooLong,
                    unmatched: 0,
                };
            }
        };
        let unmatched = symbols
            .iter()
            .filter(|&&c| {
                rules
                    .delays
                    .binary_search_by_key(&c, |pause| pause.character)
                    .is_err()
            })
            .count();
        if unmatched != 0 {
            // Do not partially apply the matched subset. The original JSON
            // and exact score remain available for explicit review instead.
            return MarkerCheck {
                status: MarkerStatus::Unmatched,
                unmatched,
            };
        }
        for pause in &mut rules.delays {
            pause.manual = symbols.contains(&pause.character);
        }
        MarkerCheck {
            status: MarkerStatus::Matched,
            unmatched: 0,
        }
    }
}

#[derive(Clone, Copy)]
enum MarkerStatus {
    Absent,
    Matched,
    Unmatched,
    Unsupported,
    TooLong,
    Unavailable,
}

impl MarkerStatus {
    fn text(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Matched => "matched",
            Self::Unmatched => "unmatched",
            Self::Unsupported => "unsupported",
            Self::TooLong => "too-long",
            Self::Unavailable => "unavailable",
        }
    }

    fn accepted(self) -> bool {
        matches!(self, Self::Absent | Self::Matched)
    }
}

struct MarkerCheck {
    status: MarkerStatus,
    unmatched: usize,
}

#[derive(Clone, Copy)]
enum Outcome {
    Missing,
    Converted,
    ConvertedSeparateMidi,
    ReviewEnvelope,
    ReviewDocument,
    ReviewMarkers,
}

impl Outcome {
    fn text(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Converted => "converted",
            Self::ConvertedSeparateMidi => "converted-separate-midi",
            Self::ReviewEnvelope => "review-envelope",
            Self::ReviewDocument => "review-document",
            Self::ReviewMarkers => "review-markers",
        }
    }
}

pub(super) struct Conversion {
    outcome: Outcome,
    editor: bool,
    markers: MarkerStatus,
    manual_count: usize,
    unmatched_count: usize,
}

impl Conversion {
    fn new(outcome: Outcome) -> Self {
        Self {
            outcome,
            editor: false,
            markers: MarkerStatus::Unavailable,
            manual_count: 0,
            unmatched_count: 0,
        }
    }

    pub(super) fn missing() -> Self {
        Self::new(Outcome::Missing)
    }

    pub(super) fn write(&self, slot: &str, manifest: &mut String) {
        let editor = if self.editor {
            "legacy-text-v1"
        } else {
            "none"
        };
        // No raw notation, metadata paths or unbounded marker list enters the
        // manifest. The exact envelope and PN07 carry those bytes by digest.
        writeln!(manifest, "{slot}={}", self.outcome.text()).unwrap();
        writeln!(manifest, "{slot}.editor={editor}").unwrap();
        writeln!(manifest, "{slot}.markers={}", self.markers.text()).unwrap();
        writeln!(manifest, "{slot}.manual-count={}", self.manual_count).unwrap();
        writeln!(manifest, "{slot}.unmatched-count={}", self.unmatched_count).unwrap();
    }
}

fn checked(source: &[u8], draft: &writing::Draft) -> Result<Vec<u8>> {
    let bytes = writing::encode(source, None, draft)?;
    let envelope = writing::open(&bytes)?.ok_or(BAD)?;
    if envelope.source != source || envelope.active.is_some() || envelope.draft != *draft {
        return Err(BAD.into());
    }
    let Input::Score(mut restored) = Book::recover_copy(Path::new("restored.pianino"), &bytes)?
    else {
        return Err(BAD.into());
    };
    if restored.text.is_some() != draft.resume || restored.recovery_bytes()? != bytes {
        return Err(BAD.into());
    }
    if !draft.resume {
        // A closed saved document keeps its rules in script, without opening
        // the editor. Inspect only this detached in-memory copy explicitly.
        restored.open_text()?;
    }
    if restored
        .text
        .as_ref()
        .is_none_or(|editor| editor.playing || editor.snapshot(draft.resume) != *draft)
    {
        return Err(BAD.into());
    }
    Ok(bytes)
}

pub(super) fn convert(data: &[u8], slot: &str, files: &mut Files) -> Conversion {
    let Ok(draft) = decode_with_markers(data, true) else {
        return Conversion::new(Outcome::ReviewEnvelope);
    };
    let mut result = Conversion::new(Outcome::ReviewDocument);
    let project = score(&draft.document).ok();
    if let Some(source) = &project
        && let Ok(Some(mut editable)) =
            legacy::editable_text(format!("Version: 3.2\n{}\n", draft.document).as_bytes())
    {
        let markers = draft.customized.apply(&mut editable.rules);
        result.markers = markers.status;
        result.unmatched_count = markers.unmatched;
        if markers.status.accepted() {
            let raw = if draft.has_raw {
                draft.raw
            } else {
                editable.text
            };
            // Reuse the existing UTF-8/control/size boundary, then replace the
            // default dialect before encoding. Source identity established
            // above is the only authority for choosing legacy semantics.
            if let Some(mut text) = raw_draft(raw) {
                let manual_count = editable.rules.delays.iter().filter(|p| p.manual).count();
                text.dialect = writing::Dialect::LegacyTextV1(editable.rules);
                text.resume = draft.has_raw;
                if let Ok(bytes) = checked(source, &text) {
                    files.insert(format!("{slot}.pianino"), bytes);
                    result.outcome = Outcome::Converted;
                    result.editor = true;
                    result.manual_count = manual_count;
                }
            }
        } else {
            result.outcome = Outcome::ReviewMarkers;
        }
    }
    if !result.editor
        && let Some(project) = project
    {
        files.insert(format!("{slot}-score.pianino"), project);
    }
    if let Some(manual) = draft.manual {
        if let Ok(project) = score(&manual) {
            // An old MIDI backup owns its own source. Never copy markers to
            // it or invent a native Return MIDI relationship.
            files.insert(format!("{slot}-midi.pianino"), project);
            if matches!(result.outcome, Outcome::Converted) {
                result.outcome = Outcome::ConvertedSeparateMidi;
            }
        } else if !matches!(result.outcome, Outcome::ReviewMarkers) {
            result.outcome = Outcome::ReviewDocument;
        }
    }
    result
}
