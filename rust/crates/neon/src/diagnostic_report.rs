//! Bounded, typed preview of the local diagnostic companion's public receipt.
//! Never display a worker's untyped stdout as report contents or authority.
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    path::PathBuf,
};

pub const LIMIT: usize = 32 * 1024 * 1024;
const BAD: &str = "Некорректный или неполный состав диагностического отчёта.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub fingerprint: String,
    pub archive_bytes: usize,
    pub files: BTreeMap<String, usize>,
}

/// The UI captures every explicitly selected source and destination before
/// starting work. A different choice cannot reuse an earlier confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub profile: PathBuf,
    pub attempt: Option<PathBuf>,
    pub recognition: Option<PathBuf>,
    pub output: PathBuf,
}

impl Selection {
    pub fn sections(&self) -> String {
        let mut sections = String::from("system,queue,runtime,p09,storage");
        if self.attempt.is_some() {
            sections.push_str(",attempts");
        }
        if self.recognition.is_some() {
            sections.push_str(",recognition");
        }
        sections
    }

    pub fn plan_args(&self) -> Vec<OsString> {
        vec![
            "--plan-diagnostics".into(),
            self.profile.clone().into_os_string(),
            self.sections().into(),
            self.attempt
                .as_ref()
                .map_or_else(|| "-".into(), |p| p.as_os_str().to_owned()),
            self.recognition
                .as_ref()
                .map_or_else(|| "-".into(), |p| p.as_os_str().to_owned()),
        ]
    }

    pub fn export_args(&self, plan: &Plan) -> Vec<OsString> {
        let mut args = self.plan_args();
        args[0] = "--export-diagnostics".into();
        args.extend([
            plan.fingerprint.clone().into(),
            self.output.clone().into_os_string(),
        ]);
        args
    }
}

/// Revocation also covers a pending response. A successful late response
/// after Cancel, a changed source, or Close is never a new authorization.
#[derive(Default)]
pub struct Review {
    revision: u64,
    reviewed: Option<(Selection, Plan)>,
}

impl Review {
    pub fn invalidate(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.reviewed = None;
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn available(&self) -> bool {
        self.reviewed.is_some()
    }
    pub fn accept(&mut self, revision: u64, selection: Selection, plan: Plan) -> bool {
        if revision != self.revision {
            return false;
        }
        self.reviewed = Some((selection, plan));
        true
    }
    pub fn take(&mut self, selection: &Selection) -> Result<Plan, &'static str> {
        let reviewed = self
            .reviewed
            .take()
            .ok_or("Сначала просмотрите состав отчёта.")?;
        if &reviewed.0 != selection {
            return Err("Выбор изменился. Просмотрите состав отчёта заново.");
        }
        Ok(reviewed.1)
    }
}

fn number(value: &str, max: usize) -> Result<usize, &'static str> {
    let n: usize = value.parse().map_err(|_| BAD)?;
    if n > max || n.to_string() != value {
        return Err(BAD);
    }
    Ok(n)
}

pub fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn label(name: &str) -> Option<&'static str> {
    Some(match name {
        "report.txt" => "Состав и контрольные суммы",
        "system.txt" => "Версия и среда приложения",
        "queue.txt" => "Состояние музыкальной очереди",
        "runtime.txt" => "Технические журналы сеансов",
        "p09.txt" => "Результат исполнения с акапеллой",
        "storage.txt" => "Объём данных по категориям",
        "attempts.txt" => "Выбранная попытка переноса",
        "recognition.txt" => "Очередь распознавания и попытки",
        _ => return None,
    })
}

impl Plan {
    pub fn parse(text: &str, sections: &str) -> Result<Self, &'static str> {
        if text.len() > 4096 || !text.ends_with('\n') || text.contains('\r') {
            return Err(BAD);
        }
        let mut expected = BTreeSet::from(["report.txt".to_owned()]);
        for section in sections.split(',') {
            let file = format!("{section}.txt");
            if section == "report" || label(&file).is_none() || !expected.insert(file) {
                return Err(BAD);
            }
        }
        let mut lines = text.lines();
        if lines.next() != Some("PIANINO-DIAGNOSTIC-PLAN-1") {
            return Err(BAD);
        }
        let mut files = BTreeMap::new();
        let mut next = lines.next().ok_or(BAD)?;
        while let Some(row) = next.strip_prefix("include=") {
            let (name, bytes) = row.split_once(";bytes=").ok_or(BAD)?;
            if !expected.contains(name) || files.contains_key(name) {
                return Err(BAD);
            }
            let max = match name {
                "recognition.txt" | "p09.txt" => 8192,
                "runtime.txt" => LIMIT,
                _ => 1024 * 1024,
            };
            files.insert(name.to_owned(), number(bytes, max)?);
            next = lines.next().ok_or(BAD)?;
        }
        if files.keys().cloned().collect::<BTreeSet<_>>() != expected
            || next != "exclude=raw-logs,cookies,tokens,keys,urls,user-text,recordings,songs,models"
        {
            return Err(BAD);
        }
        let archive_bytes = number(
            lines
                .next()
                .and_then(|s| s.strip_prefix("archive.bytes="))
                .ok_or(BAD)?,
            LIMIT + 4096,
        )?;
        if archive_bytes == 0 || files.values().sum::<usize>() > LIMIT {
            return Err(BAD);
        }
        let fingerprint = lines
            .next()
            .and_then(|s| s.strip_prefix("plan.sha256="))
            .filter(|s| digest(s))
            .ok_or(BAD)?
            .to_owned();
        if lines.next() != Some("writes=none")
            || lines.next() != Some("network=none")
            || lines.next().is_some()
        {
            return Err(BAD);
        }
        Ok(Self {
            fingerprint,
            archive_bytes,
            files,
        })
    }

    pub fn preview(&self) -> String {
        let mut text = String::from("В локальный ZIP войдут:\r\n");
        for (name, bytes) in &self.files {
            text.push_str(&format!(
                "• {} — {} байт\r\n",
                label(name).unwrap_or("Неизвестный раздел"),
                bytes
            ));
        }
        text.push_str(&format!("\r\nРазмер архива: {} байт.\r\nПесни, аудио, пути, токены и сырые сторонние журналы исключены.\r\nОтчёт никуда не отправляется.", self.archive_bytes));
        text
    }
}

pub fn export_receipt(text: &str) -> Result<&str, &'static str> {
    let value = text
        .strip_prefix("Отчёт SHA-256: ")
        .and_then(|v| v.strip_suffix("\nОтчёт сохранён локально; отправки не было.\n"))
        .filter(|value| digest(value))
        .ok_or(BAD)?;
    Ok(value)
}

pub fn checked(text: &str) -> bool {
    text == "Диагностический архив проверен без записи.\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    fn receipt() -> String {
        format!(
            "PIANINO-DIAGNOSTIC-PLAN-1\ninclude=queue.txt;bytes=40\ninclude=recognition.txt;bytes=400\ninclude=report.txt;bytes=200\nexclude=raw-logs,cookies,tokens,keys,urls,user-text,recordings,songs,models\narchive.bytes=1024\nplan.sha256={}\nwrites=none\nnetwork=none\n",
            "a".repeat(64)
        )
    }
    #[test]
    fn report_preview_requires_exact_selected_inventory_and_refuses_private_worker_text() {
        let text = receipt();
        let parsed = Plan::parse(&text, "queue,recognition").unwrap();
        assert!(parsed.preview().contains("Очередь распознавания и попытки"));
        assert!(!parsed.preview().contains(&parsed.fingerprint));
        for invalid in [
            text.replace("include=queue.txt;bytes=40\n", ""),
            text.replace("queue.txt", "private-token.txt"),
            text.replace("bytes=400", "bytes=8193"),
            text.replace("bytes=40\n", "bytes=040\n"),
            text.replace("network=none", "network=sent"),
            format!("{text}private text\n"),
            text.replace(
                "include=report.txt;bytes=200\n",
                "include=report.txt;bytes=200\ninclude=report.txt;bytes=200\n",
            ),
        ] {
            assert!(Plan::parse(&invalid, "queue,recognition").is_err());
        }
        assert!(Plan::parse(&text, "queue").is_err());
        assert!(Plan::parse(&text, "queue,recognition,recognition").is_err());
    }
    #[test]
    fn export_requires_receipt_and_independent_exact_readback() {
        let exact = format!(
            "Отчёт SHA-256: {}\nОтчёт сохранён локально; отправки не было.\n",
            "c".repeat(64)
        );
        assert_eq!(export_receipt(&exact).unwrap(), "c".repeat(64));
        assert!(export_receipt(&exact.replace('c', "C")).is_err());
        assert!(export_receipt(&(exact + "extra\n")).is_err());
        assert!(checked("Диагностический архив проверен без записи.\n"));
        assert!(!checked("report saved"));
    }

    #[test]
    fn changed_choices_cancel_and_consumed_review_never_authorize_late_export() {
        let selection = Selection {
            profile: "profile".into(),
            attempt: None,
            recognition: Some("recognition".into()),
            output: "new-output".into(),
        };
        let plan = Plan::parse(&receipt(), "queue,recognition").unwrap();
        let mut review = Review::default();
        let old = review.revision();
        review.invalidate();
        assert!(!review.accept(old, selection.clone(), plan.clone()));
        assert!(!review.available());
        assert!(review.accept(review.revision(), selection.clone(), plan.clone()));
        let mut different = selection.clone();
        different.output = "other-output".into();
        assert!(review.take(&different).is_err());
        assert!(!review.available());
        assert!(review.accept(review.revision(), selection.clone(), plan));
        assert!(review.take(&selection).is_ok());
        assert!(review.take(&selection).is_err());
        let args = selection.plan_args();
        assert_eq!(
            args.iter().map(|s| s.to_str().unwrap()).collect::<Vec<_>>(),
            [
                "--plan-diagnostics",
                "profile",
                "system,queue,runtime,p09,storage,recognition",
                "-",
                "recognition"
            ]
        );
        let mut plain = selection;
        plain.recognition = None;
        assert_eq!(plain.plan_args().last().unwrap(), "-");
        assert!(!plain.sections().contains("recognition"));
    }
}
