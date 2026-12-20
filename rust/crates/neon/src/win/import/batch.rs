//! A bounded basket of sealed archives becomes one independent profile.
//! Source inspection, planning, publication and opening are separate actions.
use super::*;
use pianino_neon::{
    draft_profile::{
        MAX_ARCHIVES, MAX_PROJECTS, MAX_SELECTED_BYTES, Plan, Selection, SessionReceipt,
    },
    draft_transfer::Project,
    saved_draft::{Archive, Origin},
};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
use std::thread::JoinHandle;

pub(super) const PAGE_SIZE: usize = 3;
const MEMBERS: [&str; 6] = [
    "primary.pianino",
    "primary-score.pianino",
    "primary-midi.pianino",
    "backup.pianino",
    "backup-score.pianino",
    "backup-midi.pianino",
];

#[derive(Clone)]
pub(super) struct Item {
    path: PathBuf,
    selection: Selection,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) archive_view: bool,
    inspected: Option<(PathBuf, Archive)>,
    picked: [bool; 6],
    items: Vec<Item>,
    page: usize,
    selected: Option<usize>,
    plan: Option<Plan>,
    session: Option<(PathBuf, SessionReceipt)>,
    pub(super) job: Option<Job>,
    cancelled: bool,
    picker_index: usize,
    child_id: Arc<AtomicU32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    InspectArchive,
    Plan,
    Create,
    InspectProfile,
    Launch,
}

enum Outcome {
    Archive(PathBuf, Archive),
    Plan(Plan),
    Session(PathBuf, SessionReceipt),
    Closed,
}

pub(super) struct Job {
    epoch: u64,
    phase: Phase,
    task: JoinHandle<Result<Outcome, String>>,
}

fn hex(value: &[u8; 32]) -> String {
    value.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hash(value: &str) -> Result<[u8; 32], String> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD.into());
    }
    let mut bytes = [0u8; 32];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[index * 2..index * 2 + 2], 16).map_err(|_| BAD)?;
    }
    Ok(bytes)
}

fn origin(archive: &Archive) -> String {
    match &archive.origin {
        Origin::Previous => "previous".into(),
        Origin::History(selected) => selected.origin(),
    }
}

impl State {
    pub(super) fn clear(&mut self) {
        self.archive_view = false;
        self.inspected = None;
        self.picked = [false; 6];
        self.items.clear();
        self.page = 0;
        self.selected = None;
        self.plan = None;
        self.session = None;
        self.picker_index = 0;
        // Keep an in-flight reader until it drains. A generation change
        // prevents its result from authorizing later actions.
    }

    fn cancellable(&self) -> bool {
        self.job.as_ref().is_some_and(|job| {
            matches!(
                job.phase,
                Phase::InspectArchive | Phase::Plan | Phase::InspectProfile
            )
        })
    }

    fn project(&self, key: usize) -> Option<&Project> {
        let member = MEMBERS.get(key.checked_sub(28)?)?;
        self.inspected
            .as_ref()?
            .1
            .plan
            .projects
            .iter()
            .find(|project| project.name == *member)
    }

    fn row(&self, key: usize) -> Option<(usize, &Item)> {
        if !(36..=38).contains(&key) {
            return None;
        }
        let index = self.page * PAGE_SIZE + key - 36;
        Some((index, self.items.get(index)?))
    }

    fn archives(&self) -> Vec<[u8; 32]> {
        let mut archives = Vec::new();
        for item in &self.items {
            if !archives.contains(&item.selection.archive) {
                archives.push(item.selection.archive);
            }
        }
        archives
    }

    fn selections(&self) -> Vec<Selection> {
        self.items
            .iter()
            .map(|item| item.selection.clone())
            .collect()
    }

    fn bytes(&self) -> u64 {
        self.items.iter().map(|item| item.selection.bytes).sum()
    }

    fn arguments(&self) -> Vec<OsString> {
        let mut args = Vec::new();
        for archive in self.archives() {
            let group: Vec<_> = self
                .items
                .iter()
                .filter(|item| item.selection.archive == archive)
                .collect();
            args.push(group[0].path.clone().into_os_string());
            args.push(hex(&archive).into());
            args.push(
                group
                    .iter()
                    .map(|item| item.selection.member.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
                    .into(),
            );
        }
        args
    }

    fn add(&mut self, path: &Path) -> Result<(), String> {
        let (source, archive) = self.inspected.as_ref().ok_or("Сначала проверьте архив.")?;
        if source != path || archive.format != 2 {
            return Err("Архив изменился. Повторите его проверку.".into());
        }
        let digest = hash(&archive.plan.digest)?;
        let mut pending = Vec::new();
        for (index, chosen) in self.picked.iter().enumerate() {
            if !chosen {
                continue;
            }
            let project = self.project(index + 28).ok_or(BAD)?;
            if self.items.iter().any(|item| {
                item.selection.archive == digest && item.selection.member == project.name
            }) {
                return Err("Этот проект уже добавлен. Повторная версия не создаётся.".into());
            }
            pending.push(Item {
                path: path.to_owned(),
                selection: Selection {
                    archive: digest,
                    origin: origin(archive),
                    member: project.name.clone(),
                    bytes: project.bytes,
                    project: project.digest,
                },
            });
        }
        if pending.is_empty() {
            return Err("Отметьте хотя бы один доступный проект.".into());
        }
        let mut archives = self.archives();
        if !archives.contains(&digest) {
            archives.push(digest);
        }
        let bytes = pending.iter().try_fold(self.bytes(), |total, item| {
            total.checked_add(item.selection.bytes)
        });
        if archives.len() > MAX_ARCHIVES
            || self.items.len() + pending.len() > MAX_PROJECTS
            || bytes.is_none_or(|bytes| bytes > MAX_SELECTED_BYTES)
        {
            return Err("Предел пакета: 8 архивов, 32 проекта и 128 МиБ.".into());
        }
        // One archive has one path owner. Copies with the same digest do not
        // silently redirect already selected members to a different folder.
        if self
            .items
            .iter()
            .any(|item| item.selection.archive == digest && item.path != path)
        {
            return Err("Этот архив уже выбран из другой папки. Удалите прежний выбор.".into());
        }
        self.items.extend(pending);
        self.items.sort_by_key(|item| {
            (
                archives
                    .iter()
                    .position(|value| *value == item.selection.archive)
                    .unwrap(),
                MEMBERS
                    .iter()
                    .position(|name| *name == item.selection.member)
                    .unwrap(),
            )
        });
        self.selected = None;
        self.picked = [false; 6];
        self.page = 0;
        Ok(())
    }
}

impl Panel {
    pub fn batch_mode(&self) -> bool {
        self.batched && self.tab == 0
    }

    pub fn batch_archive_view(&self) -> bool {
        self.batch_mode() && self.batch_state.archive_view
    }

    pub(super) fn batch_ready(&self) -> bool {
        self.batch_state.plan.is_some() && self.batch_state.session.is_none()
    }

    pub(super) fn toggle_batch(&mut self) {
        let enable = !self.batch_mode();
        self.reset();
        self.batched = enable;
        self.draft = false;
        self.history = false;
        self.archived = false;
        self.from = None;
        self.profile = None;
        self.to = None;
        self.focus = if enable { 27 } else { 3 };
        self.note = if enable {
            "Добавьте проекты сохранённых архивов и выберите основу профиля.".into()
        } else {
            CHECK.into()
        };
        self.detail = if enable {
            "До 8 архивов · 32 проектов · 128 МиБ. Открытие — отдельная команда.".into()
        } else {
            String::new()
        };
    }

    fn batch_changed(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.batch_state.plan = None;
        self.batch_state.session = None;
        self.done = false;
        self.failed = false;
        self.detail.clear();
    }

    fn batch_error(&mut self, reason: String) {
        self.batch_changed();
        self.failed = true;
        self.note = reason;
        self.focus = if self.batch_archive_view() { 34 } else { 10 };
    }

    pub(super) fn batch_visible(&self, key: usize) -> bool {
        if matches!(key, 0..=2 | 9 | 12 | 16 | 25..=27) {
            return true;
        }
        if self.batch_archive_view() {
            matches!(key, 3 | 28..=35)
        } else {
            match key {
                4 | 5 | 10 | 11 | 39..=42 => true,
                36..=38 => self.batch_state.row(key).is_some(),
                _ => false,
            }
        }
    }

    pub(super) fn batch_enabled(&self, key: usize) -> bool {
        if self.busy() {
            return key == 9 && self.batch_state.cancellable();
        }
        let state = &self.batch_state;
        match key {
            10 => {
                !state.items.is_empty()
                    && self.profile.is_some()
                    && self.to.is_some()
                    && state.session.is_none()
            }
            11 => state.session.is_some(),
            28..=33 => state.project(key).is_some(),
            34 => self.from.is_some(),
            35 => state.picked.iter().any(|picked| *picked),
            36..=38 => state.row(key).is_some(),
            39 => state.page > 0,
            40 => (state.page + 1) * PAGE_SIZE < state.items.len(),
            41 => state.selected.is_some(),
            _ => true,
        }
    }

    pub(super) fn batch_chosen(&self, key: usize) -> bool {
        match key {
            0 | 26 => true,
            28..=33 => self.batch_state.picked[key - 28],
            36..=38 => self
                .batch_state
                .row(key)
                .is_some_and(|(index, _)| self.batch_state.selected == Some(index)),
            _ => false,
        }
    }

    pub(super) fn batch_id(&self, key: usize) -> Option<&'static str> {
        if key == 26 {
            return Some("import.batch_mode");
        }
        if !self.batch_mode() {
            return None;
        }
        Some(match key {
            3 => "import.batch.source",
            4 => "import.batch.base",
            5 => "import.batch.destination",
            9 => "import.batch.back",
            10 => "import.batch.proceed",
            11 => "import.batch.open",
            27 => "import.batch.choose_archive",
            28 => "import.batch.primary.editor",
            29 => "import.batch.primary.score",
            30 => "import.batch.primary.midi",
            31 => "import.batch.backup.editor",
            32 => "import.batch.backup.score",
            33 => "import.batch.backup.midi",
            34 => "import.batch.inspect",
            35 => "import.batch.add",
            36 => "import.batch.row.0",
            37 => "import.batch.row.1",
            38 => "import.batch.row.2",
            39 => "import.batch.previous_page",
            40 => "import.batch.next_page",
            41 => "import.batch.remove",
            42 => "import.batch.saved",
            _ => return None,
        })
    }

    pub(super) fn batch_title(&self, key: usize) -> Option<String> {
        if key == 26 {
            return Some(
                if self.batch_mode() {
                    "Пакет профиля ✓"
                } else {
                    "Пакет профиля"
                }
                .into(),
            );
        }
        if !self.batch_mode() {
            return None;
        }
        let text = match key {
            3 => "Папка архива",
            4 => "Основа · pianino-…",
            5 => "Новая папка внутри",
            9 if self.batch_ready() || self.batch_state.cancellable() => "Отмена   Esc",
            9 if self.batch_archive_view() => "К пакету   Esc",
            9 => "Назад   Esc",
            10 if self.busy() => "Подождите…",
            10 if self.batch_ready() => "Создать профиль",
            10 if self.batch_state.session.is_some() => "Профиль готов",
            10 => "Проверить план",
            11 => "Открыть профиль",
            27 if self.batch_archive_view() => "К пакету",
            27 => "Добавить из архива…",
            28 | 31 => "Редактор",
            29 | 32 => "Партия",
            30 | 33 => "Копия MIDI",
            34 => "Проверить архив",
            35 => "Добавить выбранные",
            36..=38 => {
                let (_, item) = self.batch_state.row(key)?;
                let number = self
                    .batch_state
                    .archives()
                    .iter()
                    .position(|hash| *hash == item.selection.archive)?
                    + 1;
                return Some(format!("Архив {number} · {}", item.selection.label()));
            }
            39 => "Предыдущие",
            40 => "Следующие",
            41 => "Убрать выбранный",
            42 => "Готовый профиль…",
            _ => return None,
        };
        Some(text.into())
    }

    pub fn batch_summary(&self) -> String {
        let state = &self.batch_state;
        if self.batch_archive_view() {
            state.inspected.as_ref().map_or_else(
                || "Сначала проверьте архив; затем отметьте нужные проекты.".into(),
                |(_, archive)| archive.origin_label(),
            )
        } else {
            format!(
                "{} архивов · {} проектов · {} байт · страница {}/{}",
                state.archives().len(),
                state.items.len(),
                state.bytes(),
                state.page + 1,
                state.items.len().div_ceil(PAGE_SIZE).max(1),
            )
        }
    }

    pub fn batch_summaries(&self) -> Vec<String> {
        if !self.batch_mode() {
            return Vec::new();
        }
        let mut summaries = vec![self.batch_summary()];
        let state = &self.batch_state;
        if self.batch_archive_view() {
            if let Some((path, archive)) = &state.inspected {
                summaries.push(format!(
                    "Архив {} · SHA-256 {}",
                    path.display(),
                    archive.plan.digest
                ));
                summaries.extend(archive.plan.slots.iter().map(|slot| slot.summary()));
            }
        } else {
            for (index, item) in state.items.iter().enumerate() {
                summaries.push(format!(
                    "{}. {} · архив {} · SHA-256 {} · {} байт · {}",
                    index + 1,
                    item.selection.label(),
                    hex(&item.selection.archive),
                    hex(&item.selection.project),
                    item.selection.bytes,
                    item.path.display(),
                ));
            }
            if let Some(plan) = &state.plan {
                summaries.push(format!("План SHA-256: {}", plan.digest()));
            }
            if let Some((path, receipt)) = &state.session {
                summaries.push(format!(
                    "Готовый профиль {} · SHA-256 {}",
                    path.display(),
                    receipt.digest()
                ));
            }
        }
        summaries
    }

    fn spawn_batch(
        &mut self,
        hwnd: Handle,
        phase: Phase,
        work: impl FnOnce() -> Result<Outcome, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Предыдущая операция ещё завершается.".into());
        }
        // SAFETY: reserve this panel's timer before starting any worker.
        if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
            return Err(BAD.into());
        }
        self.epoch = self.epoch.wrapping_add(1);
        let task = match std::thread::Builder::new()
            .name("draft-profile".into())
            .spawn(work)
        {
            Ok(task) => task,
            Err(_) => {
                stop_timer(hwnd);
                return Err(BAD.into());
            }
        };
        self.batch_state.job = Some(Job {
            epoch: self.epoch,
            phase,
            task,
        });
        self.batch_state.cancelled = false;
        self.failed = false;
        self.note = match phase {
            Phase::InspectArchive => "Проверяем архив и все его файлы…",
            Phase::Plan => "Сверяем основу и выбранные проекты…",
            Phase::Create => "Создаём и проверяем самостоятельный профиль…",
            Phase::InspectProfile => "Проверяем сохранённый профиль и рабочую библиотеку…",
            Phase::Launch => "Профиль открыт отдельно. Для возврата закройте второе окно.",
        }
        .into();
        Ok(())
    }

    fn pick_batch(&mut self, hwnd: Handle, ci: bool, key: usize) -> Result<(), String> {
        let path = if ci {
            let name = match key {
                3 => "PIANINO_BATCH_ARCHIVE",
                4 => "PIANINO_BATCH_BASE",
                5 => "PIANINO_BATCH_DESTINATION",
                _ => return Err(BAD.into()),
            };
            if key == 3 && self.batch_state.picker_index < MAX_ARCHIVES {
                let indexed = format!(
                    "PIANINO_BATCH_ARCHIVE_{}",
                    self.batch_state.picker_index + 1
                );
                if let Some(path) = std::env::var_os(indexed) {
                    self.batch_state.picker_index += 1;
                    Some(PathBuf::from(path))
                } else {
                    std::env::var_os(name).map(PathBuf::from)
                }
            } else {
                std::env::var_os(name).map(PathBuf::from)
            }
        } else {
            document::pick_folder(hwnd, false)?.pop()
        };
        if let Some(path) = path {
            self.batch_changed();
            match key {
                3 => {
                    self.from = Some(path);
                    self.batch_state.inspected = None;
                    self.batch_state.picked = [false; 6];
                    self.note = "Проверьте выбранный архив перед выбором проектов.".into();
                }
                4 => {
                    self.profile = Some(path);
                    self.note = "Основа выбрана. Проверьте полный план пакета.".into();
                }
                5 => {
                    self.to = Some(path);
                    self.note = "Внутри выбранной папки будет создан новый PianinoProfile-…".into();
                }
                _ => return Err(BAD.into()),
            }
        }
        Ok(())
    }

    fn inspect_batch_archive(&mut self, hwnd: Handle) -> Result<(), String> {
        let path = self.from.clone().ok_or("Выберите папку архива.")?;
        let exe = recognition::companion()?;
        self.batch_changed();
        self.batch_state.inspected = None;
        self.batch_state.picked = [false; 6];
        self.spawn_batch(hwnd, Phase::InspectArchive, move || {
            let report = recognition::invoke(
                &exe,
                &[
                    "--inspect-saved-draft".into(),
                    path.clone().into_os_string(),
                ],
            )?;
            Ok(Outcome::Archive(path, Archive::parse_report(&report)?))
        })
    }

    fn start_batch(&mut self, hwnd: Handle) -> Result<(), String> {
        let base = self
            .profile
            .clone()
            .ok_or("Выберите опубликованный перенос pianino-… как основу.")?;
        let parent = self.to.clone().ok_or("Выберите папку назначения.")?;
        let exe = recognition::companion()?;
        let mut selections = self.batch_state.arguments();
        if let Some(plan) = self.batch_state.plan.clone() {
            let output = parent.join(format!("PianinoProfile-{}", plan.digest()));
            self.spawn_batch(hwnd, Phase::Create, move || {
                let mut args = vec![
                    "--create-draft-profile".into(),
                    base.into_os_string(),
                    output.clone().into_os_string(),
                    plan.digest().into(),
                ];
                args.append(&mut selections);
                let report = recognition::invoke(&exe, &args)?;
                let created = SessionReceipt::parse_report(&report)?;
                if created.plan != plan {
                    return Err(BAD.into());
                }
                let report = recognition::invoke(
                    &exe,
                    &[
                        "--inspect-draft-profile".into(),
                        output.clone().into_os_string(),
                    ],
                )?;
                let checked = SessionReceipt::parse_report(&report)?;
                if checked != created {
                    return Err(BAD.into());
                }
                Ok(Outcome::Session(output, checked))
            })
        } else {
            let expected = self.batch_state.selections();
            self.spawn_batch(hwnd, Phase::Plan, move || {
                let mut args = vec!["--plan-draft-profile".into(), base.into_os_string()];
                args.append(&mut selections);
                let report = recognition::invoke(&exe, &args)?;
                let plan = Plan::parse_report(&report)?;
                if plan.selections != expected {
                    return Err("Состав пакета изменился. Проверьте архивы заново.".into());
                }
                Ok(Outcome::Plan(plan))
            })
        }
    }

    fn inspect_batch_profile(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        let path = if ci {
            std::env::var_os("PIANINO_BATCH_SAVED").map(PathBuf::from)
        } else {
            document::pick_folder(hwnd, false)?.pop()
        };
        let Some(path) = path else {
            return Ok(());
        };
        let exe = recognition::companion()?;
        self.batch_changed();
        self.spawn_batch(hwnd, Phase::InspectProfile, move || {
            let report = recognition::invoke(
                &exe,
                &[
                    "--inspect-draft-profile".into(),
                    path.clone().into_os_string(),
                ],
            )?;
            Ok(Outcome::Session(
                path,
                SessionReceipt::parse_report(&report)?,
            ))
        })
    }

    fn launch_batch(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        let (path, receipt) = self
            .batch_state
            .session
            .clone()
            .ok_or("Сначала проверьте готовый профиль.")?;
        let exe = recognition::companion()?;
        let studio = std::env::current_exe().map_err(|_| BAD)?;
        let child_id = self.batch_state.child_id.clone();
        self.spawn_batch(hwnd, Phase::Launch, move || {
            profile_launch::launch(&exe, &studio, &path, &receipt, ci, &child_id)?;
            Ok(Outcome::Closed)
        })
    }

    pub(super) fn cancel_batch(&mut self) {
        if self.batch_state.cancellable() {
            self.batch_changed();
            self.batch_state.cancelled = true;
            self.note = "Проверка отменена. Дожидаемся завершения чтения.".into();
        }
    }
}

/// Returns true if N consumed this action. Mode switches keep the common
/// toolbar's implementation, which clears N's capabilities before switching.
pub(super) fn activate(hwnd: Handle, app: &mut App, key: usize) -> bool {
    let Some(p) = &mut app.import else {
        return false;
    };
    if key == 26 {
        p.toggle_batch();
        return true;
    }
    if !p.batch_mode() || matches!(key, 0..=2 | 12 | 16 | 25) {
        return false;
    }
    let result = match key {
        3..=5 => p.pick_batch(hwnd, app.ci, key),
        9 if p.busy() => {
            p.cancel_batch();
            Ok(())
        }
        9 if p.batch_ready() => {
            p.batch_changed();
            p.note = "План отменён. Выбранные проекты сохранены в пакете.".into();
            Ok(())
        }
        9 if p.batch_archive_view() => {
            p.batch_changed();
            p.batch_state.archive_view = false;
            p.focus = 27;
            p.note = "Добавленные проекты сохранены в пакете.".into();
            Ok(())
        }
        9 => {
            app.import = None;
            app.hover = None;
            app.focus = Some(6);
            return true;
        }
        10 => p.start_batch(hwnd),
        11 => p.launch_batch(hwnd, app.ci),
        27 => {
            p.batch_changed();
            p.batch_state.archive_view = !p.batch_state.archive_view;
            p.focus = if p.batch_archive_view() { 3 } else { 27 };
            p.note = if p.batch_archive_view() {
                "Выберите и проверьте архив, затем отметьте нужные проекты.".into()
            } else {
                "Проверьте состав пакета, основу и папку назначения.".into()
            };
            Ok(())
        }
        28..=33 => {
            p.batch_changed();
            p.batch_state.picked[key - 28] ^= true;
            p.note = "Выбор отмечен. Добавление в пакет выполняется отдельной командой.".into();
            Ok(())
        }
        34 => p.inspect_batch_archive(hwnd),
        35 => {
            let result = p
                .from
                .clone()
                .ok_or_else(|| BAD.to_owned())
                .and_then(|path| p.batch_state.add(&path));
            if result.is_ok() {
                p.batch_changed();
                p.batch_state.archive_view = false;
                p.focus = 27;
                p.note = "Проекты добавлены. Можно выбрать другой архив или проверить план.".into();
            }
            result
        }
        36..=38 => {
            p.epoch = p.epoch.wrapping_add(1);
            p.batch_state.selected = p.batch_state.row(key).map(|(index, _)| index);
            Ok(())
        }
        39 | 40 => {
            p.epoch = p.epoch.wrapping_add(1);
            if key == 39 {
                p.batch_state.page -= 1;
            } else {
                p.batch_state.page += 1;
            }
            p.batch_state.selected = None;
            p.focus = 36;
            Ok(())
        }
        41 => {
            if let Some(index) = p.batch_state.selected.take() {
                p.batch_changed();
                p.batch_state.items.remove(index);
                p.batch_state.page = p
                    .batch_state
                    .page
                    .min(p.batch_state.items.len().saturating_sub(1) / PAGE_SIZE);
                p.note = "Проект убран из пакета. Исходный архив сохранён.".into();
            }
            Ok(())
        }
        42 => p.inspect_batch_profile(hwnd, app.ci),
        _ => Ok(()),
    };
    if let Err(reason) = result {
        p.batch_error(reason);
    }
    true
}

pub(super) fn poll(hwnd: Handle, app: &mut App) {
    let p = app.import.as_mut().unwrap();
    if !p
        .batch_state
        .job
        .as_ref()
        .is_some_and(|job| job.task.is_finished())
    {
        return;
    }
    stop_timer(hwnd);
    let job = p.batch_state.job.take().unwrap();
    let result = job.task.join().unwrap_or_else(|_| Err(BAD.into()));
    if job.epoch != p.epoch || !p.batch_mode() {
        p.note = "Проверка отменена. Готовый профиль не активирован.".into();
        p.focus = if p.batch_archive_view() { 34 } else { 10 };
        invalidate(hwnd);
        return;
    }
    p.epoch = p.epoch.wrapping_add(1);
    match result {
        Ok(Outcome::Archive(path, archive)) if p.from.as_ref() == Some(&path) => {
            p.batch_state.inspected = Some((path, archive));
            p.note = "Архив проверен. Отметьте проекты и добавьте их в пакет.".into();
            p.focus = (28..=33).find(|key| p.enabled(*key)).unwrap_or(27);
        }
        Ok(Outcome::Plan(plan)) => {
            p.detail = format!(
                "{} проектов · план {}… · новое независимое окно",
                plan.selections.len(),
                &plan.digest()[..12]
            );
            p.note = "План готов. Сверьте состав и подтвердите создание профиля.".into();
            p.batch_state.plan = Some(plan);
            p.focus = 10;
        }
        Ok(Outcome::Session(path, receipt)) => {
            p.detail = path.to_string_lossy().into_owned();
            p.batch_state.session = Some((path, receipt));
            p.batch_state.plan = None;
            p.done = true;
            p.note = "Профиль проверен. Откройте его отдельной командой.".into();
            p.focus = 11;
        }
        Ok(Outcome::Closed) => {
            p.note =
                "Окно профиля закрыто. Для повторного открытия нажмите «Открыть профиль».".into();
            p.focus = 11;
        }
        Ok(_) => p.batch_error("Выбранная папка изменилась. Повторите проверку.".into()),
        Err(reason) => p.batch_error(reason),
    }
    invalidate(hwnd);
}

pub(super) fn metric(app: &App, key: usize) -> isize {
    let Some(p) = &app.import else {
        return 0;
    };
    let state = &p.batch_state;
    match key {
        880 => p.batch_mode() as isize,
        881 => p.batch_archive_view() as isize,
        882 => state.items.len() as isize,
        883 => state.archives().len() as isize,
        884 => p.batch_ready() as isize,
        885 => state.session.is_some() as isize,
        886 => p.busy() as isize,
        887 => p.failed as isize,
        888 => state.picked.iter().filter(|picked| **picked).count() as isize,
        889 => state.selected.map_or(-1, |index| index as isize),
        890 => state.child_id.load(Ordering::Acquire) as isize,
        _ => -1,
    }
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;
