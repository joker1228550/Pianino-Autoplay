//! Explicit storage overview and the existing legacy cache cleanup only.
//! The main window retains the supervisor until every child has exited.
mod access;
mod interaction;
mod linked;
pub(crate) use access::{Access, accessibility_activate};
pub(super) mod process;
mod worker;

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::fixture;

use super::{App, Handle, KillTimer, SetTimer, invalidate, recognition};
use pianino_neon::maintenance::{
    CacheCategory, CleanupOutcome, CleanupPlan, Counts, Mode, Selection, Usage,
};
use std::path::PathBuf;
use worker::{Finished, Job, Reply, Request, Reviewed, Scope};

pub(crate) use interaction::{close_guard, drain_on_shutdown, open, route};
pub(crate) use linked::{Menu, child_context, return_from_library, return_from_migration};

const TIMER: usize = 57;
const STALE: &str = "Область или выбор изменились. Результат не принят; повторите расчёт.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(isize)]
pub(crate) enum Stage {
    #[default]
    Idle,
    Scanning,
    Review,
    Confirm,
    Applying,
    Result,
    Error,
    Cancelling,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Hit {
    #[default]
    Native,
    Legacy,
    Path,
    Contents,
    Related,
    Backup,
    Migrate,
    Browser,
    BrowserOnline,
    BrowserVirtual,
    Search,
    List,
    Up,
    Down,
    Back,
    Cancel,
    Confirm,
    Primary,
    Row(usize),
}

impl Hit {
    pub fn metric(self) -> isize {
        match self {
            Self::Native => 0,
            Self::Legacy => 1,
            Self::Path => 2,
            Self::Search => 3,
            Self::List | Self::Row(_) => 4,
            Self::Up => 5,
            Self::Down => 6,
            Self::Back => 7,
            Self::Cancel => 8,
            Self::Confirm => 9,
            Self::Primary => 10,
            Self::Contents => 11,
            Self::Related => 12,
            Self::Backup => 13,
            Self::Migrate => 14,
            Self::Browser => 15,
            Self::BrowserOnline => 16,
            Self::BrowserVirtual => 17,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(isize)]
enum Exit {
    #[default]
    None,
    Panel,
    App,
}

pub(crate) struct Row {
    pub name: String,
    pub key: String,
    pub counts: Option<Counts>,
    pub category: Option<usize>,
    pub selected: bool,
    pub file: Option<usize>,
}

#[derive(Default)]
pub(crate) struct Panel {
    visit: access::Visit,
    consent: u64,
    pub show_files: bool,
    pub menu: linked::Menu,
    child: Option<linked::Child>,
    pub mode: Option<Mode>,
    pub root: Option<PathBuf>,
    pub selected: [bool; 2],
    pub focus: Hit,
    pub query: String,
    pub scroll: usize,
    pub cursor: usize,
    pub usage: Option<Usage>,
    pub outcome: Option<CleanupOutcome>,
    pub error: Option<String>,
    pub note: String,
    return_focus: Option<usize>,
    surrogate: Option<u16>,
    composing: bool,
    stage: Stage,
    generation: u64,
    reviewed: Option<Reviewed>,
    before_apply_cancelled: bool,
    exit: Exit,
    job: Option<Job>,
}

impl Panel {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn stage(&self) -> Stage {
        if self.job.as_ref().is_some_and(Job::cancelling) {
            Stage::Cancelling
        } else {
            self.stage
        }
    }

    pub fn plan(&self) -> Option<&CleanupPlan> {
        self.reviewed.as_ref().map(|reviewed| &reviewed.plan)
    }

    pub fn executing_plan(&self) -> Option<&CleanupPlan> {
        match &self.job.as_ref()?.request {
            Request::Apply(reviewed) => Some(&reviewed.plan),
            Request::Inspect(_) => None,
        }
    }

    fn selection(&self) -> Option<Selection> {
        match self.selected {
            [true, false] => Some(Selection::Pages),
            [false, true] => Some(Selection::Covers),
            [true, true] => Some(Selection::PagesAndCovers),
            [false, false] => None,
        }
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope {
            generation: self.generation,
            root: self.root.clone()?,
            mode: self.mode?,
            selection: self.selection(),
        })
    }

    fn invalidate_plan(&mut self) -> Result<(), String> {
        self.reviewed = None;
        self.consent = 0;
        self.show_files = false;
        self.outcome = None;
        self.before_apply_cancelled = false;
        self.error = None;
        self.stage = Stage::Idle;
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("Исчерпан счётчик изменений. Закройте панель и откройте её заново.")?;
        Ok(())
    }

    fn choose(&mut self, mode: Mode, root: PathBuf) -> Result<(), String> {
        if self.busy() {
            return Ok(());
        }
        if !root.is_absolute() {
            return Err("Выберите абсолютный путь к папке установки.".into());
        }
        self.invalidate_plan()?;
        self.mode = Some(mode);
        self.root = Some(root);
        self.selected = [false; 2];
        self.usage = None;
        self.query.clear();
        self.scroll = 0;
        self.cursor = 0;
        self.note = match mode {
            Mode::Native => "Рабочий профиль доступен только для обзора. Нажмите «Рассчитать».",
            Mode::LegacyPortable => "Выберите категории для очистки или рассчитайте только обзор.",
        }
        .into();
        Ok(())
    }

    fn toggle(&mut self, index: usize) -> Result<(), String> {
        if self.busy() || self.mode != Some(Mode::LegacyPortable) || index >= 2 {
            return Ok(());
        }
        self.invalidate_plan()?;
        self.selected[index] = !self.selected[index];
        self.note = "Выбор изменён. Нажмите «Рассчитать», чтобы получить новый план.".into();
        Ok(())
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::with_capacity(29);
        if self.show_files {
            if let Some(reviewed) = &self.reviewed {
                rows.extend(
                    reviewed
                        .manifest
                        .files
                        .iter()
                        .enumerate()
                        .map(|(index, file)| Row {
                            name: file.name.clone(),
                            key: file.relative_path(),
                            counts: Some(Counts {
                                files: 1,
                                logical_bytes: file.logical_bytes,
                            }),
                            category: None,
                            selected: false,
                            file: Some(index),
                        }),
                );
            }
        } else {
            if self.mode == Some(Mode::LegacyPortable) {
                for (index, category) in CacheCategory::ALL.into_iter().enumerate() {
                    rows.push(Row {
                        name: match category {
                            CacheCategory::Pages => "Очистить: страницы каталога",
                            CacheCategory::Covers => "Очистить: автоматические обложки",
                        }
                        .into(),
                        key: format!("category:{}", category.code()),
                        counts: self.plan().and_then(|plan| {
                            plan.areas
                                .iter()
                                .find(|area| area.category == category)
                                .map(|area| area.counts)
                        }),
                        category: Some(index),
                        selected: self.selected[index],
                        file: None,
                    });
                }
            }
            if let Some(usage) = &self.usage {
                rows.extend(usage.categories.iter().map(|row| Row {
                    name: row.category.label().into(),
                    key: format!("usage:{}", row.category.code()),
                    counts: Some(row.counts),
                    category: None,
                    selected: false,
                    file: None,
                }));
            }
        }
        let query = self.query.to_lowercase();
        rows.retain(|row| {
            let name = format!("{} {}", row.name, row.key).to_lowercase();
            query.split_whitespace().all(|part| name.contains(part))
        });
        rows
    }

    pub fn enabled(&self, hit: Hit, visible: usize) -> bool {
        if self.child.is_some() {
            return false;
        }
        if self.menu != linked::Menu::None {
            return self.menu.contains(hit) && !self.busy();
        }
        match hit {
            Hit::Native | Hit::Legacy => !self.busy(),
            Hit::Path => self.root.is_some() && !self.busy(),
            Hit::Contents => self.plan().is_some() && !self.busy(),
            Hit::Related => !self.busy(),
            Hit::Backup
            | Hit::Migrate
            | Hit::Browser
            | Hit::BrowserOnline
            | Hit::BrowserVirtual => false,
            Hit::Search => self.mode.is_some(),
            Hit::List => !self.rows().is_empty(),
            Hit::Up => self.scroll > 0,
            Hit::Down => self.scroll + visible < self.rows().len(),
            Hit::Back => true,
            Hit::Cancel => self.busy() || self.stage == Stage::Confirm,
            Hit::Confirm => {
                !self.busy()
                    && self.stage == Stage::Confirm
                    && self.consent != 0
                    && self.valid_review()
            }
            Hit::Primary => !self.busy() && self.root.is_some() && self.stage != Stage::Confirm,
            Hit::Row(index) => self
                .rows()
                .get(index)
                .is_some_and(|row| row.category.is_none() || !self.busy()),
        }
    }

    fn valid_review(&self) -> bool {
        self.reviewed.as_ref().is_some_and(|reviewed| {
            self.scope().as_ref() == Some(&reviewed.scope)
                && reviewed.scope.mode == Mode::LegacyPortable
                && reviewed.scope.selection == Some(reviewed.plan.selection)
                && reviewed.plan.candidates.files > 0
                && reviewed.manifest.validate(&reviewed.plan).is_ok()
        })
    }

    pub fn primary_label(&self) -> &'static str {
        if self.busy() {
            "Ожидаем модуль…"
        } else if self.stage == Stage::Confirm {
            "План показан"
        } else if self.stage == Stage::Review && self.valid_review() {
            "Перейти к подтверждению"
        } else if self.usage.is_some() || matches!(self.stage, Stage::Result | Stage::Error) {
            "Пересчитать"
        } else {
            "Рассчитать"
        }
    }

    fn begin_confirmation(&mut self) -> Result<(), String> {
        if !self.valid_review() {
            return Err(STALE.into());
        }
        self.stage = Stage::Confirm;
        self.consent = access::next_serial()?;
        self.show_files = true;
        self.query.clear();
        self.scroll = 0;
        self.cursor = 0;
        // Enter on the review button cannot authorize the new action.
        // Its mouse rectangle is also separate from the Confirm button.
        self.focus = Hit::Cancel;
        Ok(())
    }

    fn consume_confirmation(&mut self) -> Result<Request, String> {
        if self.stage != Stage::Confirm || self.consent == 0 || !self.valid_review() {
            return Err(STALE.into());
        }
        let reviewed = self.reviewed.take().ok_or(STALE)?;
        self.consent = 0;
        self.outcome = None;
        self.before_apply_cancelled = false;
        self.usage = None;
        Ok(Request::Apply(reviewed))
    }

    fn cancel_confirmation(&mut self) {
        if !self.busy() && self.stage == Stage::Confirm {
            self.consent = 0;
            self.show_files = false;
            self.query.clear();
            self.scroll = 0;
            self.cursor = 0;
            self.stage = Stage::Review;
            self.focus = Hit::Primary;
        }
    }

    fn submit(&mut self, hwnd: Handle, request: Request) -> Result<(), String> {
        let exe = recognition::companion()?;
        // SAFETY: reserve this main-window timer before starting a child.
        if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
            return Err("Не удалось включить наблюдение за модулем обслуживания.".into());
        }
        let writes = request.writes();
        match Job::spawn(exe, request) {
            Ok(job) => self.job = Some(job),
            Err(error) => {
                stop_timer(hwnd);
                return Err(error);
            }
        }
        self.stage = if writes {
            Stage::Applying
        } else {
            Stage::Scanning
        };
        self.error = None;
        self.note.clear();
        self.focus = Hit::Cancel;
        Ok(())
    }

    fn calculate(&mut self, hwnd: Handle) -> Result<(), String> {
        self.invalidate_plan()?;
        let scope = self.scope().ok_or("Сначала выберите область.")?;
        self.reviewed = None;
        self.outcome = None;
        self.before_apply_cancelled = false;
        self.usage = None;
        self.submit(hwnd, Request::Inspect(scope))
    }

    fn fail(&mut self, error: String) {
        self.consent = 0;
        self.show_files = false;
        self.reviewed = None;
        self.usage = None;
        self.outcome = None;
        self.before_apply_cancelled = false;
        self.error = Some(error);
        self.stage = Stage::Error;
    }

    fn accept(&mut self, finished: Finished) {
        if self.scope().as_ref() != Some(finished.request.scope()) {
            self.fail(STALE.into());
            return;
        }
        let writes = finished.request.writes();
        match finished.reply {
            Ok(Reply::Inspected { usage, reviewed }) if !writes => {
                if usage.mode != finished.request.scope().mode
                    || reviewed.as_ref().is_some_and(|plan| {
                        plan.scope != *finished.request.scope()
                            || Some(plan.plan.selection) != plan.scope.selection
                            || plan.manifest.validate(&plan.plan).is_err()
                    })
                {
                    self.fail(STALE.into());
                    return;
                }
                self.usage = Some(usage);
                self.reviewed = reviewed;
                self.stage = if self.plan().is_some() {
                    Stage::Review
                } else {
                    Stage::Idle
                };
                self.note = if self.mode == Some(Mode::Native) {
                    "Обзор готов. Удаление из рабочего профиля недоступно."
                } else if self.selection().is_none() {
                    "Обзор готов. Для плана очистки выберите категории и пересчитайте."
                } else {
                    "План готов. Откройте «Состав плана» и сверьте точные файлы перед подтверждением."
                }
                .into();
            }
            Ok(Reply::Applied(outcome)) if writes => {
                self.outcome = Some(outcome);
                self.stage = Stage::Result;
            }
            Ok(Reply::CancelledBeforeApply) if writes => {
                self.before_apply_cancelled = true;
                self.stage = Stage::Result;
            }
            Ok(Reply::ScanCancelled) if !writes => {
                self.stage = Stage::Idle;
                self.note = "Расчёт отменён. План очистки не создан.".into();
            }
            Err(error) => {
                self.fail(if writes {
                    format!("Результат очистки не подтверждён. Пересчитайте область. {error}")
                } else {
                    error
                });
            }
            _ => self.fail(STALE.into()),
        }
        self.focus = Hit::Primary;
    }

    fn cancel(&mut self, exit: Exit) {
        if let Some(job) = &self.job {
            job.cancel();
        }
        if exit as isize > self.exit as isize {
            self.exit = exit;
        }
    }

    fn clamp_view(&mut self, visible: usize) {
        let count = self.rows().len();
        self.scroll = self.scroll.min(count.saturating_sub(visible));
        self.cursor = self.cursor.min(count.saturating_sub(1));
    }

    fn edit_unit(&mut self, unit: u16) {
        if self.focus != Hit::Search {
            return;
        }
        if unit == 8 {
            self.query.pop();
            self.surrogate = None;
        } else {
            let previous = self.surrogate.take();
            let character = match unit {
                0xd800..=0xdbff => {
                    self.surrogate = Some(unit);
                    return;
                }
                0xdc00..=0xdfff => {
                    previous.and_then(|high| char::decode_utf16([high, unit]).next()?.ok())
                }
                _ => char::from_u32(u32::from(unit)),
            };
            if let Some(character) = character.filter(|character| !character.is_control())
                && self.query.chars().count() < 80
            {
                self.query.push(character);
            }
        }
        self.scroll = 0;
        self.cursor = 0;
    }

    fn completion_event(&self, writes: bool) -> Option<pianino_neon::notifications::Event> {
        use pianino_neon::notifications::{Category, Event};
        let (category, message) = if self.error.is_some() {
            (Category::Errors, if writes {
                "Результат очистки не подтверждён. Пересчитайте область; подробности в панели данных."
            } else { "Расчёт места не подтверждён. Подробности в панели данных." }.into())
        } else if self.before_apply_cancelled {
            (
                Category::Results,
                "Очистка отменена до запуска модуля удаления.".into(),
            )
        } else {
            match self.outcome.as_ref()? {
                CleanupOutcome::PreflightCancelled => (Category::Warnings,
                    "Очистка отменена при предварительной проверке. Удалено 0 файлов; оставшиеся не измерены.".into()),
                CleanupOutcome::Measured(result) => {
                    let incomplete = result.cancelled || result.interrupted || result.failures > 0
                        || result.remaining > 0 || result.skipped_changed_or_in_use > 0;
                    (if incomplete { Category::Warnings } else { Category::Results },
                        format!("{} Удалено {} файлов, {} логических байт. Подробности в панели данных.",
                            if incomplete { "Очистка выполнена не полностью." } else { "Очистка по плану завершена." },
                            result.removed.files, result.removed.logical_bytes))
                }
            }
        };
        Some(Event::new(category, "Данные и место", message))
    }

    fn move_cursor(&mut self, step: isize, visible: usize) {
        let count = self.rows().len();
        self.cursor = self
            .cursor
            .saturating_add_signed(step)
            .min(count.saturating_sub(1));
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + visible {
            self.scroll = self.cursor + 1 - visible;
        }
        self.clamp_view(visible);
    }

    fn scroll_by(&mut self, step: isize, visible: usize) {
        self.scroll = self.scroll.saturating_add_signed(step);
        self.clamp_view(visible);
        self.cursor = self.cursor.clamp(self.scroll, self.scroll + visible - 1);
        self.clamp_view(visible);
    }

    fn tab(&mut self, backwards: bool, visible: usize) {
        let controls = [
            Hit::Native,
            Hit::Legacy,
            Hit::Path,
            Hit::Contents,
            Hit::Related,
            Hit::Backup,
            Hit::Migrate,
            Hit::Browser,
            Hit::BrowserOnline,
            Hit::BrowserVirtual,
            Hit::Search,
            Hit::List,
            Hit::Up,
            Hit::Down,
            Hit::Back,
            Hit::Cancel,
            Hit::Confirm,
            Hit::Primary,
        ];
        let mut next = controls
            .iter()
            .position(|&hit| hit == self.focus)
            .unwrap_or(0);
        for _ in 0..controls.len() {
            next = if backwards {
                (next + controls.len() - 1) % controls.len()
            } else {
                (next + 1) % controls.len()
            };
            if self.enabled(controls[next], visible) {
                self.focus = controls[next];
                break;
            }
        }
    }

    pub fn report(&self) -> (String, Vec<String>, bool) {
        if let Some(error) = &self.error {
            return (
                "Действие не подтверждено".into(),
                vec![
                    error.clone(),
                    "Повторный запуск возможен только после нового расчёта.".into(),
                ],
                true,
            );
        }
        if self.stage() == Stage::Cancelling {
            return (
                "Отмена запрошена — ожидаем завершения модуля".into(),
                vec![
                    "Окно остаётся открытым до подтверждённого выхода фоновой задачи.".into(),
                    "Уже удалённые файлы не восстанавливаются отменой.".into(),
                ],
                false,
            );
        }
        if self.stage == Stage::Scanning {
            return (
                "Считаем файлы и проверяем выбранные категории…".into(),
                vec!["Обзор и план не удаляют файлы. Процент готовности не измеряется.".into()],
                false,
            );
        }
        if let Some(plan) = self.executing_plan() {
            return (
                "Выполняется подтверждённая очистка…".into(),
                vec![
                    format!(
                        "В плане: {} файлов · {} логических байт",
                        plan.candidates.files, plan.candidates.logical_bytes
                    ),
                    "Отмена останавливает дальнейшую обработку; дождитесь отчёта модуля.".into(),
                ],
                false,
            );
        }
        if self.before_apply_cancelled {
            return (
                "Отменено до запуска очистки".into(),
                vec![
                    "Модуль удаления не запускался. Для продолжения нужен новый расчёт.".into(),
                    "Количество оставшихся файлов не измерено.".into(),
                ],
                false,
            );
        }
        if let Some(outcome) = &self.outcome {
            return match outcome {
                CleanupOutcome::PreflightCancelled => (
                    "Отмена во время предварительной проверки".into(),
                    vec![
                        "Удалено: 0 файлов · 0 логических байт.".into(),
                        "Пропуски и оставшиеся файлы не измерены. Ошибок удаления: 0.".into(),
                        "Отменено: да · Прервано: нет. Повторите расчёт.".into(),
                    ],
                    false,
                ),
                CleanupOutcome::Measured(result) => {
                    let title = if result.cancelled {
                        "Очистка отменена"
                    } else if result.interrupted {
                        "Очистка прервана"
                    } else if result.failures > 0 {
                        "Очистка завершилась с ошибками"
                    } else if result.remaining > 0 || result.skipped_changed_or_in_use > 0 {
                        "Очистка выполнена частично"
                    } else {
                        "Очистка по плану завершена"
                    };
                    (
                        title.into(),
                        vec![
                            format!(
                                "Удалено: {} файлов · {} логических байт",
                                result.removed.files, result.removed.logical_bytes
                            ),
                            format!(
                                "Пропущено при расчёте: {} · Изменены или заняты: {} · Ошибок: {}",
                                result.skipped_preflight,
                                result.skipped_changed_or_in_use,
                                result.failures
                            ),
                            format!(
                                "Осталось из плана: {} · Отменено: {} · Прервано: {}",
                                result.remaining,
                                yes_no(result.cancelled),
                                yes_no(result.interrupted)
                            ),
                            "Пересчитайте область. Физическое место на диске не измерялось.".into(),
                        ],
                        result.failures > 0 || result.interrupted,
                    )
                }
            };
        }
        if let Some(plan) = self.plan() {
            let confirm = self.stage == Stage::Confirm;
            return (if confirm { "Подтвердите удаление файлов из показанного плана" }
                else if plan.candidates.files == 0 { "В выбранных категориях нет допустимых файлов для очистки" }
                else { "План очистки готов — файлы ещё не удалялись" }.into(), vec![
                format!("Допустимо: {} файлов · {} логических байт · Пропущено: {}", plan.candidates.files, plan.candidates.logical_bytes, plan.skipped),
                "Только выбранные страницы каталога и автоматические обложки прежней установки.".into(),
                "Для следующего использования кэша может понадобиться повторная загрузка.".into(),
                if confirm { "Нажмите отдельную кнопку «Подтвердить очистку» или «Отмена»." }
                else { "Смена папки или категорий отменяет этот план." }.into(),
            ], false);
        }
        let title = if let Some(usage) = &self.usage {
            if usage.complete {
                "Обзор готов"
            } else {
                "Обзор неполный"
            }
        } else {
            "Сначала выберите область и выполните расчёт"
        };
        let mut lines = vec![self.note.clone()];
        if let Some(usage) = &self.usage {
            lines.push(format!(
                "Не просмотрено: ссылки — {} · Недоступно — {} · Лимит: {}",
                usage.skipped_links,
                usage.skipped_unavailable,
                yes_no(usage.limited)
            ));
        }
        lines.push(
            "Композиции, настройки, модели и неизвестные файлы недоступны для удаления.".into(),
        );
        lines.push("Объём логический; свободное место и размер блоков диска не измеряются.".into());
        (title.into(), lines, false)
    }
}

fn yes_no(value: bool) -> &'static str {
    if value { "да" } else { "нет" }
}

fn stop_timer(hwnd: Handle) {
    // SAFETY: only this panel's timer is stopped.
    unsafe {
        KillTimer(hwnd, TIMER);
    }
}
