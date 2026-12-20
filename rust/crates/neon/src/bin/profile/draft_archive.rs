//! Detached recovery of the actual .NET DraftEnvelope v1 and an explicitly
//! selected StudioVersionHistory row. No legacy paths or tasks are executed.
//! Original primary/backup envelopes are always retained, including damage.
//! Released v1 archives retain their original converter. V2 is an explicitly
//! selected bridge for document-owned legacy text rules and manual pauses.
#[cfg(test)]
#[path = "draft_index_tests.rs"]
mod index_tests;
#[cfg(test)]
#[path = "saved_archive_tests.rs"]
mod saved_archive_tests;
#[path = "draft_archive_v2.rs"]
mod v2;
#[cfg(test)]
#[path = "draft_archive_v2_tests.rs"]
mod v2_tests;

use super::{destination, first_start, hex, probe, revision_check};
use crate::{
    State, bundle, checked_path,
    notes::{Book, writing::Input},
    state, verify,
};
use pianino_midi::{
    legacy::JsonReader as Reader,
    project_file::{sha256, writing},
};
use pianino_neon::history_transfer::{Index, IndexKind, valid_id};
use std::{collections::BTreeMap, fmt::Write, fs, path::Path};

const HEADER: &str = "PIANINO-LEGACY-DRAFT-1";
const HEADER_V2: &str = "PIANINO-LEGACY-DRAFT-2";
const MARKER: &str = "draft.manifest";
pub(super) const MANIFEST_LIMIT: u64 = 8192;
const LIMIT: u64 = 128 * 1024 * 1024;
const INDEX_LIMIT: u64 = 1024 * 1024;
const BAD: &str = "Черновик или история прежней версии не подтверждены.";
type Result<T> = std::result::Result<T, String>;
type Parsed<T> = std::result::Result<T, &'static str>;
type Files = BTreeMap<String, Vec<u8>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    V1,
    V2,
}

impl Format {
    fn header(self) -> &'static str {
        match self {
            Self::V1 => HEADER,
            Self::V2 => HEADER_V2,
        }
    }

    fn parse(header: Option<&str>) -> Result<Self> {
        match header {
            Some(HEADER) => Ok(Self::V1),
            Some(HEADER_V2) => Ok(Self::V2),
            _ => Err(BAD.into()),
        }
    }
}

#[derive(Clone)]
enum Origin {
    Previous,
    History { id: String, backup: bool },
}

impl Origin {
    fn new(choice: Option<(&str, &str)>) -> Result<Self> {
        let Some((id, kind)) = choice else {
            return Ok(Self::Previous);
        };
        if !valid_id(id) || !matches!(kind, "primary" | "backup") {
            return Err(BAD.into());
        }
        Ok(Self::History {
            id: id.into(),
            backup: kind == "backup",
        })
    }

    fn text(&self) -> String {
        match self {
            Self::Previous => "previous".into(),
            Self::History { id, backup } => {
                let kind = if *backup { "backup" } else { "primary" };
                format!("history:{kind}:{id}")
            }
        }
    }

    fn parse(value: &str) -> Result<Self> {
        if value == "previous" {
            return Ok(Self::Previous);
        }
        let mut fields = value.split(':');
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (Some("history"), Some(kind), Some(id), None) => Self::new(Some((id, kind))),
            _ => Err(BAD.into()),
        }
    }
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    Ok(verify::read_stable_limited(
        &probe(path.to_owned(), "legacy-draft"),
        limit,
    )?)
}

fn optional(path: &Path, limit: u64) -> Result<Option<Vec<u8>>> {
    match state(path) {
        State::Missing => Ok(None),
        State::File(n) if n <= limit => read(path, limit).map(Some),
        _ => Err(BAD.into()),
    }
}

fn text(bytes: &[u8]) -> Parsed<&str> {
    std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).map_err(|_| BAD)
}

struct Draft {
    document: String,
    manual: Option<String>,
    raw: String,
    has_raw: bool,
    customized: v2::Markers,
}

fn decode(bytes: &[u8]) -> Parsed<Draft> {
    decode_with_markers(bytes, false)
}

fn decode_with_markers(bytes: &[u8], capture_markers: bool) -> Parsed<Draft> {
    // .NET hashes the UTF-8 of the decoded Snapshot string. Re-serializing
    // that string as JSON would reject legitimate older member order.
    let mut r = Reader::new(text(bytes)?);
    let mut snapshot = None;
    let mut signature = None;
    r.object(&["Version", "Snapshot", "Sha256"], |r, field| {
        match field {
            "Version" if r.number()? == "1" => (),
            "Version" => return Err(BAD),
            "Snapshot" => snapshot = Some(r.string()?.into_owned()),
            "Sha256" => signature = Some(revision_check::hash(&r.string()?)?),
            _ => return Err(BAD),
        }
        Ok(())
    })?;
    r.finish()?;
    let snapshot = snapshot.ok_or(BAD)?;
    if sha256(snapshot.as_bytes()) != signature.ok_or(BAD)? {
        return Err(BAD);
    }
    let mut r = Reader::new(&snapshot);
    let mut draft = Draft {
        document: String::new(),
        manual: None,
        raw: String::new(),
        has_raw: false,
        customized: v2::Markers::default(),
    };
    r.object(&["Document", "RawNotation", "HasRawDraft"], |r, field| {
        match field {
            "Document" => draft.document = r.raw_value()?.into(),
            "ManualMidiBackup" => {
                if !r.null() {
                    draft.manual = Some(r.raw_value()?.into());
                }
            }
            "RawNotation" => draft.raw = r.string()?.into_owned(),
            "HasRawDraft" => draft.has_raw = r.boolean()?,
            "CustomizedPauses" => {
                if !r.null() {
                    let markers = r.string()?;
                    // V1 continues to validate only the nullable JSON string.
                    // Its released converter must not acquire V2 restrictions.
                    if capture_markers {
                        draft.customized = v2::Markers::read(&markers);
                    }
                }
            }
            // Metadata is retained in the exact outer archive; it is never
            // a filename, a source to open, an execution profile or action.
            "Title" | "PlaylistPath" | "Source" | "Kind" | "ManualMidiPlaylistPath" => {
                if !r.null() {
                    r.string()?;
                }
            }
            _ => return Err(BAD),
        }
        Ok(())
    })?;
    r.finish()?;
    if !draft.document.starts_with('{')
        || draft
            .manual
            .as_ref()
            .is_some_and(|doc| !doc.starts_with('{'))
    {
        return Err(BAD);
    }
    Ok(draft)
}

fn score(document: &str) -> Result<Vec<u8>> {
    let data = format!("Version: 3.2\n{document}\n").into_bytes();
    let book = Book::read(Path::new("legacy.autoplay"), &data)?;
    if book.project.sheet().is_none() || book.project.bytes() != data {
        return Err(BAD.into());
    }
    let project = book.recovery_bytes()?;
    let Input::Score(restored) = Book::recover_copy(Path::new("restored.pianino"), &project)?
    else {
        return Err(BAD.into());
    };
    if restored.project.bytes() != data || restored.recovery_bytes()? != project {
        return Err(BAD.into());
    }
    Ok(project)
}

fn raw_draft(raw: String) -> Option<writing::Draft> {
    if raw.len() > pianino_midi::notation::MAX_BYTES
        || raw
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    {
        return None;
    }
    Some(writing::Draft {
        dialect: writing::Dialect::StudioV1,
        text: raw,
        anchor: 0,
        caret: 0,
        top: 0,
        resume: true,
    })
}

fn checked_text(source: Option<&[u8]>, draft: &writing::Draft) -> Result<Vec<u8>> {
    let bytes = match source {
        Some(source) => writing::encode(source, None, draft)?,
        None => writing::encode_loose(draft)?,
    };
    match Book::recover_copy(Path::new("restored.pianino"), &bytes)? {
        Input::Score(book) if source.is_some() => {
            let envelope = writing::open(&bytes)?.ok_or(BAD)?;
            if envelope.draft != *draft
                || envelope.source != source.ok_or(BAD)?
                || book
                    .text
                    .as_ref()
                    .is_none_or(|e| e.pad.text() != draft.text)
            {
                return Err(BAD.into());
            }
        }
        Input::Draft(editor) if source.is_none() => {
            if editor.pad.text() != draft.text
                || writing::open_loose(&bytes)?.ok_or(BAD)?.0 != *draft
            {
                return Err(BAD.into());
            }
        }
        _ => return Err(BAD.into()),
    }
    Ok(bytes)
}

fn convert(data: &[u8], slot: &str, files: &mut Files) -> &'static str {
    let Ok(draft) = decode(data) else {
        return "review-envelope";
    };
    let mut review = false;
    let mut separate = false;
    let project = score(&draft.document).ok();
    if draft.has_raw {
        let raw = raw_draft(draft.raw);
        match (&project, raw) {
            (Some(source), Some(raw)) => {
                if let Ok(bytes) = checked_text(Some(source), &raw) {
                    files.insert(format!("{slot}.pianino"), bytes);
                } else {
                    files.insert(format!("{slot}-score.pianino"), source.clone());
                    review = true;
                }
            }
            (None, Some(raw)) => {
                if let Ok(bytes) = checked_text(None, &raw) {
                    files.insert(format!("{slot}-text.pianino"), bytes);
                }
                review = true;
            }
            (Some(source), None) => {
                files.insert(format!("{slot}-score.pianino"), source.clone());
                review = true;
            }
            (None, None) => review = true,
        }
    } else if let Some(project) = project {
        files.insert(format!("{slot}.pianino"), project);
    } else {
        review = true;
    }
    if let Some(manual) = draft.manual {
        if let Ok(project) = score(&manual) {
            // A legacy MIDI backup is a different document, not necessarily
            // a native text projection. Never forge a Return MIDI association.
            files.insert(format!("{slot}-midi.pianino"), project);
            separate = true;
        } else {
            review = true;
        }
    }
    match (review, separate) {
        (true, _) => "review-document",
        (false, true) => "converted-separate-midi",
        (false, false) => "converted",
    }
}

fn index_row(bytes: &[u8], id: &str) -> Parsed<(u64, [u8; 32])> {
    Index::from_bytes(IndexKind::Primary, bytes)
        .map_err(|_| BAD)?
        .entries
        .into_iter()
        .find(|entry| entry.id == id)
        .map(|entry| (entry.bytes, entry.signature))
        .ok_or(BAD)
}

fn history_report(root: &Path, kind: IndexKind) -> Result<String> {
    checked_path(root)?;
    let guard = destination::Directory::acquire(root)?;
    let path = root.join(kind.filename());
    match state(&path) {
        State::Missing => return Err(format!("{} истории отсутствует.", kind.label())),
        State::File(size) if size <= INDEX_LIMIT => (),
        State::File(_) => return Err("Индекс истории превышает допустимый размер (1 МиБ).".into()),
        _ => return Err("Индекс истории недоступен. Проверьте доступ к выбранной папке.".into()),
    }
    let bytes = read(&path, INDEX_LIMIT).map_err(
        |_| "Не удалось прочитать индекс истории. Проверьте доступ и повторите просмотр.",
    )?;
    guard.check()?;
    // This reads only one named index. Envelopes and their sibling folders are
    // deliberately not opened until the operator selects a particular ID.
    Index::report(kind, &bytes)
}

pub(super) fn list_versions(root: &Path, kind: &str) -> Result<()> {
    let report = history_report(root, IndexKind::parse(kind)?)?;
    print!("{report}");
    Ok(())
}

struct Archive {
    files: Files,
    manifest: Vec<u8>,
}

impl Archive {
    fn build(
        format: Format,
        origin: &Origin,
        primary: Option<Vec<u8>>,
        backup: Option<Vec<u8>>,
        index: Option<Vec<u8>>,
    ) -> Result<Self> {
        if primary.is_none() && backup.is_none() {
            return Err("Нет черновиков для сохранения.".into());
        }
        let mut files = Files::new();
        match (origin, index) {
            (Origin::Previous, None) => (),
            (Origin::History { id, .. }, Some(index)) => {
                let (size, signature) = index_row(&index, id)?;
                let primary = primary.as_ref().ok_or(BAD)?;
                if primary.len() as u64 != size || sha256(primary) != signature {
                    return Err("Версия не совпадает с выбранной записью истории.".into());
                }
                files.insert("history-index.json".into(), index);
            }
            _ => return Err(BAD.into()),
        }
        let mut manifest = format!("{}\norigin={}\n", format.header(), origin.text());
        if format == Format::V2 {
            manifest.push_str("policy=notation-only-legacy-text-v1\n");
        }
        for (slot, source) in [("primary", primary), ("backup", backup)] {
            match format {
                Format::V1 => {
                    let status = if let Some(data) = source {
                        let status = convert(&data, slot, &mut files);
                        files.insert(format!("{slot}.json"), data);
                        status
                    } else {
                        "missing"
                    };
                    writeln!(manifest, "{slot}={status}").unwrap();
                }
                Format::V2 => {
                    let result = if let Some(data) = source {
                        let result = v2::convert(&data, slot, &mut files);
                        files.insert(format!("{slot}.json"), data);
                        result
                    } else {
                        v2::Conversion::missing()
                    };
                    result.write(slot, &mut manifest);
                }
            }
        }
        for (name, data) in &files {
            writeln!(
                manifest,
                "file={name};{};{}",
                data.len(),
                hex(&sha256(data))
            )
            .unwrap();
        }
        manifest.push_str("activation=none\nscope=detached-recovery\n");
        if manifest.len() as u64 > MANIFEST_LIMIT {
            return Err(BAD.into());
        }
        Ok(Self {
            files,
            manifest: manifest.into_bytes(),
        })
    }

    fn source(root: &Path, origin: &Origin, format: Format) -> Result<Self> {
        checked_path(root)?;
        let guard = destination::Directory::acquire(root)?;
        let (folder, index) = match origin {
            Origin::Previous => (root.to_owned(), None),
            Origin::History { id, backup } => {
                let name = if *backup {
                    "history.json.bak"
                } else {
                    "history.json"
                };
                (root.join(id), Some(read(&root.join(name), INDEX_LIMIT)?))
            }
        };
        let directory = destination::Directory::acquire(&folder)?;
        let primary = optional(&folder.join("previous-studio.json"), LIMIT)?;
        let backup = optional(&folder.join("previous-studio.json.bak"), LIMIT)?;
        directory.check()?;
        guard.check()?;
        Self::build(format, origin, primary, backup, index)
    }

    fn verify(&self, output: &Path, marked: bool) -> Result<()> {
        let dir = destination::Directory::acquire(output)?;
        let mut inventory = destination::Files::default();
        for (name, data) in &self.files {
            inventory.record(name, data)?;
        }
        if marked {
            inventory.record(MARKER, &self.manifest)?;
        }
        inventory.confirm_with(&dir, None, None)?;
        Ok(())
    }
}

pub(super) fn plan(root: &Path, choice: Option<(&str, &str)>) -> Result<()> {
    plan_format(root, choice, Format::V1)
}

pub(super) fn plan_v2(root: &Path, choice: Option<(&str, &str)>) -> Result<()> {
    plan_format(root, choice, Format::V2)
}

fn plan_format(root: &Path, choice: Option<(&str, &str)>, format: Format) -> Result<()> {
    let origin = Origin::new(choice)?;
    let archive = Archive::source(root, &origin, format)?;
    print!(
        "{}",
        std::str::from_utf8(&archive.manifest).map_err(|_| BAD)?
    );
    println!("Черновики SHA-256: {}", hex(&sha256(&archive.manifest)));
    println!("Только предложение. Источник не изменён.");
    Ok(())
}

pub(super) fn stage(
    root: &Path,
    choice: Option<(&str, &str)>,
    expected: &str,
    output: &Path,
) -> Result<()> {
    stage_format(root, choice, expected, output, Format::V1)
}

pub(super) fn stage_v2(
    root: &Path,
    choice: Option<(&str, &str)>,
    expected: &str,
    output: &Path,
) -> Result<()> {
    stage_format(root, choice, expected, output, Format::V2)
}

fn stage_format(
    root: &Path,
    choice: Option<(&str, &str)>,
    expected: &str,
    output: &Path,
    format: Format,
) -> Result<()> {
    first_start::isolated(output)?;
    checked_path(root)?;
    first_start::outside_lab(root, output)?;
    if state(output) != State::Missing {
        return Err("Нужен новый каталог для восстановления черновика.".into());
    }
    let origin = Origin::new(choice)?;
    let archive = Archive::source(root, &origin, format)?;
    if sha256(&archive.manifest) != revision_check::hash(expected)? {
        return Err("Предложение изменилось. Повторите план.".into());
    }
    let parent = destination::Directory::acquire(output.parent().ok_or(BAD)?)?;
    fs::create_dir(output).map_err(|_| BAD)?;
    let dir = destination::Directory::acquire(output)?;
    super::publication::boundary(MARKER, "root-created")?;
    for (name, data) in &archive.files {
        parent.check()?;
        dir.check()?;
        bundle::create(&output.join(name), data)?;
    }
    archive.verify(output, false)?;
    let manifest = archive.manifest;
    drop(archive.files);
    if Archive::source(root, &origin, format)?.manifest != manifest {
        return Err("Источник изменился. Копия не готова.".into());
    }
    parent.check()?;
    dir.check()?;
    super::publication::ready(&dir, output, MARKER, &manifest)?;
    check(output, expected)?;
    println!("Созданы отдельные копии. Автоматического восстановления и проигрывания нет.");
    Ok(())
}

fn load_checked(output: &Path, expected: &str) -> Result<Archive> {
    checked_path(output)?;
    let dir = destination::Directory::acquire(output)?;
    let manifest = read(&output.join(MARKER), MANIFEST_LIMIT)?;
    if sha256(&manifest) != revision_check::hash(expected)? {
        return Err(BAD.into());
    }
    let mut lines = text(&manifest)?.lines();
    let format = Format::parse(lines.next())?;
    let origin = Origin::parse(
        lines
            .next()
            .and_then(|s| s.strip_prefix("origin="))
            .ok_or(BAD)?,
    )?;
    let index = match &origin {
        Origin::Previous => None,
        Origin::History { .. } => Some(read(&output.join("history-index.json"), INDEX_LIMIT)?),
    };
    let archive = Archive::build(
        format,
        &origin,
        optional(&output.join("primary.json"), LIMIT)?,
        optional(&output.join("backup.json"), LIMIT)?,
        index,
    )?;
    if archive.manifest != manifest {
        return Err(BAD.into());
    }
    archive.verify(output, true)?;
    dir.check()?;
    Ok(archive)
}

pub(super) fn check(output: &Path, expected: &str) -> Result<()> {
    load_checked(output, expected)?;
    println!("Архив черновиков проверен, рабочий профиль не изменён.");
    Ok(())
}

/// Reopen one operator-selected saved V2 archive without its old source.
/// Its own bounded marker identifies the expected inventory; load_checked
/// reconstructs the archive and checks every exact byte before reporting it.
fn saved_report(output: &Path) -> Result<String> {
    checked_path(output)?;
    let guard = destination::Directory::acquire(output)?;
    let manifest = read(&output.join(MARKER), MANIFEST_LIMIT)?;
    let format = Format::parse(text(&manifest)?.lines().next())?;
    if format == Format::V1 {
        return Err(pianino_neon::saved_draft::V1_UNSUPPORTED.into());
    }
    let archive = load_checked(output, &hex(&sha256(&manifest)))?;
    let report = pianino_neon::saved_draft::Archive::report(
        &archive.manifest,
        archive.files.get("history-index.json").map(Vec::as_slice),
    )?;
    // Neither a replacement directory nor a changed member after capture
    // can turn the observed bytes into a successful new proposal.
    archive.verify(output, true)?;
    guard.check()?;
    Ok(report)
}

pub(super) fn inspect_saved(output: &Path) -> Result<()> {
    print!("{}", saved_report(output)?);
    Ok(())
}

/// Typed view for profile packaging. The same complete V2 verification is
/// used by the saved-archive screen; no helper command is invoked recursively.
pub(super) fn saved(output: &Path) -> Result<pianino_neon::saved_draft::Archive> {
    pianino_neon::saved_draft::Archive::parse_report(&saved_report(output)?)
}

#[cfg(test)]
pub(super) fn stage_fixture_v2(source: &Path, output: &Path) -> Result<[u8; 32]> {
    let archive = Archive::source(source, &Origin::Previous, Format::V2)?;
    let digest = sha256(&archive.manifest);
    stage_v2(source, None, &hex(&digest), output)?;
    Ok(digest)
}

/// Select exact, already verified native project images. Never open a path
/// named by the operator or inside the legacy JSON. An unavailable or
/// duplicated choice refuses the whole request before a working copy exists.
pub(super) fn selected(output: &Path, expected: &str, names: &[&str]) -> Result<Vec<Vec<u8>>> {
    let mut archive = load_checked(output, expected)?;
    names
        .iter()
        .map(|name| {
            if selection_label(name).is_none() {
                return Err(BAD.into());
            }
            archive.files.remove(*name).ok_or_else(|| BAD.into())
        })
        .collect()
}

pub(super) fn selection_label(name: &str) -> Option<&'static str> {
    Some(match name {
        "primary.pianino" => "Основной черновик",
        "primary-score.pianino" => "Основная партия",
        "primary-text.pianino" => "Основной текст",
        "primary-midi.pianino" => "Основная копия MIDI",
        "backup.pianino" => "Резервный черновик",
        "backup-score.pianino" => "Резервная партия",
        "backup-text.pianino" => "Резервный текст",
        "backup-midi.pianino" => "Резервная копия MIDI",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quote(value: &str) -> String {
        let mut out = String::from("\"");
        for c in value.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\r' => out.push_str("\\r"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                _ => out.push(c),
            }
        }
        out.push('"');
        out
    }

    fn fixture(raw: &str) -> Vec<u8> {
        let document = include_str!("../../../../../fixtures/t08-tail.autoplay")
            .split_once('\n')
            .unwrap()
            .1
            .trim();
        let snapshot = format!(
            "{{\"Document\":{document},\"HasRawDraft\":true,\"RawNotation\":{},\"ManualMidiBackup\":{document},\"Source\":\"C:/not-opened/secret.mid\"}}",
            quote(raw)
        );
        format!(
            "{{\"Sha256\":\"{}\",\"Snapshot\":{},\"Version\":1}}",
            hex(&sha256(snapshot.as_bytes())),
            quote(&snapshot)
        )
        .into_bytes()
    }

    #[test]
    fn exact_raw_text_and_original_midi_backup_are_independent() {
        let raw = "; Кириллица 🎹\r\n[tu";
        let primary = fixture(raw);
        let archive = Archive::build(
            Format::V1,
            &Origin::Previous,
            Some(primary.clone()),
            Some(b"damaged".to_vec()),
            None,
        )
        .unwrap();
        assert_eq!(archive.files["primary.json"], primary);
        assert_eq!(archive.files["backup.json"], b"damaged");
        assert!(!archive.files.contains_key("backup.pianino"));
        let doc = writing::open(&archive.files["primary.pianino"])
            .unwrap()
            .unwrap();
        assert_eq!(doc.draft.text, raw);
        assert!(doc.draft.resume && doc.active.is_none());
        assert!(archive.files.contains_key("primary-midi.pianino"));
        let marker = text(&archive.manifest).unwrap();
        assert!(marker.contains("primary=converted-separate-midi\n"));
        assert!(marker.contains("backup=review-envelope\n"));
        assert!(!marker.contains("secret.mid") && !marker.contains(raw));
    }

    #[test]
    fn changed_snapshot_and_unindexed_versions_are_not_trusted() {
        let data = fixture("[tu");
        let corrupt = text(&data).unwrap().replace("[tu", "[op");
        assert!(decode(corrupt.as_bytes()).is_err());
        let id = "a".repeat(32);
        let index = format!(
            "[{{\"Id\":\"{id}\",\"Signature\":\"{}\",\"DocumentKey\":\"{}\",\"Bytes\":{}}}]",
            hex(&sha256(&data)).to_uppercase(),
            "b".repeat(64),
            data.len()
        );
        let origin = Origin::new(Some((&id, "primary"))).unwrap();
        assert!(
            Archive::build(
                Format::V1,
                &origin,
                Some(data.clone()),
                None,
                Some(index.clone().into_bytes())
            )
            .is_ok()
        );
        assert!(
            Archive::build(
                Format::V1,
                &origin,
                Some(corrupt.into_bytes()),
                None,
                Some(index.into_bytes())
            )
            .is_err()
        );
        assert!(Origin::new(Some(("../outside", "primary"))).is_err());
    }
}
