//! Read-only library diagnostics. This receipt never authorizes migration.
//! Only a complete profile-plan response with exit 3 can open its UI viewer.
use std::collections::HashSet;

pub const HEADER: &str = "PIANINO-LIBRARY-CHECK-1";
pub const END: &str = "END-PIANINO-LIBRARY-CHECK-1";
pub const INTRO: &str = "Pianino · предварительная инвентаризация (без записи)";
pub const BLOCKED: &str =
    "Состояние: Нужно проверить. Ни один файл не записан. План не разрешает активацию.";
pub const OUTPUT_LIMIT: usize = 16 * 1024 * 1024;
pub const PAGE_LINES: usize = 11;
const LIMIT: usize = 10_000;
const BAD: &str = "Некорректный отчёт проверки библиотеки.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Index {
    Ready,
    Missing,
    Unselected,
    Invalid,
}
impl Index {
    fn code(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Missing => "missing",
            Self::Unselected => "unselected",
            Self::Invalid => "invalid",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    Document,
    Identity,
    Original,
    Metadata,
}
impl Component {
    fn code(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Identity => "identity",
            Self::Original => "original",
            Self::Metadata => "metadata",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Document => "Документ",
            Self::Identity => "Разные записи с одинаковыми байтами",
            Self::Original => "Оригинал MIDI",
            Self::Metadata => "Сведения и обложка",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub bytes: usize,
    pub sha256: String,
    pub notes: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub id: String,
    pub source: Option<Source>,
    pub problems: Vec<(Component, String)>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub index: Index,
    pub notes: Vec<String>,
    pub records: Vec<Record>,
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn reason(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= 256 && !s.chars().any(char::is_control)
}
fn number(s: &str, maximum: usize) -> Result<usize, &'static str> {
    let n: usize = s.parse().map_err(|_| BAD)?;
    if n > maximum || n.to_string() != s {
        return Err(BAD);
    }
    Ok(n)
}
fn field<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    prefix: &str,
) -> Result<&'a str, &'static str> {
    lines.next().and_then(|s| s.strip_prefix(prefix)).ok_or(BAD)
}

fn wrap(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut length = 0;
    for word in text.split_whitespace() {
        let chars: Vec<_> = word.chars().collect();
        if chars.len() > 48 {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            length = 0;
            for part in chars.chunks(48) {
                let chunk: String = part.iter().collect();
                if part.len() == 48 {
                    lines.push(chunk);
                } else {
                    line = chunk;
                    length = part.len();
                }
            }
            continue;
        }
        if length > 0 && length + 1 + chars.len() > 48 {
            lines.push(std::mem::take(&mut line));
            length = 0;
        }
        if length > 0 {
            line.push(' ');
            length += 1;
        }
        line.push_str(word);
        length += chars.len();
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

impl Report {
    pub fn new(index: Index) -> Self {
        Self {
            index,
            notes: Vec::new(),
            records: Vec::new(),
        }
    }
    pub fn blocked(&self) -> bool {
        matches!(self.index, Index::Invalid | Index::Unselected)
            || !self.notes.is_empty()
            || self.records.iter().any(|r| !r.problems.is_empty())
    }
    fn validate(&self) -> Result<(), &'static str> {
        if self.records.len() > LIMIT
            || self.notes.len() > 4
            || self.notes.iter().any(|s| !reason(s))
            || (self.index != Index::Ready && !self.records.is_empty())
        {
            return Err(BAD);
        }
        let mut ids = HashSet::new();
        for row in &self.records {
            if !hex(&row.id, 32)
                || !ids.insert(&row.id)
                || row.problems.len() > 3
                || row.problems.iter().any(|(_, s)| !reason(s))
            {
                return Err(BAD);
            }
            let mut components = HashSet::new();
            if row
                .problems
                .iter()
                .any(|(c, _)| !components.insert(c.code()))
            {
                return Err(BAD);
            }
            if let Some(source) = &row.source {
                if !(1..=16 * 1024 * 1024).contains(&source.bytes)
                    || !(1..=250_000).contains(&source.notes)
                    || !hex(&source.sha256, 64)
                    || row.problems.iter().any(|(c, _)| *c == Component::Document)
                {
                    return Err(BAD);
                }
            } else if !matches!(row.problems.as_slice(), [(Component::Document, _)]) {
                return Err(BAD);
            }
        }
        Ok(())
    }
    pub fn encode(&self) -> Result<String, &'static str> {
        self.validate()?;
        let mut s = format!(
            "{HEADER}\nindex={}\nnotes={}\n",
            self.index.code(),
            self.notes.len()
        );
        for note in &self.notes {
            s.push_str(&format!("note={note}\n"));
        }
        s.push_str(&format!("records={}\n", self.records.len()));
        for row in &self.records {
            let (bytes, digest, notes) = row
                .source
                .as_ref()
                .map_or((0, "-", 0), |s| (s.bytes, s.sha256.as_str(), s.notes));
            s.push_str(&format!(
                "record={};{bytes};{digest};{notes};{}\n",
                row.id,
                row.problems.len()
            ));
            for (component, reason) in &row.problems {
                s.push_str(&format!("issue={};{reason}\n", component.code()));
            }
        }
        s.push_str(END);
        s.push('\n');
        if s.len() > OUTPUT_LIMIT / 2 {
            return Err(BAD);
        }
        Ok(s)
    }
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > OUTPUT_LIMIT / 2 || !text.ends_with('\n') {
            return Err(BAD);
        }
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(BAD);
        }
        let index = match field(&mut lines, "index=")? {
            "ready" => Index::Ready,
            "missing" => Index::Missing,
            "unselected" => Index::Unselected,
            "invalid" => Index::Invalid,
            _ => return Err(BAD),
        };
        let mut report = Self::new(index);
        for _ in 0..number(field(&mut lines, "notes=")?, 4)? {
            report.notes.push(field(&mut lines, "note=")?.into());
        }
        for _ in 0..number(field(&mut lines, "records=")?, LIMIT)? {
            let fields: Vec<_> = field(&mut lines, "record=")?.split(';').collect();
            let [id, bytes, digest, notes, count] = fields.as_slice() else {
                return Err(BAD);
            };
            let bytes = number(bytes, 16 * 1024 * 1024)?;
            let notes = number(notes, 250_000)?;
            let source = if bytes == 0 && *digest == "-" && notes == 0 {
                None
            } else {
                Some(Source {
                    bytes,
                    sha256: (*digest).into(),
                    notes,
                })
            };
            let mut row = Record {
                id: (*id).into(),
                source,
                problems: Vec::new(),
            };
            for _ in 0..number(count, 3)? {
                let (kind, reason) = field(&mut lines, "issue=")?.split_once(';').ok_or(BAD)?;
                let kind = match kind {
                    "document" => Component::Document,
                    "identity" => Component::Identity,
                    "original" => Component::Original,
                    "metadata" => Component::Metadata,
                    _ => return Err(BAD),
                };
                row.problems.push((kind, reason.into()));
            }
            report.records.push(row);
        }
        if lines.next() != Some(END) || lines.next().is_some() {
            return Err(BAD);
        }
        report.validate()?;
        Ok(report)
    }
    pub fn from_blocked_output(code: Option<i32>, output: &str) -> Result<Self, &'static str> {
        if code != Some(3) || output.len() > OUTPUT_LIMIT || !output.ends_with('\n') {
            return Err(BAD);
        }
        let lines: Vec<_> = output.lines().collect();
        if lines.first() != Some(&INTRO) || lines.last() != Some(&BLOCKED) || lines.len() < 4 {
            return Err(BAD);
        }
        let digest = lines[lines.len() - 2]
            .strip_prefix("План SHA-256: ")
            .ok_or(BAD)?;
        if !hex(digest, 64)
            || lines
                .iter()
                .filter(|s| s.starts_with("План SHA-256: "))
                .count()
                != 1
            || lines
                .iter()
                .filter(|s| s.starts_with("Состояние: "))
                .count()
                != 1
        {
            return Err(BAD);
        }
        let begin: Vec<_> = lines
            .iter()
            .enumerate()
            .filter(|(_, s)| **s == HEADER)
            .map(|(i, _)| i)
            .collect();
        let end: Vec<_> = lines
            .iter()
            .enumerate()
            .filter(|(_, s)| **s == END)
            .map(|(i, _)| i)
            .collect();
        let ([start], [stop]) = (begin.as_slice(), end.as_slice()) else {
            return Err(BAD);
        };
        if start >= stop || *stop >= lines.len() - 2 {
            return Err(BAD);
        }
        let report = Self::parse(&(lines[*start..=*stop].join("\n") + "\n"))?;
        if !report.blocked() {
            return Err(BAD);
        }
        Ok(report)
    }
    pub fn summary(&self) -> String {
        match self.index {
            Index::Missing => "Основной индекс библиотеки отсутствует.".into(),
            Index::Unselected => "Индекс библиотеки не выбран или недоступен.".into(),
            Index::Invalid => "Выбранный индекс библиотеки повреждён или не поддерживается.".into(),
            Index::Ready => {
                let source = self.records.iter().filter(|r| r.source.is_some()).count();
                let ready = self
                    .records
                    .iter()
                    .filter(|r| r.problems.is_empty())
                    .count();
                format!(
                    "Записей: {} · исходников проверено: {source} · готовы: {ready} · с ошибками: {}",
                    self.records.len(),
                    self.records.len() - ready
                )
            }
        }
    }
    fn display_blocks(&self) -> Vec<(Option<String>, Vec<String>)> {
        let mut blocks: Vec<_> = self.notes.iter().map(|s| (None, wrap(s))).collect();
        for (i, record) in self.records.iter().enumerate() {
            let identity = format!("Запись {} · ID {}", i + 1, record.id);
            let mut raw = vec![identity.clone()];
            if let Some(source) = &record.source {
                raw.push(format!(
                    "Исходник проверен: {} байт; {} нот.",
                    source.bytes, source.notes
                ));
            }
            if record.problems.is_empty() {
                raw.push("Все необходимые вложения проверены.".into());
            }
            for (component, reason) in &record.problems {
                raw.push(format!("{}: {reason}", component.title()));
            }
            blocks.push((
                Some(identity),
                raw.into_iter().flat_map(|s| wrap(&s)).collect(),
            ));
        }
        blocks
    }
    pub fn display_lines(&self) -> Vec<String> {
        self.display_blocks()
            .into_iter()
            .flat_map(|(_, lines)| lines)
            .collect()
    }
    pub fn display_pages(&self) -> Vec<Vec<String>> {
        let mut pages = vec![Vec::new()];
        for (identity, lines) in self.display_blocks() {
            if lines.len() <= PAGE_LINES {
                if pages.last().unwrap().len() + lines.len() > PAGE_LINES {
                    pages.push(Vec::new());
                }
                pages.last_mut().unwrap().extend(lines);
                continue;
            }
            // An ordinary record stays together. A record larger than one
            // page starts a new page and repeats its ID on each continuation.
            if !pages.last().unwrap().is_empty() {
                pages.push(Vec::new());
            }
            let mut start = 0;
            while start < lines.len() {
                let page = pages.last_mut().unwrap();
                let stop = (start + PAGE_LINES - page.len()).min(lines.len());
                page.extend_from_slice(&lines[start..stop]);
                start = stop;
                if start < lines.len() {
                    pages.push(identity.iter().flat_map(|s| wrap(s)).collect());
                }
            }
        }
        pages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_wire_is_complete_bounded_and_never_accepts_other_process_outcomes() {
        let report = Report {
            index: Index::Ready,
            notes: vec![],
            records: vec![Record {
                id: "1".repeat(32),
                source: Some(Source {
                    bytes: 800,
                    sha256: "a".repeat(64),
                    notes: 3,
                }),
                problems: vec![
                    (Component::Original, "Файл отсутствует.".into()),
                    (Component::Metadata, "Обложка отсутствует.".into()),
                ],
            }],
        };
        let wire = report.encode().unwrap();
        assert_eq!(Report::parse(&wire).unwrap(), report);
        let output = format!(
            "{INTRO}\n{wire}План SHA-256: {}\n{BLOCKED}\n",
            "b".repeat(64)
        );
        assert_eq!(
            Report::from_blocked_output(Some(3), &output).unwrap(),
            report
        );
        for code in [None, Some(0), Some(1), Some(2)] {
            assert!(Report::from_blocked_output(code, &output).is_err());
        }
        for wrong in [
            output.replace("records=1", "records=2"),
            output.replace("index=ready", "index=unknown"),
            output.replace("issue=original", "issue=device"),
            output.replace(";800;", ";0800;"),
            output.replace(";2\nissue=", ";1\nissue="),
            output.replace(BLOCKED, "Состояние: Предпросмотр."),
            format!("{output}{HEADER}\n"),
            output.replace(HEADER, &format!("{HEADER}\n{HEADER}")),
            output.replace("План SHA-256: ", "План SHA-256: wrong"),
        ] {
            assert!(Report::from_blocked_output(Some(3), &wrong).is_err());
        }
        let mut oversized = report.clone();
        oversized.records[0].problems[0].1 = "x".repeat(257);
        assert!(oversized.encode().is_err());
        let mut duplicate = report.clone();
        duplicate.records.push(report.records[0].clone());
        assert!(duplicate.encode().is_err());
        let shown = report.display_lines();
        assert!(shown.iter().all(|s| s.chars().count() <= 48));
        assert!(shown.join("").contains("Обложка отсутствует."));
    }

    #[test]
    fn report_pages_keep_complete_small_records_and_wrap_at_word_boundaries() {
        let report = Report {
            index: Index::Ready,
            notes: vec![],
            records: (1..=3)
                .map(|n| Record {
                    id: format!("{n:032x}"),
                    source: Some(Source {
                        bytes: 100,
                        sha256: "a".repeat(64),
                        notes: 3,
                    }),
                    problems: match n {
                        1 => vec![(
                            Component::Metadata,
                            "Сведения или обложка отсутствуют.".into(),
                        )],
                        2 => vec![
                            (
                                Component::Original,
                                "Необычный, отсутствующий или заблокированный файл.".into(),
                            ),
                            (
                                Component::Metadata,
                                "Сведения или обложка отсутствуют.".into(),
                            ),
                        ],
                        _ => vec![],
                    },
                })
                .collect(),
        };
        let pages = report.display_pages();
        assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), [10, 3]);
        assert_eq!(pages[1][0], format!("Запись 3 · ID {:032x}", 3));
        assert_eq!(
            pages.into_iter().flatten().collect::<Vec<_>>(),
            report.display_lines()
        );
        assert_eq!(
            wrap("Сведения и обложка: Сведения или обложка отсутствуют."),
            ["Сведения и обложка: Сведения или обложка", "отсутствуют."]
        );
        assert_eq!(
            wrap("Оригинал MIDI: Необычный, отсутствующий или заблокированный файл."),
            [
                "Оригинал MIDI: Необычный, отсутствующий или",
                "заблокированный файл."
            ]
        );
    }

    #[test]
    fn long_record_repeats_identity_on_every_page_without_losing_details() {
        let identity = format!("Запись 1 · ID {:032x}", 1);
        let report = Report {
            index: Index::Ready,
            notes: vec![],
            records: vec![Record {
                id: format!("{:032x}", 1),
                source: Some(Source {
                    bytes: 100,
                    sha256: "a".repeat(64),
                    notes: 3,
                }),
                problems: [
                    Component::Identity,
                    Component::Original,
                    Component::Metadata,
                ]
                .into_iter()
                .map(|kind| {
                    (
                        kind,
                        "Отсутствует обязательное вложение ".repeat(7).trim().into(),
                    )
                })
                .collect(),
            }],
        };
        assert!(report.encode().is_ok());
        let pages = report.display_pages();
        assert!(pages.len() >= 2);
        for page in &pages {
            assert!(page.len() <= PAGE_LINES && page[0] == identity);
            assert!(page.iter().all(|s| s.chars().count() <= 48));
        }
        let details: Vec<_> = pages
            .into_iter()
            .flatten()
            .filter(|s| s != &identity)
            .collect();
        assert_eq!(
            details,
            report
                .display_lines()
                .into_iter()
                .skip(1)
                .collect::<Vec<_>>()
        );
        let continuous = "я".repeat(100);
        let lines = wrap(&continuous);
        assert_eq!(
            lines.iter().map(|s| s.chars().count()).collect::<Vec<_>>(),
            [48, 48, 4]
        );
        assert_eq!(lines.concat(), continuous);
        let last_identity = format!("Запись 10000 · ID {:032x}", 1);
        let context = wrap(&last_identity);
        assert!(context.iter().all(|s| s.chars().count() <= 48));
        assert_eq!(context.join(" "), last_identity);
    }
}
