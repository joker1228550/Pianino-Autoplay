//! Bounded view of the existing profile helper's current/history V2 proposal.
//! This module only reads its sealed inventory; conversion, staging and archive
//! verification remain owned by `profile::draft_archive`.
use pianino_midi::project_file::{sha256, writing};
use std::{fmt::Write, str::SplitTerminator};

const MANIFEST_LIMIT: usize = 8192;
const SOURCE_LIMIT: u64 = 128 * 1024 * 1024;
const MARKER_LIMIT: u64 = 65_536;
const HASH_LINE: &str = "Черновики SHA-256: ";
const PROPOSAL: &str = "\nТолько предложение. Источник не изменён.\n";
const BAD: &str = "Предложение черновиков не подтверждено. Повторите просмотр.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Missing,
    Converted,
    ConvertedSeparateMidi,
    ReviewEnvelope,
    ReviewDocument,
    ReviewMarkers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Markers {
    Absent,
    Matched,
    Unmatched,
    Unsupported,
    TooLong,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub name: &'static str,
    pub label: &'static str,
    pub status: Status,
    pub editor: bool,
    pub markers: Markers,
    pub manual_count: usize,
    pub unmatched_count: usize,
    pub has_score: bool,
    pub has_midi: bool,
}

impl Slot {
    /// Describes the proposal without implying that files have been written,
    /// a draft has compiled, or a review-only envelope can be opened.
    pub fn summary(&self) -> String {
        let state = match self.status {
            Status::Missing => "черновик отсутствует",
            Status::Converted | Status::ConvertedSeparateMidi => "доступен текстовый редактор",
            Status::ReviewEnvelope => "нужна проверка: файл черновика повреждён или не подтверждён",
            Status::ReviewDocument => {
                "нужна проверка: документ или его отдельный MIDI не перенесён полностью"
            }
            Status::ReviewMarkers => match self.markers {
                Markers::Unmatched => "нужна проверка: ручные пометки не найдены в правилах пауз",
                Markers::Unsupported => "нужна проверка: неподдерживаемые символы ручных пометок",
                Markers::TooLong => "нужна проверка: слишком длинный список ручных пометок",
                _ => "нужна проверка ручных пометок",
            },
        };
        let mut text = format!(
            "{}: {state}; ручных пауз: {}; партия: {}; отдельный MIDI: {}",
            self.label,
            self.manual_count,
            if self.has_score { "есть" } else { "нет" },
            if self.has_midi { "есть" } else { "нет" },
        );
        if self.unmatched_count != 0 {
            write!(text, "; не найдено пометок: {}", self.unmatched_count).unwrap();
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    pub label: &'static str,
    pub bytes: u64,
    pub digest: [u8; 32],
}

impl Project {
    pub fn matches_bytes(&self, bytes: &[u8]) -> bool {
        bytes.len() as u64 == self.bytes && sha256(bytes) == self.digest
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub digest: String,
    pub manifest: Vec<u8>,
    /// Primary first, backup second; neither slot is an implicit fallback.
    pub slots: [Slot; 2],
    /// Explicit opening choices, primary before backup, editor before MIDI.
    pub projects: Vec<Project>,
}

impl Plan {
    pub fn parse(report: &str) -> Result<Self, String> {
        Self::parse_bound(report, None)
    }

    /// A history proposal is valid only for the exact index and row that the
    /// operator selected. It cannot be accepted through the current-draft API.
    pub fn parse_history(
        report: &str,
        selection: &crate::history_transfer::Selection,
    ) -> Result<Self, String> {
        if !selection.valid() {
            return Err(BAD.into());
        }
        Self::parse_bound(report, Some(selection))
    }

    fn parse_bound(
        report: &str,
        history: Option<&crate::history_transfer::Selection>,
    ) -> Result<Self, String> {
        // Bound before splitting or allocating from subprocess output.
        if report.len() > MANIFEST_LIMIT + HASH_LINE.len() + 64 + PROPOSAL.len() {
            return Err(BAD.into());
        }
        let (manifest, footer) = report.split_once(HASH_LINE).ok_or(BAD)?;
        if manifest.len() > MANIFEST_LIMIT || !manifest.ends_with('\n') {
            return Err(BAD.into());
        }
        let digest = footer.strip_suffix(PROPOSAL).ok_or(BAD)?;
        if sha256(manifest.as_bytes()) != hash(digest)? {
            return Err(
                "Предложение черновиков изменилось или повреждено. Повторите просмотр.".into(),
            );
        }
        // Split on LF only: .lines() would silently accept a different CRLF
        // manifest while the helper's canonical manifest is always LF.
        let mut lines = manifest.split_terminator('\n');
        let origin = history.map_or_else(|| "previous".into(), |selection| selection.origin());
        let origin = format!("origin={origin}");
        for expected in [
            "PIANINO-LEGACY-DRAFT-2",
            &origin,
            "policy=notation-only-legacy-text-v1",
        ] {
            if lines.next() != Some(expected) {
                return Err(BAD.into());
            }
        }
        let mut slots = [
            read_slot(&mut lines, "primary", "Основной")?,
            read_slot(&mut lines, "backup", "Резервный")?,
        ];
        let mut inventory = [[None; 4]; 2];
        let mut index_seen = false;
        let mut previous = "";
        loop {
            let line = lines.next().ok_or(BAD)?;
            if line == "activation=none" {
                break;
            }
            let mut fields = line.strip_prefix("file=").ok_or(BAD)?.split(';');
            let name = fields.next().ok_or(BAD)?;
            let position = if name == "history-index.json" && history.is_some() {
                None
            } else {
                Some(file_position(name).ok_or(BAD)?)
            };
            // The producer uses BTreeMap. Enforcing that order also rejects
            // duplicate names without a second unbounded collection.
            if name <= previous {
                return Err(BAD.into());
            }
            previous = name;
            let limit = match position {
                None => crate::history_transfer::INDEX_LIMIT as u64,
                Some((_, 0)) => SOURCE_LIMIT,
                _ => writing::MAX_BYTES as u64,
            };
            let bytes = number(fields.next().ok_or(BAD)?, limit)?;
            let digest = hash(fields.next().ok_or(BAD)?)?;
            if fields.next().is_some() || (position.is_none_or(|(_, kind)| kind != 0) && bytes == 0)
            {
                return Err(BAD.into());
            }
            if let Some((slot, kind)) = position {
                inventory[slot][kind] = Some(Entry { bytes, digest });
            } else {
                let selection = history.ok_or(BAD)?;
                if bytes != selection.index_bytes || digest != selection.index_digest {
                    return Err("Индекс истории изменился. Повторите просмотр списка.".into());
                }
                index_seen = true;
            }
        }
        if lines.next() != Some("scope=detached-recovery") || lines.next().is_some() {
            return Err(BAD.into());
        }
        if inventory.iter().all(|files| files[0].is_none()) {
            return Err(BAD.into());
        }
        if index_seen != history.is_some() {
            return Err(BAD.into());
        }
        if let Some(selection) = history {
            let primary = inventory[0][0].ok_or(BAD)?;
            if primary.bytes != selection.entry.bytes || primary.digest != selection.entry.signature
            {
                return Err("Версия не совпадает с выбранной записью истории.".into());
            }
        }
        let mut projects = Vec::new();
        for (index, slot) in slots.iter_mut().enumerate() {
            validate_slot(slot, &inventory[index])?;
            for (kind, entry) in inventory[index].iter().enumerate().skip(1) {
                if let Some(entry) = entry {
                    let (name, label) = project_name(index, kind);
                    projects.push(Project {
                        name: name.into(),
                        label,
                        bytes: entry.bytes,
                        digest: entry.digest,
                    });
                }
            }
        }
        Ok(Self {
            digest: digest.into(),
            manifest: manifest.as_bytes().to_vec(),
            slots,
            projects,
        })
    }

    pub fn matches_manifest(&self, manifest: &[u8]) -> bool {
        manifest == self.manifest
            && hash(&self.digest).is_ok_and(|digest| sha256(manifest) == digest)
    }
}

#[derive(Clone, Copy)]
struct Entry {
    bytes: u64,
    digest: [u8; 32],
}

fn read_slot(
    lines: &mut SplitTerminator<'_, char>,
    name: &'static str,
    label: &'static str,
) -> Result<Slot, String> {
    let status = match field(lines, &format!("{name}="))? {
        "missing" => Status::Missing,
        "converted" => Status::Converted,
        "converted-separate-midi" => Status::ConvertedSeparateMidi,
        "review-envelope" => Status::ReviewEnvelope,
        "review-document" => Status::ReviewDocument,
        "review-markers" => Status::ReviewMarkers,
        _ => return Err(BAD.into()),
    };
    let editor = match field(lines, &format!("{name}.editor="))? {
        "legacy-text-v1" => true,
        "none" => false,
        _ => return Err(BAD.into()),
    };
    let markers = match field(lines, &format!("{name}.markers="))? {
        "absent" => Markers::Absent,
        "matched" => Markers::Matched,
        "unmatched" => Markers::Unmatched,
        "unsupported" => Markers::Unsupported,
        "too-long" => Markers::TooLong,
        "unavailable" => Markers::Unavailable,
        _ => return Err(BAD.into()),
    };
    let manual_count = number(
        field(lines, &format!("{name}.manual-count="))?,
        MARKER_LIMIT,
    )? as usize;
    let unmatched_count = number(
        field(lines, &format!("{name}.unmatched-count="))?,
        MARKER_LIMIT,
    )? as usize;
    Ok(Slot {
        name,
        label,
        status,
        editor,
        markers,
        manual_count,
        unmatched_count,
        has_score: false,
        has_midi: false,
    })
}

fn field<'a>(lines: &mut SplitTerminator<'a, char>, prefix: &str) -> Result<&'a str, String> {
    lines
        .next()
        .and_then(|line| line.strip_prefix(prefix))
        .ok_or_else(|| BAD.into())
}

fn number(value: &str, limit: u64) -> Result<u64, String> {
    if value.is_empty()
        || value.len() > 20
        || !value.bytes().all(|c| c.is_ascii_digit())
        || (value.len() > 1 && value.starts_with('0'))
    {
        return Err(BAD.into());
    }
    value
        .parse::<u64>()
        .ok()
        .filter(|&n| n <= limit)
        .ok_or_else(|| BAD.into())
}

fn hash(value: &str) -> Result<[u8; 32], String> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(BAD.into());
    }
    let digit = |c: u8| if c <= b'9' { c - b'0' } else { c - b'a' + 10 };
    let mut bytes = [0; 32];
    for (out, pair) in bytes.iter_mut().zip(value.as_bytes().chunks_exact(2)) {
        *out = digit(pair[0]) * 16 + digit(pair[1]);
    }
    Ok(bytes)
}

fn file_position(name: &str) -> Option<(usize, usize)> {
    Some(match name {
        "primary.json" => (0, 0),
        "primary.pianino" => (0, 1),
        "primary-score.pianino" => (0, 2),
        "primary-midi.pianino" => (0, 3),
        "backup.json" => (1, 0),
        "backup.pianino" => (1, 1),
        "backup-score.pianino" => (1, 2),
        "backup-midi.pianino" => (1, 3),
        _ => return None,
    })
}

fn project_name(slot: usize, kind: usize) -> (&'static str, &'static str) {
    match (slot, kind) {
        (0, 1) => ("primary.pianino", "Основной · текст и партия"),
        (0, 2) => ("primary-score.pianino", "Основной · партия без редактора"),
        (0, 3) => ("primary-midi.pianino", "Основной · отдельный MIDI"),
        (1, 1) => ("backup.pianino", "Резервный · текст и партия"),
        (1, 2) => ("backup-score.pianino", "Резервный · партия без редактора"),
        (1, 3) => ("backup-midi.pianino", "Резервный · отдельный MIDI"),
        _ => unreachable!("only fixed inventory positions produce a project"),
    }
}

fn validate_slot(slot: &mut Slot, files: &[Option<Entry>; 4]) -> Result<(), String> {
    let source = files[0].is_some();
    let editor = files[1].is_some();
    let score_only = files[2].is_some();
    slot.has_score = editor || score_only;
    slot.has_midi = files[3].is_some();
    let accepted_markers = matches!(slot.markers, Markers::Absent | Markers::Matched);
    let review_markers = matches!(
        slot.markers,
        Markers::Unmatched | Markers::Unsupported | Markers::TooLong
    );
    if source == (slot.status == Status::Missing)
        || slot.editor != editor
        || (editor && score_only)
        || (editor && !accepted_markers)
        || ((slot.markers == Markers::Unmatched) != (slot.unmatched_count != 0))
        || ((editor && slot.markers == Markers::Matched) != (slot.manual_count != 0))
        || ((slot.status == Status::ReviewMarkers) != review_markers)
    {
        return Err(BAD.into());
    }
    let valid = match slot.status {
        Status::Missing | Status::ReviewEnvelope => {
            !slot.has_score && !slot.has_midi && slot.markers == Markers::Unavailable
        }
        Status::Converted => editor && !slot.has_midi,
        Status::ConvertedSeparateMidi => editor && slot.has_midi,
        Status::ReviewMarkers => !editor && score_only,
        Status::ReviewDocument => {
            // A valid editor can coexist with review when only the separate
            // legacy MIDI backup failed. Do not hide that explicit choice.
            (!editor || !slot.has_midi)
                && (!accepted_markers || slot.has_score)
                && (accepted_markers || slot.markers == Markers::Unavailable)
        }
    };
    if valid { Ok(()) } else { Err(BAD.into()) }
}

#[cfg(test)]
#[path = "draft_transfer_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "history_plan_tests.rs"]
mod history_tests;
