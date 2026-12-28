//! Read-only P05 catalogue. Each store keeps its own identity and failure.
//! A summary hash without a version cannot prove the modern input context;
//! detailed comparisons require the exact saved context and musical plan.
use super::{Row, format, records, snapshot};
use crate::session::attempt_review::{self, Detail, Receipt, Store, Summary};
use pianino_assist::Score;
use pianino_preview::{
    RATE,
    practice::{Level, ReviewOutcome},
};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

#[path = "catalog/detail.rs"]
pub(crate) mod detail;
#[path = "catalog/link.rs"]
pub(crate) mod link;

#[cfg(test)]
#[path = "catalog/tests.rs"]
mod tests;

const CANCELLED: &str = "Чтение истории отменено.";
const LEGACY: &str = "Сводка хранит хеш партии без версии его состава. Полная сопоставимость раскладки, профиля и условий не подтверждена; вывод об улучшении не делается. Для точного сравнения сохраните подробные разборы двух завершённых попыток.";

pub(crate) fn check(stop: &AtomicBool) -> Result<(), &'static str> {
    if stop.load(Ordering::Acquire) {
        Err(CANCELLED)
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    Attempts,
    Reviews,
    Records,
}

impl Section {
    pub const ALL: [Self; 3] = [Self::Attempts, Self::Reviews, Self::Records];

    pub fn title(self) -> &'static str {
        match self {
            Self::Attempts => "История попыток",
            Self::Reviews => "Сохранённые разборы",
            Self::Records => "Фиксированные рекорды",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Current,
    Backup,
    Unavailable(String),
}

pub(crate) struct Rows<T> {
    pub items: Vec<T>,
    pub origin: Origin,
}

impl<T> Rows<T> {
    fn current(items: Vec<T>) -> Self {
        Self {
            items,
            origin: Origin::Current,
        }
    }

    fn failed(reason: impl Into<String>) -> Self {
        Self {
            items: Vec::new(),
            origin: Origin::Unavailable(reason.into()),
        }
    }
}

#[derive(Clone)]
pub(crate) struct Attempt {
    pub id: u128,
    fields: Vec<String>,
}

impl Attempt {
    fn from_row(row: Row) -> Self {
        Self {
            id: row.id,
            fields: row.fields,
        }
    }

    fn field(&self, index: usize) -> &str {
        self.fields.get(index).map_or("", String::as_str)
    }

    fn date(&self) -> String {
        self.field(0)
            .parse()
            .map_or_else(|_| "Время не указано".into(), utc_ms)
    }

    pub fn label(&self) -> String {
        format!(
            "{} · {} · {}% · {} · {} очков",
            self.date(),
            text(self.field(1), 100),
            text(self.field(4), 8),
            text(self.field(3), 30),
            text(self.field(18), 30)
        )
    }

    fn description(&self) -> String {
        let range = match (self.field(8).parse::<u64>(), self.field(9).parse::<u64>()) {
            (Ok(start), Ok(end)) if start < end => format!("{} — {}", clock(start), clock(end)),
            _ => "Границы не подтверждены в этой сводке".into(),
        };
        let rank = if self.field(3) == "Завершено" && !self.field(21).is_empty() {
            text(self.field(21), 30)
        } else {
            "не присвоен".into()
        };
        format!(
            concat!(
                "{}\r\n{} · {} · {} · темп {}% · участок {}\r\n",
                "Очки {} · точность {} · пропуски {} · лишние {} · лучшая серия {} · ранг {}\r\n",
                "Назначено {} · идеально {} · отлично {} · хорошо {} · потолок {} · уровень {}\r\n",
                "Поправка {} мкс · подсказки {}\r\nИтог: {}\r\nИдентификатор сводки: {:032x}\r\nПлан: {}"
            ),
            text(self.field(1), 1024),
            self.date(),
            text(self.field(2), 100),
            text(self.field(3), 100),
            text(self.field(4), 8),
            range,
            text(self.field(18), 30),
            percentage(self.field(20)),
            text(self.field(16), 20),
            text(self.field(17), 20),
            text(self.field(19), 20),
            rank,
            text(self.field(12), 20),
            text(self.field(13), 20),
            text(self.field(14), 20),
            text(self.field(15), 20),
            text(self.field(5), 80),
            text(self.field(6), 80),
            text(self.field(10), 30),
            match self.field(11) {
                "0" => "выключены",
                "1" => "включены",
                _ => "неизвестно",
            },
            text(self.field(22), 1024),
            self.id,
            text(self.field(7), 80)
        )
    }
}

#[derive(Clone)]
pub(crate) struct Fixed {
    pub entry: format::Entry,
    pub record: bool,
}

impl Fixed {
    fn label(&self) -> String {
        format!(
            "{} · {} · {} · {} очков",
            if self.record {
                "Рекорд"
            } else {
                "Исполнение"
            },
            text(&self.entry.completed, 40),
            text(&self.entry.song, 100),
            self.entry.score.points
        )
    }
}

pub(crate) struct Catalog {
    pub attempts: Rows<Attempt>,
    pub reviews: Rows<Summary>,
    pub records: Rows<Fixed>,
}

pub(crate) struct Selection {
    pub information: String,
    pub progress: String,
}

fn attempts(root: &Path) -> Rows<Attempt> {
    let main = snapshot(&root.join("practice.pnh"));
    match main {
        Ok(Some(value)) => Rows::current(
            value
                .rows
                .into_iter()
                .rev()
                .map(Attempt::from_row)
                .collect(),
        ),
        main => match snapshot(&root.join("practice.bak")) {
            Ok(Some(value)) => Rows {
                items: value
                    .rows
                    .into_iter()
                    .rev()
                    .map(Attempt::from_row)
                    .collect(),
                origin: Origin::Backup,
            },
            Ok(None) if main.is_ok() => Rows::current(Vec::new()),
            Ok(None) => Rows::failed(main.err().unwrap_or("История недоступна")),
            Err(reason) => Rows::failed(reason),
        },
    }
}

fn fixed(root: &Path) -> Rows<Fixed> {
    // Validate the parent chain even if this section has never been created.
    if let Err(reason) = Store::open(root.join("Records")) {
        return Rows::failed(reason);
    }
    let (history, backup) = match records::catalog(root) {
        Ok(value) => value,
        Err(reason) => return Rows::failed(reason),
    };
    let record_ids: std::collections::HashSet<_> =
        history.records.iter().map(|e| e.id.clone()).collect();
    let mut items: Vec<_> = history
        .records
        .into_iter()
        .map(|entry| Fixed {
            entry,
            record: true,
        })
        .chain(
            history
                .recent
                .into_iter()
                .filter(|e| !record_ids.contains(&e.id))
                .map(|entry| Fixed {
                    entry,
                    record: false,
                }),
        )
        .collect();
    items.sort_unstable_by(|a, b| {
        b.entry
            .completed
            .cmp(&a.entry.completed)
            .then(b.entry.id.cmp(&a.entry.id))
    });
    Rows {
        items,
        origin: if backup {
            Origin::Backup
        } else {
            Origin::Current
        },
    }
}

impl Catalog {
    pub fn read(root: &Path, stop: &AtomicBool) -> Result<Self, &'static str> {
        check(stop)?;
        // This existing Store constructor only validates directories; it
        // never creates them. It rejects symlinks/reparse points in parents.
        Store::open(root.to_owned())?;
        let attempts = attempts(root);
        check(stop)?;
        let reviews = match Store::open(root.join("AttemptReviews"))
            .and_then(|store| store.list_cancellable(stop))
        {
            Ok(rows) => Rows::current(rows),
            Err(reason) => Rows::failed(reason),
        };
        check(stop)?;
        let records = fixed(root);
        check(stop)?;
        Ok(Self {
            attempts,
            reviews,
            records,
        })
    }

    pub fn count(&self, section: Section) -> usize {
        match section {
            Section::Attempts => self.attempts.items.len(),
            Section::Reviews => self.reviews.items.len(),
            Section::Records => self.records.items.len(),
        }
    }

    pub fn origin(&self, section: Section) -> &Origin {
        match section {
            Section::Attempts => &self.attempts.origin,
            Section::Reviews => &self.reviews.origin,
            Section::Records => &self.records.origin,
        }
    }

    pub fn status(&self, section: Section) -> String {
        let suffix = match self.origin(section) {
            Origin::Unavailable(reason) => {
                return format!(
                    "{}: {}. Другие разделы доступны отдельно.",
                    section.title(),
                    reason
                );
            }
            Origin::Backup => " · показан проверенный резерв; исходные файлы сохранены",
            Origin::Current => "",
        };
        if self.count(section) == 0 {
            let empty = match section {
                Section::Attempts => "Сводок пока нет. Завершите локальную тренировку.",
                Section::Reviews => "Подробных разборов пока нет. Сохраните разбор после попытки.",
                Section::Records => {
                    "Фиксированных результатов пока нет. Нужна завершённая партия на рекорд при 100%."
                }
            };
            format!("{empty}{suffix}")
        } else {
            format!(
                "{} · записей {}{suffix}",
                section.title(),
                self.count(section)
            )
        }
    }

    pub fn label(&self, section: Section, index: usize) -> Option<String> {
        match section {
            Section::Attempts => self.attempts.items.get(index).map(Attempt::label),
            Section::Reviews => self.reviews.items.get(index).map(|row| {
                format!(
                    "{} · {} · {}{} · событий {}",
                    utc_ms(u128::from(row.created_ms)),
                    text(&row.title, 100),
                    outcome(row.outcome),
                    match row.mode {
                        pianino_preview::practice::ReviewMode::GameFixed => " · Игровой Assist",
                        pianino_preview::practice::ReviewMode::GameAdaptive =>
                            " · Адаптивный игровой Assist",
                        _ => "",
                    },
                    row.event_count
                )
            }),
            Section::Records => self.records.items.get(index).map(Fixed::label),
        }
    }

    pub fn selection(&self, section: Section, index: usize) -> Option<Selection> {
        match section {
            Section::Attempts => self.attempts.items.get(index).map(|row| Selection {
                information: row.description(),
                progress: if row.field(3) == "Завершено" { LEGACY.into() } else {
                    format!("Попытка прервана. Полноценный ранг и сообщение об улучшении не присваиваются.\r\n{LEGACY}")
                },
            }),
            Section::Reviews => self.reviews.items.get(index).map(|row| Selection {
                information: format!("{}\r\n{} · {} · событий {}\r\n{}\r\nРазбор {:032x}", text(&row.title, 1024), utc_ms(u128::from(row.created_ms)), outcome(row.outcome), row.event_count, score(row.score), row.receipt.id),
                progress: "Проверяем точный сохранённый план и контекст выбранного разбора…".into(),
            }),
            Section::Records => self.records.items.get(index).map(|row| {
                let e = &row.entry;
                let previous = self.records.items.iter().filter(|other| {
                    let p = &other.entry;
                    p.id != e.id && (p.completed.as_str(), p.id.as_str()) < (e.completed.as_str(), e.id.as_str())
                        && p.chart == e.chart && (p.level, p.user, p.program) == (e.level, e.user, e.program)
                }).max_by(|a, b| a.entry.completed.cmp(&b.entry.completed).then(a.entry.id.cmp(&b.entry.id)));
                let progress = previous.map_or_else(
                    || "Предыдущего сохранённого исполнения этой фиксированной партии нет.".into(),
                    |old| difference(&old.entry.completed, old.entry.score, e.score,
                        "Одинаковый фиксированный идентификатор партии, уровень, число нот и темп 100%"));
                Selection {
                    information: format!("{}\r\n{} · {} · уровень {} · темп 100%\r\n{}\r\nНоты игрока {} · сопровождение {}\r\nФиксированная партия: {}\r\nРезультат: {}", text(&e.song, 1024), text(&e.completed, 40), if row.record { "Лучший сохранённый результат этой партии" } else { "Завершённое фиксированное исполнение" }, Level::ALL.get(e.level as usize).map_or("неизвестен", |level| level.label()), score(e.score), e.user, e.program, e.chart, e.id),
                    progress: format!("{progress}\r\nЗапись рекорда не хранит отдельные дату и условия измерения профиля. С адаптивной историей не сравнивается."),
                }
            }),
        }
    }
}

pub(crate) fn text(value: &str, limit: usize) -> String {
    let mut chars = value.chars();
    let mut result: String = chars
        .by_ref()
        .take(limit)
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

fn percentage(value: &str) -> String {
    if value.is_empty() {
        "нет данных".into()
    } else {
        format!("{}%", text(value, 20))
    }
}

pub(crate) fn clock(frame: u64) -> String {
    let ms = u128::from(frame) * 1000 / u128::from(RATE);
    format!("{}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

pub(crate) fn utc_ms(ms: u128) -> String {
    if ms == 0 {
        return "Время не указано".into();
    }
    ms.checked_mul(1_000_000)
        .and_then(|ns| records::timestamp(ns).ok())
        .map(|date| format!("{} UTC", date[..19].replace('T', " ")))
        .unwrap_or_else(|| "Время вне поддерживаемого диапазона".into())
}

pub(crate) fn outcome(value: ReviewOutcome) -> &'static str {
    match value {
        ReviewOutcome::Completed => "Завершено",
        ReviewOutcome::Interrupted => "Прервано",
    }
}

pub(crate) fn score(value: Score) -> String {
    let r = value.results;
    let accuracy = r
        .accuracy()
        .map_or_else(|| "нет данных".into(), |v| format!("{:.2}%", v * 100.));
    format!(
        "Очки {} · точность {} · пропуски {} · лишние {} · лучшая серия {}",
        value.points, accuracy, r.miss, r.wrong, value.best_combo
    )
}

pub(crate) fn difference(date: &str, previous: Score, current: Score, basis: &str) -> String {
    let accuracy = previous
        .results
        .accuracy()
        .zip(current.results.accuracy())
        .map_or_else(
            || "точность: нет данных".into(),
            |(old, new)| format!("точность {:+.2} п.п.", (new - old) * 100.),
        );
    format!(
        "Сравнение с {}: очки {:+}, {}, пропуски {:+}, лишние {:+}.\r\nОснование: {}.",
        text(date, 50),
        i128::from(current.points) - i128::from(previous.points),
        accuracy,
        i64::from(current.results.miss) - i64::from(previous.results.miss),
        i64::from(current.results.wrong) - i64::from(previous.results.wrong),
        basis
    )
}
