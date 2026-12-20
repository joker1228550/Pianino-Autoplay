//! One captured proposal, one worker and an independent working copy.
//! The profile companion remains the only legacy converter.
use super::*;
use pianino_neon::draft_transfer::{Plan, Project};
use pianino_neon::history_transfer::Index;
use pianino_neon::saved_draft::Archive;
use std::{fs, io::Read, thread::JoinHandle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    List,
    Inspect,
    Plan,
    Stage,
    Open,
}
enum Outcome {
    Listed(Index),
    Inspected {
        path: PathBuf,
        archive: Archive,
    },
    Planned(Plan),
    Staged(PathBuf),
    Open {
        path: PathBuf,
        bytes: Vec<u8>,
        digest: [u8; 32],
    },
}
pub(super) struct Job {
    epoch: u64,
    phase: Phase,
    task: JoinHandle<Result<Outcome, String>>,
}

impl Panel {
    fn spawn_draft(
        &mut self,
        hwnd: Handle,
        phase: Phase,
        work: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Предыдущее чтение ещё завершается.".into());
        }
        // SAFETY: reserve this panel's timer before launching an operation.
        if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
            return Err(BAD.into());
        }
        self.epoch = self.epoch.wrapping_add(1);
        let task = match std::thread::Builder::new()
            .name("legacy-draft-transfer".into())
            .spawn(work)
        {
            Ok(task) => task,
            Err(_) => {
                stop_timer(hwnd);
                return Err(BAD.into());
            }
        };
        self.drafts.cancelled = false;
        self.drafts.job = Some(Job {
            epoch: self.epoch,
            phase,
            task,
        });
        self.failed = false;
        self.note = match phase {
            Phase::List => "Читаем выбранный индекс истории…",
            Phase::Inspect => "Проверяем сохранённый архив и все его файлы…",
            Phase::Plan => "Проверяем основную и резервную копии…",
            Phase::Stage => "Создаём и проверяем отдельный архив…",
            Phase::Open => "Проверяем выбранную копию перед открытием…",
        }
        .into();
        if phase != Phase::Stage {
            self.focus = 9;
        }
        Ok(())
    }
    pub(super) fn start_draft(&mut self, hwnd: Handle) -> Result<(), String> {
        if self.archive_mode() {
            return self.inspect_archive(hwnd);
        }
        if self.history_mode() {
            return self.start_history(hwnd);
        }
        if self.done {
            self.reset();
            return Ok(());
        }
        let from = self
            .from
            .clone()
            .ok_or("Выберите папку с previous-studio.json.")?;
        let parent = self
            .to
            .clone()
            .ok_or("Выберите папку для отдельного архива.")?;
        let exe = recognition::companion()?;
        if let Some(plan) = self.drafts.plan.clone() {
            let output = parent.join(format!("PianinoDraft-{}", plan.digest));
            self.spawn_draft(hwnd, Phase::Stage, move || {
                recognition::invoke(
                    &exe,
                    &[
                        "--stage-legacy-draft-v2".into(),
                        from.into_os_string(),
                        plan.digest.clone().into(),
                        output.clone().into_os_string(),
                    ],
                )?;
                verify_archive(&exe, &output, &plan)?;
                Ok(Outcome::Staged(output))
            })
        } else {
            self.spawn_draft(hwnd, Phase::Plan, move || {
                let report = recognition::invoke(
                    &exe,
                    &["--plan-legacy-draft-v2".into(), from.into_os_string()],
                )?;
                Ok(Outcome::Planned(Plan::parse(&report)?))
            })
        }
    }
    fn inspect_archive(&mut self, hwnd: Handle) -> Result<(), String> {
        let path = self
            .from
            .clone()
            .ok_or("Выберите папку сохранённого архива.")?;
        let exe = recognition::companion()?;
        self.reset();
        self.spawn_draft(hwnd, Phase::Inspect, move || {
            let report = recognition::invoke(
                &exe,
                &[
                    "--inspect-saved-draft".into(),
                    path.clone().into_os_string(),
                ],
            )?;
            let archive = Archive::parse_report(&report)?;
            Ok(Outcome::Inspected { path, archive })
        })
    }
    pub(super) fn read_history(&mut self, hwnd: Handle) -> Result<(), String> {
        let from = self.from.clone().ok_or("Выберите папку истории.")?;
        let kind = self.history_state.kind;
        let exe = recognition::companion()?;
        self.reset();
        self.history_state.clear();
        self.spawn_draft(hwnd, Phase::List, move || {
            let report = recognition::invoke(
                &exe,
                &[
                    "--list-legacy-versions-v1".into(),
                    from.into_os_string(),
                    kind.as_str().into(),
                ],
            )?;
            Ok(Outcome::Listed(Index::parse_report(&report, kind)?))
        })
    }
    fn start_history(&mut self, hwnd: Handle) -> Result<(), String> {
        if self.done {
            self.back_history();
            return Ok(());
        }
        if self.history_state.index.is_none() {
            return self.read_history(hwnd);
        }
        let from = self.from.clone().ok_or("Выберите папку истории.")?;
        let parent = self
            .to
            .clone()
            .ok_or("Выберите папку для отдельного архива.")?;
        let selected = self.history_state.capture()?;
        let exe = recognition::companion()?;
        if let Some(plan) = self.drafts.plan.clone() {
            let output = parent.join(format!("PianinoDraft-{}", plan.digest));
            self.spawn_draft(hwnd, Phase::Stage, move || {
                recognition::invoke(
                    &exe,
                    &[
                        "--stage-legacy-version-v2".into(),
                        from.into_os_string(),
                        selected.entry.id.into(),
                        selected.kind.as_str().into(),
                        plan.digest.clone().into(),
                        output.clone().into_os_string(),
                    ],
                )?;
                verify_archive(&exe, &output, &plan)?;
                Ok(Outcome::Staged(output))
            })
        } else {
            self.spawn_draft(hwnd, Phase::Plan, move || {
                let report = recognition::invoke(
                    &exe,
                    &[
                        "--plan-legacy-version-v2".into(),
                        from.into_os_string(),
                        selected.entry.id.clone().into(),
                        selected.kind.as_str().into(),
                    ],
                )?;
                Ok(Outcome::Planned(Plan::parse_history(&report, &selected)?))
            })
        }
    }
    pub(super) fn open_draft(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        if self.archive_mode() && !self.archive_verified() {
            return Err("Повторите проверку сохранённого архива.".into());
        }
        let plan = self.drafts.plan.clone().ok_or(BAD)?;
        let archive = self.drafts.archive.clone().ok_or(BAD)?;
        let selected = self
            .drafts
            .selected
            .and_then(|key| self.drafts.project(key))
            .cloned()
            .ok_or("Выберите основную или резервную копию.")?;
        let path = if ci {
            std::env::var_os("PIANINO_DRAFT_OPEN").map(PathBuf::from)
        } else {
            document::restore_target(hwnd, false)?
        };
        let Some(path) = path else {
            return Ok(());
        };
        let source = if self.archive_mode() {
            None
        } else {
            self.from.clone()
        };
        let exe = recognition::companion()?;
        self.spawn_draft(hwnd, Phase::Open, move || {
            let path = new_working_path(&path, &archive, source.as_deref())?;
            verify_archive(&exe, &archive, &plan)?;
            let bytes = read_limited(&archive.join(&selected.name), selected.bytes)?;
            if !selected.matches_bytes(&bytes) {
                return Err(BAD.into());
            }
            // Recheck the complete inventory after reading the member. The
            // loader installs these exact captured bytes, never a later file.
            verify_archive(&exe, &archive, &plan)?;
            Ok(Outcome::Open {
                path,
                bytes,
                digest: selected.digest,
            })
        })
    }
}

fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|_| BAD)?;
    let meta = file.metadata().map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() > limit {
        return Err(BAD.into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| BAD)?;
    if bytes.len() as u64 > limit {
        return Err(BAD.into());
    }
    Ok(bytes)
}
fn verify_archive(exe: &Path, archive: &Path, plan: &Plan) -> Result<(), String> {
    recognition::invoke(
        exe,
        &[
            "--check-legacy-draft".into(),
            archive.as_os_str().into(),
            plan.digest.clone().into(),
        ],
    )?;
    if !plan.matches_manifest(&read_limited(&archive.join("draft.manifest"), 8192)?) {
        return Err(BAD.into());
    }
    Ok(())
}
fn new_working_path(path: &Path, archive: &Path, source: Option<&Path>) -> Result<PathBuf, String> {
    if path.try_exists().map_err(|_| BAD)? {
        return Err("Имя занято. Выберите новое имя рабочей копии.".into());
    }
    let parent = fs::canonicalize(path.parent().ok_or(BAD)?).map_err(|_| BAD)?;
    let archive = fs::canonicalize(archive).map_err(|_| BAD)?;
    let source = source.and_then(|p| fs::canonicalize(p).ok());
    if parent.starts_with(archive) || source.is_some_and(|p| parent.starts_with(p)) {
        return Err("Сохраните рабочую копию вне исходной папки и проверенного архива.".into());
    }
    Ok(parent.join(path.file_name().ok_or(BAD)?))
}
pub(super) fn metric(app: &App, key: usize) -> isize {
    let Some(p) = &app.import else {
        return if key == 856 { -1 } else { 0 };
    };
    match key {
        850 => 1,
        851 => p.draft as isize,
        852 => p.busy() as isize,
        853 => p.ready() as isize,
        854 => p.done as isize,
        855 => p.failed as isize,
        856 => p.drafts.selected.map_or(-1, |k| k as isize),
        857 => p.epoch as isize,
        858 => p.drafts.cancelled as isize,
        _ => -1,
    }
}
pub(super) fn poll(hwnd: Handle, app: &mut App) {
    let p = app.import.as_mut().unwrap();
    if !p.drafts.job.as_ref().is_some_and(|j| j.task.is_finished()) {
        return;
    }
    stop_timer(hwnd);
    let job = p.drafts.job.take().unwrap();
    let result = job.task.join().unwrap_or_else(|_| Err(BAD.into()));
    if job.epoch != p.epoch || !p.draft {
        p.note = "Проверка отменена. Файлы и текущая композиция не изменены.".into();
        p.focus = 10;
        invalidate(hwnd);
        return;
    }
    p.epoch = p.epoch.wrapping_add(1);
    let open = match result {
        Ok(Outcome::Listed(index)) => {
            if let Err(reason) = p.accept_history_index(index) {
                p.error(reason);
            }
            None
        }
        Ok(Outcome::Inspected { path, archive }) => {
            if let Err(reason) = p.accept_saved_archive(path, archive) {
                p.error(reason);
            }
            None
        }
        Ok(Outcome::Planned(plan)) => {
            p.detail = if p.history_mode() {
                p.history_selected_summary()
            } else {
                "Исходные JSON сохранятся в архиве вместе с проверенными проектами.".into()
            };
            p.note = "План готов. Сверьте обе копии и подтвердите создание архива.".into();
            p.drafts.plan = Some(plan);
            p.focus = 10;
            None
        }
        Ok(Outcome::Staged(path)) => {
            p.drafts.archive = Some(path);
            p.drafts.selected = None;
            p.done = true;
            p.note = "Архив проверен. Выберите копию для отдельного открытия.".into();
            p.detail = "Открытие не применяет сырой текст к партии и не запускает музыку.".into();
            p.focus = [6, 7, 8, 13, 14, 15]
                .into_iter()
                .find(|&key| p.enabled(key))
                .unwrap_or(9);
            None
        }
        Ok(Outcome::Open {
            path,
            bytes,
            digest,
        }) => Some((path, bytes, digest)),
        Err(reason) => {
            p.error(reason);
            None
        }
    };
    if let Some((path, bytes, digest)) = open
        && let Err(reason) = document::open_recovery(hwnd, app, path, bytes, digest)
    {
        app.import.as_mut().unwrap().error(reason);
    }
    invalidate(hwnd);
}
#[derive(Default)]
pub(super) struct State {
    pub(super) plan: Option<Plan>,
    pub(super) archive: Option<PathBuf>,
    pub(super) job: Option<Job>,
    selected: Option<usize>,
    cancelled: bool,
}
impl State {
    pub(super) fn clear(&mut self) {
        self.plan = None;
        self.archive = None;
        self.selected = None;
        // Retain cancelled readers until they drain; repeated actions cannot
        // orphan a writer or create unlimited concurrent background readers.
    }
    pub(super) fn cancellable(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.phase != Phase::Stage)
    }
    fn project(&self, key: usize) -> Option<&Project> {
        let name = match key {
            6 => "primary.pianino",
            7 => "primary-score.pianino",
            8 => "primary-midi.pianino",
            13 => "backup.pianino",
            14 => "backup-score.pianino",
            15 => "backup-midi.pianino",
            _ => return None,
        };
        self.plan.as_ref()?.projects.iter().find(|p| p.name == name)
    }
}
impl Panel {
    pub fn accessibility_revision(&self) -> u64 {
        self.epoch
    }
    pub fn enabled(&self, key: usize) -> bool {
        if !self.visible(key) {
            return false;
        }
        if self.diagnostics_open() {
            return !self.busy() && self.diagnostic_enabled(key);
        }
        if self.music_mode() {
            return self.music_enabled(key);
        }
        if self.batch_mode() {
            return self.batch_enabled(key);
        }
        if self.busy() {
            return self.draft && key == 9 && self.drafts.cancellable();
        }
        if self.archive_mode() && matches!(key, 6..=8 | 11 | 13..=15) && !self.archive_verified() {
            return false;
        }
        if self.history_mode() && (key == 10 || key >= 16) {
            return self.history_enabled(key);
        }
        if self.draft {
            match key {
                6..=8 | 13..=15 => {
                    self.drafts.archive.is_some() && self.drafts.project(key).is_some()
                }
                10 if self.archive_mode() => self.from.is_some(),
                10 => self.from.is_some() && self.to.is_some(),
                11 => {
                    self.drafts.archive.is_some()
                        && self
                            .drafts
                            .selected
                            .and_then(|k| self.drafts.project(k))
                            .is_some()
                }
                _ => true,
            }
        } else {
            true
        }
    }
    pub fn chosen(&self, key: usize) -> bool {
        if self.diagnostics_open() {
            return false;
        }
        if self.music_mode() {
            return self.music_chosen(key);
        }
        if self.batch_mode() {
            return self.batch_chosen(key);
        }
        if self.tab == 1 && matches!(key, 13 | 14) {
            return self.current_stock == (key == 13);
        }
        match key {
            25 => self.archive_mode(),
            16..=24 => self.history_chosen(key),
            0..=2 => self.tab == key,
            12 => self.draft && !self.history_mode() && !self.archive_mode(),
            6..=8 | 13..=15 if self.draft => self.drafts.selected == Some(key),
            6..=8 => self.recover[key - 6],
            _ => false,
        }
    }
    pub fn id(&self, key: usize) -> &'static str {
        if self.tab == 1
            && let Some(id) = self.music_id(key)
        {
            return id;
        }
        if self.tab == 1 && matches!(key, 13 | 14) {
            return if key == 13 {
                "import.stock.current"
            } else {
                "import.stock.historical"
            };
        }
        if self.diagnostics_open() {
            return match key {
                22 => "import.diagnostics.previous_page",
                23 => "import.diagnostics.next_page",
                _ => "import.back",
            };
        }
        if key == 11 && self.has_diagnostics() {
            return "import.diagnostics.open";
        }
        if let Some(id) = self.batch_id(key) {
            return id;
        }
        match key {
            0 => "import.profile",
            1 => "import.stock",
            2 => "import.results",
            3 => "import.source",
            4 => "import.custom_profile",
            5 => "import.destination",
            6 if self.draft => "import.draft.primary.editor",
            7 if self.draft => "import.draft.primary.score",
            8 if self.draft => "import.draft.primary.midi",
            13 => "import.draft.backup.editor",
            14 => "import.draft.backup.score",
            15 => "import.draft.backup.midi",
            6 => "import.recover_settings",
            7 => "import.recover_library",
            8 => "import.recover_workspace",
            9 => "import.back",
            10 => "import.proceed",
            11 => "import.open",
            12 => "import.draft_mode",
            16 => "import.history_mode",
            17 => "import.history.index.primary",
            18 => "import.history.index.backup",
            19 => "import.history.row.0",
            20 => "import.history.row.1",
            21 => "import.history.row.2",
            22 => "import.history.previous_page",
            23 => "import.history.next_page",
            24 => "import.history.refresh",
            25 => "import.archive_mode",
            _ => "import.unknown",
        }
    }
    pub fn title(&self, key: usize) -> String {
        if let Some(title) = self.music_title(key) {
            return title.into();
        }
        if self.tab == 1 && matches!(key, 13 | 14) {
            return if key == 13 {
                "Актуальный комплект"
            } else {
                "Исторический · 128"
            }
            .into();
        }
        if self.diagnostics_open() {
            return match key {
                22 => "Раньше · PageUp",
                23 => "Дальше · PageDown",
                _ => "К плану · Esc",
            }
            .into();
        }
        if key == 11 && self.has_diagnostics() {
            return "Причины отказа…".into();
        }
        if let Some(title) = self.batch_title(key) {
            return title;
        }
        if let Some(title) = self.archive_title(key) {
            return title;
        }
        if let Some(title) = self.history_title(key) {
            return title;
        }
        let title = match key {
            0 => "Профиль 3.x",
            1 => "Комплектные ноты",
            2 if self.skill => "Профиль навыков",
            2 => "Результаты",
            3 if self.tab == 1 && self.current_stock => "Папка поставки Full",
            3 => "Источник",
            4 => "Профиль",
            5 if self.has_copy() => "Папка копии",
            5 => "Куда сохранить",
            6 | 13 if self.draft => "Черновик",
            7 | 14 if self.draft => "Партия",
            8 | 15 if self.draft => "Копия MIDI",
            6 => "Настройки",
            7 => "Библиотека",
            8 => "Рабочая область",
            9 if self.ready() || self.drafts.cancellable() => "Отмена   Esc",
            9 => "Назад   Esc",
            12 if self.draft && !self.history_mode() && !self.archive_mode() => "Черновики ✓",
            12 => "Черновики",
            _ if self.busy() => "Подождите…",
            11 if self.draft => "Открыть выбранную копию…",
            11 if self.skill => "Перейти к результатам",
            11 if self.tab == 2 => "Перенести навыки",
            11 if self.has_copy() => "Открыть копию",
            11 => "Выбрать копию…",
            _ if self.done => "Новая проверка",
            _ if self.ready() && self.draft => "Создать архив",
            _ if self.ready() => "Создать копию",
            _ if self.tab == 1 && self.current_stock => "Проверить комплект",
            _ if self.tab == 0 => "Проверить план",
            _ => "Продолжить",
        };
        title.into()
    }
    pub fn draft_summaries(&self) -> Vec<String> {
        if !self.draft {
            return Vec::new();
        }
        self.drafts
            .plan
            .as_ref()
            .map_or_else(Vec::new, |p| p.slots.iter().map(|s| s.summary()).collect())
    }
    pub(super) fn draft_visible(&self, key: usize) -> bool {
        if self.archive_mode() && key == 5 {
            return false;
        }
        if key == 11 && self.history_browsing() {
            return false;
        }
        match key {
            0..=3 | 5 | 9..=12 => true,
            6..=8 | 13..=15 => self.drafts.plan.is_some(),
            _ => false,
        }
    }
    pub(super) fn pick_draft(&mut self, hwnd: Handle, ci: bool, key: usize) -> Result<(), String> {
        let path = if ci {
            let name = if key == 3 && self.archive_mode() {
                "PIANINO_SAVED_DRAFT"
            } else if key == 3 {
                "PIANINO_DRAFT_SOURCE"
            } else {
                "PIANINO_DRAFT_DESTINATION"
            };
            std::env::var_os(name).map(PathBuf::from)
        } else {
            document::pick_folder(hwnd, false)?.pop()
        };
        if let Some(path) = path {
            self.set_draft_path(path, key);
        }
        Ok(())
    }
    pub(super) fn set_draft_path(&mut self, path: PathBuf, key: usize) {
        self.reset();
        if key == 3 {
            self.from = Some(path);
            self.history_state.clear();
        } else {
            self.to = Some(path);
        }
        self.note = if self.archive_mode() {
            "Проверим сохранённый архив. Прежняя папка профиля не требуется.".into()
        } else if self.history_mode() {
            "Прочитайте выбранный индекс и выберите одну историческую версию.".into()
        } else {
            "Проверим обе копии черновика перед созданием архива.".into()
        };
    }
    pub(super) fn choose_draft(&mut self, key: usize) {
        if self.archive_mode() && !self.archive_verified() {
            return;
        }
        if self.drafts.project(key).is_some() && self.drafts.archive.is_some() {
            self.epoch = self.epoch.wrapping_add(1);
            self.drafts.selected = Some(key);
            self.failed = false;
            self.note = "Копия выбрана. Открытие создаст отдельный рабочий файл.".into();
        }
    }
    pub(super) fn cancel_draft(&mut self) {
        if self.drafts.cancellable() {
            self.reset();
            self.drafts.cancelled = true;
            self.note = "Проверка отменена. Дожидаемся завершения чтения.".into();
            self.focus = 9;
        }
    }
}

#[cfg(test)]
#[path = "drafts_tests.rs"]
mod tests;
