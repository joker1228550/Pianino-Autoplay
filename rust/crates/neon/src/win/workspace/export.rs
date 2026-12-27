//! D02 keeps one preview/publication worker until its terminal join. A modal
//! visit owns its commands; stale UIA nodes cannot save another visit's file.
use super::super::sound::work::{Failure, Job};
use super::*;
use crate::{
    diagnostics::faults::{Fault, Operation, Reason},
    export_plan::{self, Capture, Format, Prepared, Published, Request, Version},
};
use std::{path::PathBuf, sync::Arc};

const TIMER: usize = 73;
#[link(name = "shell32")]
unsafe extern "system" {
    fn DragFinish(drop: Handle);
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Format(Format),
    Version(Version),
    Destination,
    Replacement,
    Preview,
    Acknowledge,
    Save,
    Replace,
    ConfirmReplace,
    Cancel,
    Details(usize),
}
impl Control {
    pub fn id(self) -> String {
        match self {
            Self::Format(format) => format!("export.format.{}", format.id()),
            Self::Version(version) => format!("export.version.{}", version.id()),
            Self::Destination => "export.destination".into(),
            Self::Replacement => "export.replace.select".into(),
            Self::Preview => "export.preview".into(),
            Self::Acknowledge => "export.acknowledge".into(),
            Self::Save => "export.save".into(),
            Self::Replace => "export.replace".into(),
            Self::ConfirmReplace => "export.replace.confirm".into(),
            Self::Cancel => "export.cancel".into(),
            Self::Details(page) => format!("export.details.page.{page}"),
        }
    }
}
enum Done {
    Preview(Box<Prepared>),
    Saved(Published),
}
pub struct Panel {
    context: Option<Format>,
    pub format: Format,
    pub version: Version,
    pub path: Option<PathBuf>,
    pub replacement: bool,
    pub status: String,
    pub error: bool,
    pub acknowledged: bool,
    pub visit: u64,
    pub generation: u64,
    pub detail_page: usize,
    pub confirming: bool,
    confirmation_lines: Vec<String>,
    prepared: Option<Prepared>,
    job: Option<Job<Done, String>>,
    reason: Reason,
    closing: bool,
    window_close: bool,
    faults: Vec<Fault>,
}
impl Panel {
    fn new(visit: u64) -> Self {
        Self {
            context: None,
            format: Format::Project,
            version: Version::Working,
            path: None,
            replacement: false,
            status: "Выберите формат, версию и имя. Затем просмотрите состав файла. Для существующего файла потребуется отдельное подтверждение замены.".into(),
            error: false,
            acknowledged: false,
            visit,
            generation: 1,
            detail_page: 0,
            confirming: false,
            confirmation_lines: Vec::new(),
            prepared: None,
            job: None,
            reason: Reason::Preparation,
            closing: false,
            window_close: false,
            faults: Vec::new(),
        }
    }
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub fn contextual(&self) -> bool {
        self.context.is_some()
    }
    pub fn formats(&self) -> &[Format] {
        self.context
            .as_ref()
            .map_or(&Format::ALL, std::slice::from_ref)
    }
    pub fn lines(&self) -> &[String] {
        if self.confirming {
            return &self.confirmation_lines;
        }
        self.prepared
            .as_ref()
            .map_or(&[], |ready| ready.lines.as_slice())
    }
    pub fn publication_control(&self) -> Control {
        if self.confirming {
            Control::ConfirmReplace
        } else if self.prepared.as_ref().is_some_and(Prepared::will_replace) {
            Control::Replace
        } else {
            Control::Save
        }
    }
    pub fn selected(&self, control: Control) -> Option<bool> {
        match control {
            Control::Format(format) => Some(self.format == format),
            Control::Version(version) => Some(self.version == version),
            Control::Acknowledge => Some(self.acknowledged),
            Control::Replacement => Some(self.replacement),
            _ => None,
        }
    }
    pub fn enabled(&self, control: Control) -> bool {
        if control == Control::Cancel {
            return !self.closing;
        }
        if self.busy() || self.closing {
            return false;
        }
        match control {
            Control::Format(format) => self.formats().contains(&format),
            Control::Version(version) => self.format.accepts(version),
            Control::Preview => self.path.is_some() && !self.confirming,
            Control::Replacement => !self.contextual() && self.path.is_some(),
            Control::Save | Control::Replace | Control::ConfirmReplace => {
                self.prepared.as_ref().is_some_and(|ready| {
                    (!ready.limited || self.acknowledged)
                        && match control {
                            Control::Save => !ready.will_replace() && !self.confirming,
                            Control::Replace => ready.will_replace() && !self.confirming,
                            Control::ConfirmReplace => ready.will_replace() && self.confirming,
                            _ => false,
                        }
                })
            }
            Control::Acknowledge => self.prepared.as_ref().is_some_and(|ready| ready.limited),
            _ => true,
        }
    }
    fn invalidate_preview(&mut self) {
        self.prepared = None;
        self.confirming = false;
        self.confirmation_lines.clear();
        self.acknowledged = false;
        self.detail_page = 0;
        self.generation = self
            .generation
            .checked_add(1)
            .expect("export revisions exhausted");
        self.error = false;
        self.status = "Параметры изменены. Просмотрите состав перед сохранением.".into();
    }
    fn request(&self) -> Option<Request> {
        Some(Request {
            format: self.format,
            version: self.version,
            path: self.path.clone()?,
            replace: self.replacement,
        })
    }
    fn fail(&mut self, message: impl Into<String>) {
        self.detail_page = 0;
        self.prepared = None;
        self.confirming = false;
        self.confirmation_lines.clear();
        self.acknowledged = false;
        self.generation = self
            .generation
            .checked_add(1)
            .expect("export revisions exhausted");
        self.status = message.into();
        self.error = true;
    }
    fn record(&mut self, reason: Reason) {
        self.faults.push(Fault {
            operation: Operation::DocumentExport,
            reason,
        });
    }
    fn stop(&mut self, window: bool) {
        self.detail_page = 0;
        self.closing = true;
        self.window_close |= window;
        self.prepared = None;
        self.confirming = false;
        self.confirmation_lines.clear();
        self.acknowledged = false;
        if let Some(job) = &self.job {
            job.stop();
        }
        if !self.error {
            self.status = "Отмена: ожидается завершение операции. Исходник не изменён.".into();
        }
    }
    fn receive(&mut self, result: Result<Done, Failure<String>>, current: bool) {
        self.detail_page = 0;
        self.confirming = false;
        self.confirmation_lines.clear();
        self.generation = self
            .generation
            .checked_add(1)
            .expect("export revisions exhausted");
        match result {
            Ok(Done::Preview(ready)) if !self.closing && current => {
                self.prepared = Some(*ready);
                self.status =
                    "Состав проверен. Для ограниченного формата подтвердите перечисленные потери."
                        .into();
                self.error = false;
            }
            Ok(Done::Preview(_)) => {
                if !self.closing {
                    self.fail(export_plan::STALE);
                }
            }
            Ok(Done::Saved(saved)) => {
                self.prepared = None;
                self.status = if self.error {
                    format!("{}. {}", saved.description(), self.status)
                } else {
                    saved.description()
                };
                // A late cancellation cannot undo a real publication.
            }
            Err(Failure::Cancelled) => {
                if !self.closing && !self.error {
                    self.status = "Экспорт отменён.".into();
                }
            }
            Err(Failure::Fault(message)) => {
                self.record(self.reason);
                self.fail(message);
            }
            Err(Failure::Panicked) => {
                self.record(Reason::WorkerPanic);
                self.fail("Обработка экспорта завершилась с ошибкой. Повторите предпросмотр.");
            }
        }
    }
}

fn game(app: &App) -> Option<&Arc<pianino_assist::majestic::Review>> {
    app.game
        .active
        .as_ref()
        .filter(|review| {
            review.matches_prepared_project(&app.book.project, &app.keyboard.preparation())
        })
        .or_else(|| super::accepted_game_assist(app))
}
fn capture(app: &App) -> Result<Capture, String> {
    Capture::new(
        &app.book,
        app.bank.clone(),
        app.sound.applied,
        app.player.bank_selection(),
        game(app).cloned(),
    )
}
fn current(app: &App, ready: &Prepared) -> bool {
    ready.stamp.matches(
        &app.book,
        &app.bank,
        app.sound.applied,
        app.player.bank_selection(),
        game(app),
    )
}
fn task_error(error: export_plan::Failure) -> Failure<String> {
    match error {
        export_plan::Failure::Cancelled => Failure::Cancelled,
        export_plan::Failure::Fault(why) => Failure::Fault(why),
    }
}
pub(crate) fn busy(app: &App) -> bool {
    app.workspace.export.as_ref().is_some_and(Panel::busy)
}
pub(crate) fn enabled(app: &App, control: Control) -> bool {
    app.workspace.export.as_ref().is_some_and(|panel| {
        panel.enabled(control)
            && (!matches!(
                control,
                Control::Save | Control::Replace | Control::ConfirmReplace
            ) || panel.prepared.as_ref().is_some_and(|ready| {
                ready.stamp.quick_matches(
                    &app.book,
                    &app.bank,
                    app.sound.applied,
                    app.player.bank_selection(),
                    game(app),
                )
            }))
    })
}
pub(crate) fn help(app: &App, control: Control) -> String {
    let Some(panel) = &app.workspace.export else {
        return String::new();
    };
    match control {
        Control::Destination if panel.contextual() => panel.path.as_ref().map_or_else(|| "Выберите новое полное имя файла. Исходник и существующие копии не перезаписываются.".into(), |path| format!("{}. Для смены пути нажмите эту кнопку; потребуется новый предпросмотр. Существующий файл не заменяется.", path.display())),
        Control::Version(version) if !panel.format.accepts(version) => "Эта версия не представима в выбранном формате. Выберите доступную версию или другой формат.".into(),
        Control::Destination => panel.path.as_ref().map_or_else(|| "Выберите полное имя файла. Замена существующего требует просмотра и отдельного подтверждения.".into(), |path| format!("{}. Для смены пути нажмите эту кнопку; потребуется новый предпросмотр.", path.display())),
        Control::Replacement => "Явно выбрать или отменить режим замены существующего файла. После выбора просмотрите конкретный файл и отдельно подтвердите замену. Новая копия не требует этого режима.".into(),
        Control::Preview => "Показать состав, выбранную версию и ограничения. Предпросмотр не создаёт файл и не запускает звук.".into(),
        Control::Save => "Создать проверенную копию по выбранному пути. При смене источника, редакции или параметров нужен новый предпросмотр.".into(),
        Control::Replace => "Перейти к отдельному подтверждению замены конкретного просмотренного файла. Сейчас файл не меняется.".into(),
        Control::ConfirmReplace => panel.confirmation_lines.join(" "),
        Control::Acknowledge => panel.lines().join(" "),
        Control::Cancel => if panel.busy() { "Отменить операцию. Дождаться завершения фоновой записи и проверки; уже опубликованный файл сохранится." } else if panel.confirming { "Отменить подтверждение замены. Для повторной попытки нужен новый просмотр." } else { "Вернуться к прежнему экрану. Текущий проект остаётся открытым." }.into(),
        Control::Details(_) => "Следующая или предыдущая страница состава, ограничений и полного пути файла.".into(),
        _ => "Выбор формата или версии сбрасывает прежний предпросмотр.".into(),
    }
}
pub(crate) fn open(app: &mut App) {
    if app.workspace.export.is_some() {
        return;
    }
    app.workspace.export_serial = app
        .workspace
        .export_serial
        .checked_add(1)
        .expect("export visits exhausted");
    app.workspace.export = Some(Panel::new(app.workspace.export_serial));
    app.workspace.more = false;
    app.workspace.drawer = false;
    app.workspace.focus = Some(Action::ExportControl(Control::Format(Format::Project)));
    app.workspace.hover = None;
    app.focus = None;
}
/// E07 supplies an explicit source format while reusing the same preview,
/// publication and terminal join. General D02 keeps its six format choices.
pub(crate) fn open_source(app: &mut App, kind: export_plan::SourceKind) {
    if app.workspace.export.is_some() {
        return;
    }
    open(app);
    let format = Format::Source(kind);
    let panel = app.workspace.export.as_mut().expect("new export visit");
    panel.context = Some(format);
    panel.format = format;
    panel.version = Version::Original;
    panel.status = "Выберите новое имя для точной копии исходного материала. Предпросмотр проверит архив и покажет состав; затем подтвердите ограничения и сохраните.".into();
    app.workspace.focus = Some(Action::ExportControl(Control::Destination));
}
/// E07 keeps its selected archive view while D02 reviews and publishes a new
/// MIDI on its existing worker. The source stamp also binds the selection.
pub(crate) fn open_stream(app: &mut App, stream: export_plan::Stream) {
    if app.workspace.export.is_some() {
        return;
    }
    open(app);
    let format = Format::Stream(stream);
    let panel = app.workspace.export.as_mut().expect("new export visit");
    panel.context = Some(format);
    panel.format = format;
    panel.version = Version::Original;
    panel.status = "Выберите новое имя MIDI выбранного потока. Предпросмотр проверит исходные сообщения и покажет ограничения; затем подтвердите их и сохраните.".into();
    app.workspace.focus = Some(Action::ExportControl(Control::Destination));
}
fn schedule(hwnd: Handle, panel: &mut Panel) {
    if panel.busy() {
        if unsafe { SetTimer(hwnd, TIMER, 20, 0) } == 0 {
            if let Some(job) = &panel.job {
                job.stop();
            }
            panel.record(Reason::OwnerTimer);
            panel.fail("Не удалось запустить наблюдение за экспортом. Операция отменяется.");
        }
    } else {
        unsafe { KillTimer(hwnd, TIMER) };
    }
}
pub(crate) fn activate(hwnd: Handle, app: &mut App, control: Control) {
    if !app
        .workspace
        .export
        .as_ref()
        .is_some_and(|panel| panel.enabled(control))
    {
        return;
    }
    let Some(mut panel) = app.workspace.export.take() else {
        return;
    };
    match control {
        Control::Details(page) => {
            panel.detail_page = page;
            panel.generation += 1;
        }
        Control::Format(format) => {
            if panel.format != format {
                panel.format = format;
                panel.version = format.default_version();
                panel.path = None;
                panel.replacement = false;
                panel.invalidate_preview();
            }
        }
        Control::Version(version) => {
            if panel.version != version {
                panel.version = version;
                panel.invalidate_preview();
            }
        }
        Control::Destination => match document::pick_export(hwnd, app.ci, panel.format.extension())
        {
            Ok(Some(path)) => {
                panel.path = Some(path);
                panel.replacement = false;
                panel.invalidate_preview();
            }
            Ok(None) => {}
            Err(why) => panel.fail(why),
        },
        Control::Replacement => {
            panel.replacement = !panel.replacement;
            panel.invalidate_preview();
            panel.status = if panel.replacement { "Выбран режим замены. Просмотрите существующий файл; затем потребуется отдельное подтверждение." } else { "Выбрана новая копия. Существующие файлы не будут заменены." }.into();
        }
        Control::Acknowledge => {
            panel.acknowledged = !panel.acknowledged;
            panel.confirming = false;
            panel.confirmation_lines.clear();
            panel.detail_page = 0;
            panel.generation += 1;
        }
        Control::Preview => {
            panel.invalidate_preview();
            match capture(app).and_then(|source| {
                let request = panel.request().ok_or("Выберите имя файла.")?;
                request.validate()?;
                Job::spawn(move |cancel| {
                    source
                        .prepare(request, cancel)
                        .map(|ready| Done::Preview(Box::new(ready)))
                        .map_err(task_error)
                })
                .map_err(|_| "Не удалось запустить предпросмотр.".into())
            }) {
                Ok(job) => {
                    panel.reason = Reason::Preparation;
                    panel.job = Some(job);
                    panel.status = "Проверяется состав выбранной версии…".into();
                }
                Err(why) => panel.fail(why),
            }
        }
        Control::Replace => {
            if let Some(ready) = &panel.prepared {
                if panel.request().as_ref() != Some(&ready.request) || !current(app, ready) {
                    panel.fail(export_plan::STALE);
                } else {
                    panel.confirmation_lines = ready.confirmation_lines();
                    panel.confirming = true;
                    panel.detail_page = 0;
                    panel.generation += 1;
                    // A second Enter cannot consent on the vanished command.
                    app.workspace.focus = Some(Action::ExportControl(Control::Cancel));
                }
            }
        }
        Control::Save | Control::ConfirmReplace => {
            if let Some(ready) = panel.prepared.take() {
                if panel.request().as_ref() != Some(&ready.request) || !current(app, &ready) {
                    panel.invalidate_preview();
                    panel.fail(export_plan::STALE);
                } else {
                    panel.detail_page = 0;
                    panel.confirming = false;
                    panel.confirmation_lines.clear();
                    panel.generation += 1;
                    let replacing = control == Control::ConfirmReplace;
                    match Job::spawn(move |cancel| {
                        if replacing {
                            ready.replace(cancel)
                        } else {
                            ready.publish(cancel)
                        }
                        .map(Done::Saved)
                        .map_err(task_error)
                    }) {
                        Ok(job) => {
                            panel.reason = Reason::Publication;
                            panel.job = Some(job);
                            panel.status = if replacing { "Готовится замена и резервная копия. Ожидайте завершения записи и проверки…" } else { "Сохраняется проверенная копия…" }.into();
                            panel.error = false;
                        }
                        Err(_) => panel
                            .fail("Не удалось запустить сохранение. Просмотрите состав ещё раз."),
                    }
                }
            }
        }
        Control::Cancel => {
            if panel.confirming && !panel.busy() {
                panel.invalidate_preview();
                panel.status =
                    "Замена отменена. Перед повторной попыткой просмотрите файл заново.".into();
                app.workspace.focus = Some(Action::ExportControl(Control::Preview));
            } else {
                panel.stop(false);
            }
        }
    }
    schedule(hwnd, &mut panel);
    app.workspace.export = Some(panel);
    finish(hwnd, app);
    invalidate(hwnd);
}
fn report(app: &mut App, panel: &mut Panel) {
    for fault in panel.faults.drain(..) {
        if let Some(logger) = app.diagnostic.as_mut() {
            logger.record_failure(fault);
        }
    }
}
fn finish(hwnd: Handle, app: &mut App) {
    let Some(mut panel) = app.workspace.export.take() else {
        return;
    };
    report(app, &mut panel);
    if panel.closing && !panel.busy() {
        if panel.error
            || panel.status.starts_with("Сохранено:")
            || panel.status.starts_with("Заменено:")
        {
            app.hud_error = Some(panel.status.clone());
        }
        if panel.window_close {
            // An updater refusal never creates this ordinary close intent.
            if update_owner::closing() || unsafe { PostMessageW(hwnd, 0x10, 0, 0) } == 0 {
                app.workspace.export = Some(panel);
                return;
            }
        }
        app.workspace.focus = None;
        app.workspace.hover = None;
        unsafe { KillTimer(hwnd, TIMER) };
    } else {
        app.workspace.export = Some(panel);
    }
}
pub(crate) fn poll_completed(hwnd: Handle, app: &mut App) {
    let cancelled = app
        .workspace
        .export
        .as_ref()
        .and_then(|panel| panel.job.as_ref())
        .is_some_and(Job::cancelled);
    let result = app
        .workspace
        .export
        .as_mut()
        .and_then(|panel| panel.job.as_mut())
        .and_then(Job::poll);
    if let Some(result) = result {
        let valid = match &result {
            Ok(Done::Preview(ready)) => !cancelled && current(app, ready),
            _ => true,
        };
        if let Some(panel) = &mut app.workspace.export {
            panel.job = None;
            panel.receive(result, valid);
            unsafe { KillTimer(hwnd, TIMER) };
        }
        finish(hwnd, app);
        invalidate(hwnd);
    } else if app
        .workspace
        .export
        .as_ref()
        .is_some_and(|panel| panel.closing && !panel.busy())
    {
        finish(hwnd, app);
    }
    let stale = app
        .workspace
        .export
        .as_ref()
        .and_then(|panel| panel.prepared.as_ref())
        .is_some_and(|ready| {
            !ready.stamp.quick_matches(
                &app.book,
                &app.bank,
                app.sound.applied,
                app.player.bank_selection(),
                game(app),
            )
        });
    if stale && let Some(panel) = &mut app.workspace.export {
        panel.invalidate_preview();
        panel.fail(export_plan::STALE);
        invalidate(hwnd);
    }
}
pub(crate) fn guard_close(hwnd: Handle, app: &mut App) -> bool {
    if !busy(app) {
        return false;
    }
    if !update_owner::closing()
        && let Some(panel) = &mut app.workspace.export
    {
        panel.stop(true);
    }
    invalidate(hwnd);
    true
}
pub(crate) fn drain_on_shutdown(app: &mut App) {
    let Some(mut panel) = app.workspace.export.take() else {
        return;
    };
    panel.stop(false);
    if let Some(mut job) = panel.job.take()
        && let Some(result) = job.cancel_and_join()
    {
        panel.receive(result, false);
    }
    report(app, &mut panel);
    if panel.error
        || panel.status.starts_with("Сохранено:")
        || panel.status.starts_with("Заменено:")
    {
        app.hud_error = Some(panel.status);
    }
}
pub(crate) fn route(
    hwnd: Handle,
    app: &mut App,
    layout: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    if app.workspace.export.is_none() {
        return false;
    }
    if msg == 0x104 && wp == 0x73 && lp & (1 << 29) != 0 {
        if lp & (1 << 30) == 0 {
            unsafe { PostMessageW(hwnd, 0x10, 0, 0) };
        }
        return true;
    }
    if msg == 0x113 && wp == TIMER {
        return true;
    }
    if msg == 0x233 {
        unsafe { DragFinish(wp as Handle) };
        return true;
    }
    if matches!(msg, 0x200..=0x202) {
        let hit = layout.workspace_hit(app, lp as i16 as i32, (lp >> 16) as i16 as i32);
        app.workspace.hover = hit;
        if msg == 0x201
            && let Some(Action::ExportControl(control)) = hit
        {
            accessibility::product_focus();
            app.workspace.focus = hit;
            activate(hwnd, app, control);
        }
        invalidate(hwnd);
        return true;
    }
    if msg == 0x100 && lp & (1 << 30) == 0 {
        if wp == 27 {
            activate(hwnd, app, Control::Cancel);
        } else if wp == 9 {
            let items = layout
                .workspace_actions(app)
                .into_iter()
                .map(|entry| entry.0)
                .filter(|&action| super::enabled(app, action))
                .collect::<Vec<_>>();
            let index = app
                .workspace
                .focus
                .and_then(|focused| items.iter().position(|&candidate| candidate == focused));
            let backwards = unsafe { GetKeyState(16) < 0 };
            if !items.is_empty() {
                let next = if backwards {
                    index.map_or(items.len() - 1, |i| (i + items.len() - 1) % items.len())
                } else {
                    index.map_or(0, |i| (i + 1) % items.len())
                };
                app.workspace.focus = Some(items[next]);
            }
            invalidate(hwnd);
        } else if matches!(wp, 13 | 32)
            && let Some(Action::ExportControl(control)) = app.workspace.focus
        {
            activate(hwnd, app, control);
        }
        return true;
    }
    // Never pass covered keyboard, wheel, drop or pointer controls to Studio.
    matches!(msg, 0x100..=0x109 | 0x20a | 0x20e | 0x201..=0x209)
}

#[cfg(test)]
mod tests;
