//! Bounded read-only proposal for reopening an already sealed draft archive.
//! The producer verifies the complete archive. This reader binds its exact
//! manifest and embedded history index without weakening the K/L readers.
//! Opening still requires a fresh companion check and exact project bytes.
use crate::{
    draft_transfer::Plan,
    history_transfer::{INDEX_LIMIT, Index, IndexKind, Selection, valid_id},
};
use pianino_midi::project_file::sha256;

const HEADER: &str = "PIANINO-SAVED-DRAFT-1\n";
const MANIFEST_LIMIT: usize = 8192;
pub const REPORT_LIMIT: usize = INDEX_LIMIT + MANIFEST_LIMIT + 512;
const BAD: &str = "Сохранённый архив не подтверждён. Повторите проверку папки.";
pub const V1_UNSUPPORTED: &str =
    "Архив версии 1 пока не поддерживает повторное открытие в мастере. Выберите архив версии 2.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Previous,
    History(Selection),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Archive {
    pub format: u8,
    pub plan: Plan,
    pub origin: Origin,
}

impl Archive {
    /// Encode verified archive metadata and the exact saved index. Original
    /// draft envelopes are excluded; paths inside index extensions are data
    /// only and never become an instruction to read another file.
    pub fn report(manifest: &[u8], index: Option<&[u8]>) -> Result<String, String> {
        if manifest.len() > MANIFEST_LIMIT || index.is_some_and(|v| v.len() > INDEX_LIMIT) {
            return Err(BAD.into());
        }
        let manifest = std::str::from_utf8(manifest).map_err(|_| BAD)?;
        let index = std::str::from_utf8(index.unwrap_or_default()).map_err(|_| BAD)?;
        let origin = manifest
            .split_terminator('\n')
            .nth(1)
            .and_then(|line| line.strip_prefix("origin="))
            .ok_or(BAD)?;
        let digest = hex(&sha256(manifest.as_bytes()));
        let report = format!(
            "{HEADER}format=2\norigin={origin}\nmanifest.bytes={}\nmanifest.sha256={digest}\nindex.bytes={}\n{manifest}{index}",
            manifest.len(),
            index.len(),
        );
        Self::parse_report(&report)?;
        Ok(report)
    }

    pub fn parse_report(report: &str) -> Result<Self, String> {
        if report.len() > REPORT_LIMIT {
            return Err(BAD.into());
        }
        let mut fields = report.strip_prefix(HEADER).ok_or(BAD)?.splitn(6, '\n');
        match fields.next() {
            Some("format=2") => (),
            Some("format=1") => return Err(V1_UNSUPPORTED.into()),
            _ => return Err(BAD.into()),
        }
        let origin = field(fields.next(), "origin=")?;
        let size = number(field(fields.next(), "manifest.bytes=")?, MANIFEST_LIMIT)?;
        let digest = field(fields.next(), "manifest.sha256=")?;
        let index_size = number(field(fields.next(), "index.bytes=")?, INDEX_LIMIT)?;
        let body = fields.next().ok_or(BAD)?.as_bytes();
        if size == 0 || body.len() != size + index_size {
            return Err(BAD.into());
        }
        let (manifest, raw_index) = body.split_at(size);
        if hex(&sha256(manifest)) != digest {
            return Err("Манифест сохранённого архива изменился. Повторите проверку.".into());
        }
        let manifest = std::str::from_utf8(manifest).map_err(|_| BAD)?;
        let draft_report = format!(
            "{manifest}Черновики SHA-256: {digest}\nТолько предложение. Источник не изменён.\n",
        );
        let (plan, origin) = if origin == "previous" {
            if !raw_index.is_empty() {
                return Err(BAD.into());
            }
            (Plan::parse(&draft_report)?, Origin::Previous)
        } else {
            let mut parts = origin.split(':');
            if parts.next() != Some("history") {
                return Err(BAD.into());
            }
            let kind = IndexKind::parse(parts.next().ok_or(BAD)?)?;
            let id = parts.next().ok_or(BAD)?;
            if !valid_id(id) || parts.next().is_some() || raw_index.is_empty() {
                return Err(BAD.into());
            }
            let index = Index::from_bytes(kind, raw_index)?;
            let selection = index.select(id).ok_or(BAD)?;
            (
                Plan::parse_history(&draft_report, &selection)?,
                Origin::History(selection),
            )
        };
        Ok(Self {
            format: 2,
            plan,
            origin,
        })
    }

    pub fn origin_label(&self) -> String {
        match &self.origin {
            Origin::Previous => "Сохранённый черновик прежней версии".into(),
            Origin::History(selection) => format!(
                "Сохранённая версия {} · {}",
                selection.entry.id,
                selection.kind.label(),
            ),
        }
    }
}

fn field<'a>(line: Option<&'a str>, prefix: &str) -> Result<&'a str, String> {
    line.and_then(|line| line.strip_prefix(prefix))
        .ok_or_else(|| BAD.into())
}

fn number(value: &str, limit: usize) -> Result<usize, String> {
    if value.is_empty()
        || value.len() > 7
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(BAD.into());
    }
    value
        .parse::<usize>()
        .ok()
        .filter(|value| *value <= limit)
        .ok_or_else(|| BAD.into())
}

fn hex(value: &[u8; 32]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[path = "saved_draft_tests.rs"]
mod tests;
