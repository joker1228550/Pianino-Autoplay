//! Home and the Import hub can prepare an isolated copy. The current take and
//! default profile stay active behind this page.
//! A preview authorizes only one explicit attempt with the same plan hash.
use super::*;
use std::ffi::OsString;
mod archives;
mod batch;
mod current;
mod diagnostics;
mod drafts;
mod history;
mod music;
mod music_launch;
mod profile_launch;

const TIMER: usize = 56;
const BAD: &str = "Не удалось подтвердить результат. Проверьте выбранные папки.";
const CHECK: &str = "Проверим исходные данные без изменения активного профиля.";
const COPY: &str = "Создать отдельную копию в выбранной папке?";
const BLOCKED: &str = "Проверка не пройдена. Проверьте папки, версию и выбор резервных копий.";

#[derive(Default)]
pub(crate) struct Panel {
    pub tab: usize,
    pub draft: bool,
    pub history: bool,
    pub archived: bool,
    pub batched: bool,
    pub skill: bool,
    pub current_stock: bool,
    pub music_only: bool,
    pub focus: usize,
    pub from: Option<PathBuf>,
    pub profile: Option<PathBuf>,
    pub to: Option<PathBuf>,
    pub recover: [bool; 3],
    pub note: String,
    pub detail: String,
    pub failed: bool,
    pub done: bool,
    pub repeat: bool,
    plan: Option<String>,
    current_plan: Option<current::Receipt>,
    job: Option<recognition::Work>,
    plan_job: Option<diagnostics::Job>,
    diagnostics: Option<diagnostics::View>,
    session: Option<(String, String)>,
    selected: Option<PathBuf>,
    resume: bool,
    epoch: u64,
    drafts: drafts::State,
    history_state: history::State,
    archive_state: Option<pianino_neon::saved_draft::Archive>,
    batch_state: batch::State,
    music_state: music::State,
}

fn digest(text: &str, prefix: &str) -> Result<String, String> {
    let mut ids = text.lines().filter_map(|s| s.strip_prefix(prefix));
    let value = ids.next().ok_or(BAD)?;
    let valid = value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit());
    if !valid || ids.next().is_some() {
        return Err(BAD.into());
    }
    Ok(value.to_owned())
}

impl Panel {
    pub fn busy(&self) -> bool {
        self.job.is_some()
            || self.plan_job.is_some()
            || self.drafts.job.is_some()
            || self.batch_state.job.is_some()
            || self.music_state.job.is_some()
    }

    pub fn ready(&self) -> bool {
        if self.music_mode() {
            self.music_ready()
        } else if self.batch_mode() {
            self.batch_ready()
        } else if self.draft {
            self.drafts.plan.is_some() && self.drafts.archive.is_none()
        } else {
            self.plan.is_some()
        }
    }

    pub fn visible(&self, key: usize) -> bool {
        if self.diagnostics_open() {
            return matches!(key, 9 | 22 | 23);
        }
        if key >= 43 {
            return false;
        }
        if self.tab == 1 && matches!(key, 13..=15) {
            return true;
        }
        if self.music_mode() {
            return self.music_visible(key);
        }
        if key == 26 {
            return self.tab == 0;
        }
        if self.batch_mode() {
            return self.batch_visible(key);
        }
        if key > 26 {
            return false;
        }
        if key == 25 {
            return self.draft;
        }
        if key >= 16 {
            return self.history_visible(key);
        }
        if key == 12 {
            return self.tab == 0;
        }
        if self.draft {
            return self.draft_visible(key);
        }
        if key >= 13 {
            return false;
        }
        if key == 11 {
            return self.tab != 1 && !self.ready();
        }
        self.tab == 0 || !matches!(key, 4 | 6..=8)
    }

    pub fn has_copy(&self) -> bool {
        self.session.is_some()
    }

    fn reset(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.drafts.clear();
        self.batch_state.clear();
        self.music_state.clear();
        self.archive_state = None;
        self.selected = None;
        self.diagnostics = None;
        self.resume = false;
        self.plan = None;
        self.current_plan = None;
        self.session = None;
        self.note = CHECK.into();
        self.detail.clear();
        self.done = false;
        self.repeat = false;
        self.failed = false;
    }

    fn error(&mut self, reason: String) {
        self.reset();
        if self.focus == 11 {
            self.focus = 10;
        }
        self.failed = true;
        self.note = reason
            .strip_prefix("Стенд переключения: ")
            .unwrap_or(&reason)
            .to_owned();
    }

    fn pick(&mut self, hwnd: Handle, ci: bool, key: usize) -> Result<(), String> {
        if self.draft {
            return self.pick_draft(hwnd, ci, key);
        }
        let selected = if ci {
            let name = ["PIANINO_OLD_APP", "PIANINO_OLD_PROFILE", "PIANINO_STAGING"][key - 3];
            std::env::var_os(name).map(PathBuf::from)
        } else {
            document::pick_folder(hwnd, false)?.pop()
        };
        if let Some(path) = selected {
            self.reset();
            match key {
                3 => {
                    self.from = Some(path);
                    self.profile = None;
                    self.recover = [false; 3];
                }
                4 => {
                    self.profile = Some(path);
                    self.recover = [false; 3];
                }
                _ => self.to = Some(path),
            }
        }
        Ok(())
    }

    fn start(&mut self, hwnd: Handle) -> Result<(), String> {
        if self.draft {
            return self.start_draft(hwnd);
        }
        if self.done {
            self.reset();
            return Ok(());
        }
        if self.tab == 1 && self.current_stock {
            return self.start_current(hwnd);
        }
        let from = self.from.as_ref().ok_or("Сначала выберите источник.")?;
        let to = self.to.as_ref().ok_or("Выберите папку для копии.")?;
        let mut args: Vec<OsString> = Vec::new();
        if self.tab == 0 {
            let local = std::env::var_os("LOCALAPPDATA").ok_or(BAD)?;
            let mut target = sc::location().ok_or(BAD)?;
            target.pop();
            args.extend([from.clone().into_os_string(), local]);
            if let Some(custom) = &self.profile {
                args.extend(["--profile".into(), custom.clone().into_os_string()]);
            }
            for (flag, name) in self
                .recover
                .iter()
                .zip(["settings", "library", "workspace"])
            {
                if *flag {
                    args.extend(["--recover-json".into(), name.into()]);
                }
            }
            args.extend(["--plan".into(), target.into_os_string()]);
            if let Some(hash) = &self.plan {
                args.extend([
                    "--stage-once".into(),
                    to.clone().into_os_string(),
                    hash.into(),
                ]);
            }
        } else {
            let (command, folder) = if self.tab == 1 {
                ("--import-stock", "Pianino128")
            } else if self.skill {
                ("--import-skill", "PianinoSkills")
            } else {
                ("--import-performance", "PianinoResults")
            };
            if !self.ready() {
                // Preview changes the meaning of Continue into Copy. Revoke
                // previously issued UIA tickets before publishing that action.
                self.epoch = self.epoch.wrapping_add(1);
                self.plan = Some(String::new());
                self.note = COPY.into();
                self.detail = format!("Новая папка · {folder}   ·   Без замены файлов");
                self.failed = false;
                return Ok(());
            }
            args.push(command.into());
            args.push(from.clone().into_os_string());
            args.push(to.join(folder).into_os_string());
        }
        self.submit(hwnd, args)
    }

    fn submit(&mut self, hwnd: Handle, args: Vec<OsString>) -> Result<(), String> {
        self.epoch = self.epoch.wrapping_add(1);
        let exe = recognition::companion()?;
        // SAFETY: the timer belongs to this window. Reserve it before
        // spawning so timer exhaustion cannot leave an unobserved writer.
        if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
            return Err("Не удалось запустить наблюдение за переносом.".into());
        }
        let read_only_plan = self.tab == 0
            && !self.draft
            && self.plan.is_none()
            && args.iter().any(|s| s == "--plan");
        let spawned = if read_only_plan {
            diagnostics::spawn(exe, args).map(|job| self.plan_job = Some(job))
        } else {
            recognition::spawn(exe, args).map(|job| self.job = Some(job))
        };
        match spawned {
            Ok(()) => {}
            Err(reason) => {
                stop_timer(hwnd);
                return Err(reason);
            }
        }
        self.diagnostics = None;
        self.failed = false;
        self.note = if self.tab == 1 && self.current_stock {
            if self.ready() {
                "Создаём отдельную копию проверенного комплекта…"
            } else {
                "Проверяем партии, оригиналы MIDI и обязательные вложения…"
            }
            .into()
        } else if self.ready() {
            "Создаём и проверяем независимую копию…".into()
        } else {
            "Сверяем файлы, настройки и версии…".into()
        };
        Ok(())
    }

    fn choose_copy(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        let batch = if ci {
            std::env::var_os("PIANINO_SAVED_COPY").map(PathBuf::from)
        } else {
            document::pick_folder(hwnd, false)?.pop()
        };
        if let Some(batch) = batch {
            self.reset();
            let args = vec!["--inspect-session".into(), batch.clone().into_os_string()];
            self.submit(hwnd, args)?;
            self.selected = Some(batch);
            self.note = "Проверяем сохранённую копию и рабочую библиотеку…".into();
        }
        Ok(())
    }

    fn launch_copy(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        let Some((plan, revision)) = self.session.clone() else {
            return self.choose_copy(hwnd, ci);
        };
        let command = if self.resume {
            "--resume-session"
        } else {
            "--prepare-session"
        };
        let parent = self.to.clone().ok_or(BAD)?;
        let worker = recognition::companion()?;
        let studio = std::env::current_exe().map_err(|_| BAD)?;
        // SAFETY: use the same owner timer as the transfer worker.
        if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
            return Err(BAD.into());
        }
        let job = std::thread::Builder::new()
            .name("studio-copy".into())
            .spawn(move || {
                let working = parent.join(format!("Studio-{}/Working", &revision[..16]));
                let args = [
                    command.into(),
                    parent.into_os_string(),
                    plan.into(),
                    revision.clone().into(),
                ];
                let report = recognition::invoke(&worker, &args)?;
                if digest(&report, "Копия Studio SHA-256: ")? != revision {
                    return Err(BAD.into());
                }
                let mut cmd = std::process::Command::new(studio);
                for (key, _) in std::env::vars_os() {
                    if key
                        .to_string_lossy()
                        .to_ascii_uppercase()
                        .starts_with("PIANINO_")
                    {
                        cmd.env_remove(key);
                    }
                }
                cmd.env("LOCALAPPDATA", &working)
                    .env("APPDATA", &working)
                    .env("PIANINO_COPY", &revision);
                if ci {
                    cmd.arg("--ci").env(
                        "PIANINO_LIBRARY_DIR",
                        working.join("PianinoStudio/NeonPreview/Music"),
                    );
                    if let Some(bank) = std::env::var_os("PIANINO_IMPORT_BANK") {
                        cmd.arg(bank);
                    }
                }
                if !cmd.status().map_err(|_| BAD)?.success() {
                    return Err("Окно копии завершилось с ошибкой.".into());
                }
                Ok(String::new())
            });
        match job {
            Ok(job) => self.job = Some(job),
            Err(_) => {
                stop_timer(hwnd);
                return Err(BAD.into());
            }
        }
        // A retained Open command must not survive the child-owner transition.
        self.epoch = self.epoch.wrapping_add(1);
        self.note = "Открываем копию отдельно. Для возврата закройте второе окно.".into();
        Ok(())
    }

    fn finish(&mut self, text: String) -> Result<(), String> {
        if self.tab == 1 && self.current_stock {
            return self.finish_current(&text);
        }
        if let Some(batch) = self.selected.take() {
            let plan = digest(&text, "План SHA-256: ")?;
            let revision = digest(&text, "Копия Studio SHA-256: ")?;
            let folder = format!("pianino-{plan}");
            if !batch.ends_with(&folder) {
                return Err(BAD.into());
            }
            self.to = Some(batch.parent().ok_or(BAD)?.to_owned());
            self.from = None;
            self.profile = None;
            self.recover = [false; 3];
            self.note = "Копия проверена. Сверьте папку и нажмите «Открыть копию».".into();
            self.detail = format!("План {}…   ·   Studio-{}", &plan[..12], &revision[..16]);
            self.session = Some((plan, revision));
            self.resume = true;
            self.done = true;
            self.repeat = true;
            return Ok(());
        }
        if self.session.is_some() {
            self.resume = true;
            self.note = "Окно копии закрыто. Исходный профиль по-прежнему открыт.".into();
            return Ok(());
        }
        if self.tab != 0 {
            self.detail = if self.tab == 1 {
                "Откройте партию .autoplay из новой папки Pianino128.".into()
            } else if self.skill {
                "В PianinoSkills сохранён профиль для фиксированной партии Virtual Piano.".into()
            } else if text.contains("Восстановлено из проверенного резерва .bak.")
            {
                "PianinoResults · Восстановлено из проверенного резерва .bak.".into()
            } else if text.contains("Создан новый резерв .bak") {
                "В PianinoResults сохранены результаты и новая резервная копия .bak.".into()
            } else {
                "Прежние результаты сохранены в отдельной папке PianinoResults.".into()
            };
        } else {
            let hash = digest(&text, "План SHA-256: ")?;
            if let Some(expected) = &self.plan {
                if expected != &hash {
                    return Err(BAD.into());
                }
                let receipt = digest(&text, "Ревизия SHA-256: ")?;
                let previous = "Уже была готова: true.";
                self.repeat = text.lines().any(|s| s.starts_with(previous));
                let prefix = &hash[..12];
                let code = &receipt[..12];
                self.detail = format!("Каталог pianino-{prefix}…   ·   Ревизия {code}…");
                self.session = Some((hash, receipt));
            } else {
                let keys = text
                    .lines()
                    .find(|s| s.starts_with("Клавиши: запуск="))
                    .ok_or(BAD)?;
                let keys = keys.split(';').take(3).collect::<Vec<_>>().join(" · ");
                self.detail = format!("{}   ·   План {}…", keys.replace('=', " "), &hash[..12]);
                self.plan = Some(hash);
                self.note = "План готов. Проверьте клавиши и подтвердите создание копии.".into();
                return Ok(());
            }
        }
        self.done = true;
        self.plan = None;
        self.note = if self.repeat {
            "Копия уже была готова. Проверка пройдена без дублирования.".into()
        } else {
            "Копия проверена. Активный профиль не изменён.".into()
        };
        Ok(())
    }
}

// The child itself owns the lease even if the parent is terminated.
pub(super) fn copy_lease() -> Result<Option<std::fs::File>, String> {
    use std::os::windows::fs::OpenOptionsExt;
    if std::env::var_os(crate::music_transfer::session::ENV).is_some() {
        return music_launch::lease().map(Some);
    }
    if std::env::var_os("PIANINO_DRAFT_PROFILE").is_some() {
        if std::env::var_os("PIANINO_COPY").is_some() {
            return Err("Нельзя открыть два разных типа профиля в одном окне.".into());
        }
        return profile_launch::lease().map(Some);
    }
    let Some(hash) = std::env::var_os("PIANINO_COPY") else {
        return Ok(None);
    };
    let hash = hash.to_str().ok_or(BAD)?;
    if hash.len() != 64 || !hash.bytes().all(|v| v.is_ascii_hexdigit()) {
        return Err(BAD.into());
    }
    let working = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(BAD)?);
    let root = working.parent().ok_or(BAD)?;
    if !working.is_absolute()
        || !working.ends_with("Working")
        || !root.ends_with(format!("Studio-{}", &hash[..16]))
    {
        return Err(BAD.into());
    }
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(root.join("session.lock"))
        .map_err(|_| "Эта копия уже открыта или недоступна.")?;
    let meta = lock.metadata().map_err(|_| BAD)?;
    if !meta.is_file() || meta.len() != 0 {
        return Err(BAD.into());
    }
    Ok(Some(lock))
}

fn stop_timer(hwnd: Handle) {
    // SAFETY: stop only the timer allocated above.
    unsafe {
        KillTimer(hwnd, TIMER);
    }
}

pub(super) fn open(app: &mut App) {
    let mut panel = Panel {
        focus: 3,
        ..Panel::default()
    };
    panel.reset();
    app.import = Some(panel);
}

fn activate(hwnd: Handle, app: &mut App, key: usize) {
    let Some(p) = &mut app.import else {
        return;
    };
    if !p.enabled(key) {
        return;
    }
    p.focus = key;
    if p.diagnostics_open() || key == 11 && p.has_diagnostics() {
        p.report_action(key);
        invalidate(hwnd);
        return;
    }
    if batch::activate(hwnd, app, key) {
        invalidate(hwnd);
        return;
    }
    if music::activate(hwnd, app, key) {
        invalidate(hwnd);
        return;
    }
    let p = app.import.as_mut().unwrap();
    if p.draft && key == 9 && p.busy() {
        p.cancel_draft();
        invalidate(hwnd);
        return;
    }
    if p.history_mode() && key == 9 && p.drafts.plan.is_some() {
        p.back_history();
        invalidate(hwnd);
        return;
    }
    if p.draft && matches!(key, 6..=8 | 13..=15) {
        p.choose_draft(key);
        invalidate(hwnd);
        return;
    }
    if p.draft && key == 11 {
        if let Err(reason) = p.open_draft(hwnd, app.ci) {
            p.error(reason);
        }
        invalidate(hwnd);
        return;
    }
    match key {
        0..=2 if p.tab != key => {
            p.reset();
            p.tab = key;
            p.music_only = false;
            p.draft = false;
            p.history = false;
            p.archived = false;
            p.batched = false;
            p.history_state = history::State::default();
            p.skill = false;
            p.from = None;
            p.profile = None;
            p.recover = [false; 3];
        }
        3..=5 => {
            if let Err(reason) = p.pick(hwnd, app.ci, key) {
                p.error(reason);
            }
        }
        6..=8 => {
            p.reset();
            p.recover[key - 6] ^= true;
        }
        9 if p.ready() => p.reset(),
        9 => {
            app.import = None;
            app.hover = None;
            app.focus = Some(6);
            super::data::return_from_migration(hwnd, app);
        }
        10 => {
            if let Err(reason) = p.start(hwnd) {
                p.error(reason);
            }
        }
        11 if p.tab == 2 => {
            p.reset();
            p.skill = !p.skill;
            p.focus = 3;
        }
        11 => {
            if let Err(reason) = p.launch_copy(hwnd, app.ci) {
                p.error(reason);
            }
        }
        12 => {
            let from_batch = p.batch_mode();
            let current_draft = p.draft && !p.history_mode() && !p.archive_mode();
            p.reset();
            p.draft = from_batch || !current_draft;
            p.batched = false;
            p.history = false;
            p.archived = false;
            p.history_state = history::State::default();
            p.from = None;
            p.profile = None;
            p.recover = [false; 3];
            p.focus = 3;
            p.note = if p.draft {
                "Выберите папку с черновиками и папку для отдельного архива.".into()
            } else {
                CHECK.into()
            };
        }
        13 | 14 if p.tab == 1 => {
            p.reset();
            p.music_only = false;
            p.current_stock = key == 13;
            p.from = None;
            p.profile = None;
            p.recover = [false; 3];
            p.focus = 3;
            p.note = if p.current_stock {
                "Выберите поставку Full. Проверим закреплённый комплект и все обязательные вложения.".into()
            } else {
                "Исторический комплект 128 партий. Нужна его исходная папка App\\playlist.".into()
            };
        }
        16 => {
            p.batched = false;
            p.draft = true;
            p.toggle_history();
        }
        17 | 18 => p.choose_history_index(key),
        19..=21 => p.choose_history_entry(key),
        22 | 23 => p.page_history(key),
        24 => {
            if let Err(reason) = p.read_history(hwnd) {
                p.error(reason);
            }
        }
        25 => {
            p.batched = false;
            p.draft = true;
            p.toggle_archive();
        }
        _ => {}
    }
    invalidate(hwnd);
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> Option<isize> {
    if app.ci && msg == 0x8152 && (850..=858).contains(&wp) {
        return Some(drafts::metric(app, wp));
    }
    if app.ci && msg == 0x8152 && (860..=866).contains(&wp) {
        return Some(history::metric(app, wp));
    }
    if app.ci && msg == 0x8152 && (870..=871).contains(&wp) {
        return Some(archives::metric(app, wp));
    }
    if app.ci && msg == 0x8152 && (880..=890).contains(&wp) {
        return Some(batch::metric(app, wp));
    }
    if app.ci && msg == 0x8152 && (892..=895).contains(&wp) {
        return Some(music::metric(app, wp));
    }
    if msg == 0x113
        && wp == TIMER
        && app
            .import
            .as_ref()
            .is_some_and(|p| p.music_state.job.is_some())
    {
        music::poll(hwnd, app);
        return Some(0);
    }
    if msg == 0x113
        && wp == TIMER
        && app
            .import
            .as_ref()
            .is_some_and(|p| p.batch_state.job.is_some())
    {
        batch::poll(hwnd, app);
        return Some(0);
    }
    if msg == 0x113 && wp == TIMER && app.import.as_ref().is_some_and(|p| p.drafts.job.is_some()) {
        drafts::poll(hwnd, app);
        return Some(0);
    }
    let p = app.import.as_mut()?;
    match msg {
        0x113 if wp == TIMER => {
            if p.plan_job.as_ref().is_some_and(|j| j.is_finished()) {
                stop_timer(hwnd);
                let outcome = p
                    .plan_job
                    .take()
                    .unwrap()
                    .join()
                    .unwrap_or_else(|_| Err(BAD.into()));
                p.epoch = p.epoch.wrapping_add(1);
                match outcome {
                    Ok(diagnostics::Outcome::Blocked(report)) => p.rejected_plan(report),
                    Ok(diagnostics::Outcome::Preview(text)) => {
                        if let Err(reason) = p.finish(text) {
                            p.error(reason);
                        }
                    }
                    Err(_) => p.error(BLOCKED.into()),
                }
                invalidate(hwnd);
                return Some(0);
            }
            if p.job.as_ref().is_some_and(|j| j.is_finished()) {
                stop_timer(hwnd);
                let work = p.job.take().unwrap();
                let outcome = work.join().unwrap_or_else(|_| Err(BAD.into()));
                p.epoch = p.epoch.wrapping_add(1);
                if let Err(reason) = outcome.and_then(|text| p.finish(text)) {
                    if p.selected.is_some() {
                        p.error("Выберите pianino-… с доступной копией Studio-… рядом.".into());
                    } else if !p.ready() && !p.done && p.tab == 0 {
                        p.error(BLOCKED.into());
                    } else {
                        p.error(reason);
                    }
                }
                invalidate(hwnd);
            }
        }
        0x10 if p.busy() => {
            if p.music_mode() {
                p.cancel_music();
                if !p.enabled(9) {
                    p.note = "Дождитесь создания копии или закройте её отдельное окно.".into();
                }
            } else if p.batch_mode() {
                p.cancel_batch();
                if p.busy() && !p.enabled(9) {
                    p.note =
                        "Дождитесь завершения создания или закройте отдельное окно профиля.".into();
                }
            } else if p.draft && p.drafts.cancellable() {
                p.cancel_draft();
            } else {
                p.note = "Дождитесь окончания записи перед закрытием.".into();
            }
            invalidate(hwnd);
        }
        0x100 if lp & (1 << 30) == 0 => match wp {
            9 => {
                // SAFETY: only the Shift state on this UI thread is queried.
                p.advance_focus(unsafe { GetKeyState(16) } < 0);
                invalidate(hwnd);
            }
            13 | 32 => {
                let key = p.focus;
                activate(hwnd, app, key);
            }
            27 => activate(hwnd, app, 9),
            33 | 34 if p.diagnostics_open() => {
                activate(hwnd, app, if wp == 33 { 22 } else { 23 });
            }
            33 | 34 if p.history_browsing() => {
                activate(hwnd, app, if wp == 33 { 22 } else { 23 });
            }
            33 | 34 if p.batch_mode() && !p.batch_archive_view() => {
                activate(hwnd, app, if wp == 33 { 39 } else { 40 });
            }
            _ => {}
        },
        0x201 => {
            let hit = layout.import_hit(p, lp as i16 as i32, (lp >> 16) as i16 as i32);
            if let Some(k) = hit {
                activate(hwnd, app, k);
            }
        }
        0x233 => {
            let _ = document::dropped(wp);
        }
        // Let native Alt+F4 and key releases reach the owning window. A modifier
        // held before opening this page must still be released in the workspace.
        0x104 if wp == 0x73 && lp & (1 << 29) != 0 => return None,
        message if pianino_neon::studio_navigation::owns_workspace_input(message) => {}
        _ => return None,
    }
    Some(0)
}

pub(super) fn accessibility_action(hwnd: Handle, app: &mut App, key: usize) -> Result<(), String> {
    if !app.import.as_ref().is_some_and(|p| p.enabled(key)) {
        return Err(BAD.into());
    }
    activate(hwnd, app, key);
    Ok(())
}

pub(super) fn accessibility_focus(app: &mut App, key: usize) -> Result<(), String> {
    let p = app.import.as_mut().ok_or(BAD)?;
    if !p.enabled(key) {
        return Err(BAD.into());
    }
    p.focus = key;
    Ok(())
}

pub(super) fn recovery_notice(app: &mut App, text: String, failed: bool) {
    if let Some(p) = &mut app.import {
        p.note = text;
        p.failed = failed;
        p.epoch = p.epoch.wrapping_add(1);
    }
}

#[cfg(test)]
mod confirmation_authority_tests {
    use super::*;

    #[test]
    fn synchronous_previews_revoke_previous_confirmation_in_all_legacy_modes() {
        for (tab, skill, folder) in [
            (1, false, "Pianino128"),
            (2, false, "PianinoResults"),
            (2, true, "PianinoSkills"),
        ] {
            let mut panel = Panel {
                tab,
                skill,
                from: Some(PathBuf::from("C:/source")),
                to: Some(PathBuf::from("C:/destination")),
                ..Panel::default()
            };
            let before = panel.accessibility_revision();
            // This phase is synchronous and must never call the native worker.
            panel.start(0).unwrap();
            assert!(panel.ready());
            assert!(!panel.busy() && !panel.done);
            assert!(panel.detail.contains(folder));
            assert_ne!(panel.accessibility_revision(), before);
            let confirmation = panel.accessibility_revision();
            panel.reset();
            assert!(!panel.ready());
            assert_ne!(panel.accessibility_revision(), confirmation);
            panel.start(0).unwrap();
            assert!(panel.ready());
            assert_ne!(panel.accessibility_revision(), confirmation);
        }
    }
}
