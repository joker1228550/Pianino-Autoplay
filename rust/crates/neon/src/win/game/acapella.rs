//! Configuration-only view. Hash and enumerate on a bounded worker;
//! the game transport is not started from this view yet.
use super::*;
mod preview;
use pianino_neon::acapella::{
    audio::analysis::{PreparedVocal, Report},
    binding::{Binding, Settings, SongIdentity, Store as Bindings},
    profile::{Profile, Store as Profiles},
    voice_key::PhysicalKey,
};
use std::sync::atomic::{AtomicBool, Ordering};

pub const ENTRY: usize = 0x920;
pub const ATTACH: usize = 0x921;
pub const REMOVE: usize = 0x922;
pub const ENABLED: usize = 0x923;
pub const VOLUME_DOWN: usize = 0x924;
pub const VOLUME_UP: usize = 0x925;
pub const OFFSET_DOWN: usize = 0x926;
pub const OFFSET_UP: usize = 0x927;
pub const NORMALIZE: usize = 0x928;
pub const MODE: usize = 0x929;
pub const VOCAL: usize = 0x92a;
pub const MONITOR: usize = 0x92b;
pub const REFRESH: usize = 0x92c;
pub const VOICE: usize = 0x92d;
pub const AUTO_E: usize = 0x92e;
pub const SAVE_TRACK: usize = 0x92f;
pub const SAVE_PROFILE: usize = 0x930;
pub const ANALYZE: usize = 0x931;
pub const PREVIEW: usize = 0x932;
pub const PREVIEW_STOP: usize = 0x933;
pub const SEEK_BACK: usize = 0x934;
pub const SEEK_FORWARD: usize = 0x935;
pub const BACK: usize = 27;

const FOCUS: &[usize] = &[
    ATTACH,
    REMOVE,
    ENABLED,
    VOLUME_DOWN,
    VOLUME_UP,
    OFFSET_DOWN,
    OFFSET_UP,
    NORMALIZE,
    ANALYZE,
    MODE,
    VOCAL,
    MONITOR,
    REFRESH,
    VOICE,
    AUTO_E,
    SAVE_TRACK,
    SAVE_PROFILE,
    PREVIEW,
    PREVIEW_STOP,
    SEEK_BACK,
    SEEK_FORWARD,
    BACK,
];

enum ResultItem {
    Attachment(Binding, Report),
    Analysis(Report),
    Outputs(Vec<(String, String)>),
}

struct Job {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<ResultItem, String>>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub struct Panel {
    pub title: String,
    pub profile: Profile,
    pub binding: Option<Binding>,
    pub report: Option<Report>,
    pub status: String,
    pub error: bool,
    pub focus: usize,
    song: SongIdentity,
    profiles: Profiles,
    bindings: Bindings,
    saved_profile: Option<Profile>,
    saved_binding: Option<Binding>,
    outputs: Vec<(String, String)>,
    job: Option<Job>,
    preview: Option<preview::Job>,
    pub preview_status: Option<pianino_output::Status>,
}

impl Panel {
    pub(super) fn open(
        link: Option<(crate::library::Id, [u8; 32])>,
        title: String,
        ci: bool,
    ) -> Result<Self, &'static str> {
        let (id, digest) =
            link.ok_or("Откройте композицию из «Моя музыка», чтобы связать её с вокалом.")?;
        let root = music::directory(ci)
            .ok_or("Папка музыки недоступна.")?
            .join("P09");
        let song = SongIdentity { id, digest };
        let profiles = Profiles::new(&root);
        let bindings = Bindings::new(&root);
        let saved_profile = profiles.load()?;
        let saved_binding = bindings.load(song)?;
        Ok(Self {
            title,
            profile: saved_profile.clone().unwrap_or_default(),
            binding: saved_binding.clone(),
            report: None,
            status: "Выберите дорожку и сохраните настройки. Игровой запуск ещё не подключён."
                .into(),
            error: false,
            focus: ATTACH,
            song,
            profiles,
            bindings,
            saved_profile,
            saved_binding,
            outputs: Vec::new(),
            job: None,
            preview: None,
            preview_status: None,
        })
    }

    pub fn busy(&self) -> bool {
        self.job.is_some() || self.preview.is_some()
    }

    pub fn preview_active(&self) -> bool {
        self.preview.is_some()
    }

    pub fn preview_paused(&self) -> bool {
        self.preview.as_ref().is_some_and(preview::Job::paused)
    }

    pub(super) fn interrupt_preview(&self) {
        if let Some(job) = &self.preview {
            job.stop();
        }
    }

    pub fn track_changed(&self) -> bool {
        self.binding != self.saved_binding
    }

    pub fn profile_changed(&self) -> bool {
        self.saved_profile.as_ref() != Some(&self.profile)
    }

    pub fn endpoint_label(&self, id: Option<&str>, monitor: bool) -> String {
        let Some(id) = id else {
            return if monitor {
                "Выключен"
            } else {
                "Не выбран"
            }
            .into();
        };
        self.outputs.iter().find(|(key, _)| key == id).map_or_else(
            || "Сохранённый выход · обновите список".into(),
            |(_, label)| label.clone(),
        )
    }

    fn notice(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
    }

    fn worker(
        &mut self,
        task: impl FnOnce(&AtomicBool) -> Result<ResultItem, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.busy() {
            return Err("Дождитесь проверки или нажмите Esc.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("p09-settings".into())
            .spawn(move || task(&cancelled))
            .map_err(|_| "Не удалось запустить проверку P09.")?;
        self.job = Some(Job {
            stop,
            thread: Some(thread),
        });
        self.notice("Проверяем…", false);
        Ok(())
    }

    pub(super) fn poll(&mut self) -> bool {
        if let Some(job) = &self.preview {
            let status = job.status();
            let changed = status != self.preview_status;
            self.preview_status = status;
            if job.finished() {
                let job = self.preview.take().expect("finished preview");
                let stopped = job.stopping();
                match job.finish() {
                    Ok(()) => self.notice(
                        if stopped {
                            "Предпрослушивание остановлено."
                        } else {
                            "Предпрослушивание завершено."
                        },
                        false,
                    ),
                    Err(error) => self.notice(error, true),
                }
                return true;
            }
            return changed;
        }
        if !self
            .job
            .as_ref()
            .is_some_and(|job| job.thread.as_ref().is_some_and(JoinHandle::is_finished))
        {
            return false;
        }
        let job = self.job.take().expect("finished worker");
        self.finish(job);
        true
    }

    fn finish(&mut self, mut job: Job) {
        // Only called for a completed worker. No wait on file hashing.
        let thread = job.thread.take().expect("completed worker");
        match thread
            .join()
            .unwrap_or_else(|_| Err("Проверка прервалась.".into()))
        {
            Ok(ResultItem::Attachment(binding, report)) => {
                self.binding = Some(binding);
                self.report = Some(report);
                self.preview_status = None;
                self.notice("Дорожка декодирована. Сохраните привязку.", false);
            }
            Ok(ResultItem::Analysis(report)) => {
                self.report = Some(report);
                self.notice("Звуковая волна и длительность рассчитаны по PCM.", false);
            }
            Ok(ResultItem::Outputs(outputs)) => {
                self.outputs = outputs;
                self.notice(
                    "Список обновлён. Выберите отдельный кабель и монитор.",
                    false,
                );
            }
            Err(error) => self.notice(error, true),
        }
    }

    fn cycle_output(&mut self, monitor: bool) -> Result<(), String> {
        if self.outputs.is_empty() {
            return Err("Обновите список аудиоустройств.".into());
        }
        let current = if monitor {
            &self.profile.monitor
        } else {
            &self.profile.vocal
        };
        let other = if monitor {
            &self.profile.vocal
        } else {
            &self.profile.monitor
        };
        let mut choices = vec![None];
        choices.extend(
            self.outputs
                .iter()
                .filter(|(id, _)| other.as_ref() != Some(id))
                .map(|(id, _)| Some(id.clone())),
        );
        let index = choices.iter().position(|id| id == current);
        let start = index.map_or(0, |i| (i + 1) % choices.len());
        for i in 0..choices.len() {
            let next = choices[(start + i) % choices.len()].clone();
            if &next == current {
                continue;
            }
            let mut draft = self.profile.clone();
            if monitor {
                draft.monitor = next;
            } else {
                draft.vocal = next;
            }
            if draft.validate(&[]).is_ok() {
                self.profile = draft;
                return Ok(());
            }
        }
        Err("Нет другого допустимого аудиовыхода.".into())
    }

    fn cycle_voice(&mut self) -> Result<(), String> {
        let keys = [
            0x38, 0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0xe047, 0xe049,
            0xe04f, 0xe051, 0xe052,
        ];
        let start = keys
            .iter()
            .position(|&k| k == self.profile.config.voice.physical().0)
            .unwrap_or(0);
        for i in 1..=keys.len() {
            if self
                .profile
                .set_voice(PhysicalKey(keys[(start + i) % keys.len()]), &[])
                .is_ok()
            {
                return Ok(());
            }
        }
        Err("Нет свободной голосовой клавиши.".into())
    }

    fn settings(&mut self) -> Result<&mut Settings, String> {
        self.binding
            .as_mut()
            .map(|b| &mut b.settings)
            .ok_or_else(|| "Сначала выберите вокальную дорожку.".into())
    }

    fn action(&mut self, hwnd: Handle, ci: bool, command: usize) -> Result<(), String> {
        match command {
            PREVIEW => {
                let binding = self.binding.clone().ok_or("Сначала выберите дорожку.")?;
                let route = self.profile.route()?;
                let job = preview::Job::start(binding, route)?;
                self.preview_status = None;
                self.preview = Some(job);
                self.notice("Локальное прослушивание · только выбранный монитор.", false);
            }
            ATTACH => {
                let Some(path) = document::pick_vocal(hwnd, ci)? else {
                    return Ok(());
                };
                let song = self.song;
                let settings = self
                    .binding
                    .as_ref()
                    .map_or_else(Settings::default, |b| b.settings);
                self.worker(move |stop| {
                    let binding = Binding::attach(song, path, settings, stop)?;
                    let reader = PreparedVocal::open(binding.clone(), stop)?;
                    Ok(ResultItem::Attachment(binding, reader.report().clone()))
                })?;
            }
            ANALYZE => {
                let binding = self.binding.clone().ok_or("Сначала выберите дорожку.")?;
                self.worker(move |stop| {
                    let reader = PreparedVocal::open(binding, stop)?;
                    Ok(ResultItem::Analysis(reader.report().clone()))
                })?;
            }
            REMOVE => {
                self.binding = None;
                self.report = None;
                self.preview_status = None;
            }
            ENABLED => {
                let settings = self.settings()?;
                settings.enabled = !settings.enabled;
            }
            VOLUME_DOWN | VOLUME_UP => {
                let settings = self.settings()?;
                settings.volume = if command == VOLUME_DOWN {
                    settings.volume.saturating_sub(5)
                } else {
                    settings.volume.saturating_add(5).min(100)
                };
            }
            OFFSET_DOWN | OFFSET_UP => {
                let settings = self.settings()?;
                settings.offset_ms = settings
                    .offset_ms
                    .saturating_add(if command == OFFSET_DOWN { -100 } else { 100 });
            }
            NORMALIZE => {
                let settings = self.settings()?;
                settings.normalize = !settings.normalize;
            }
            MODE => self.profile.mode = self.profile.mode.next(),
            VOCAL => self.cycle_output(false)?,
            MONITOR => self.cycle_output(true)?,
            REFRESH => self.worker(|_| {
                pianino_output::wasapi::Wasapi::active_endpoints().map(ResultItem::Outputs)
            })?,
            VOICE => self.cycle_voice()?,
            AUTO_E => {
                self.profile.config.automatic_interaction =
                    !self.profile.config.automatic_interaction
            }
            SAVE_TRACK => {
                match (&self.binding, &self.saved_binding) {
                    (Some(next), old) => self.bindings.save(next, old.as_ref())?,
                    (None, Some(old)) => self.bindings.remove(old)?,
                    (None, None) => {}
                }
                self.saved_binding.clone_from(&self.binding);
                self.notice("Привязка сохранена. Исходные файлы не изменены.", false);
            }
            SAVE_PROFILE => {
                self.profiles
                    .save(&self.profile, self.saved_profile.as_ref())?;
                self.saved_profile = Some(self.profile.clone());
                self.notice(
                    "Профиль сохранён. Назначения обычного режима не изменены.",
                    false,
                );
            }
            _ => return Ok(()),
        }
        Ok(())
    }

    /// True closes only this view. Escape discards unsaved draft changes.
    pub(super) fn command(&mut self, hwnd: Handle, ci: bool, mut command: usize) -> bool {
        if command == 9 {
            let i = FOCUS.iter().position(|&k| k == self.focus).unwrap_or(0);
            self.focus = FOCUS[(i + 1) % FOCUS.len()];
            return false;
        }
        if command == 13 {
            command = self.focus;
        }
        if let Some(job) = &self.preview {
            match command {
                BACK | PREVIEW_STOP => {
                    job.stop();
                    self.notice("Останавливаем локальное прослушивание…", false);
                }
                PREVIEW => job.toggle_pause(),
                SEEK_BACK => job.seek_by(-5 * i64::from(pianino_preview::RATE)),
                SEEK_FORWARD => job.seek_by(5 * i64::from(pianino_preview::RATE)),
                _ => {}
            }
            if FOCUS.contains(&command) {
                self.focus = command;
            }
            return false;
        }
        if command == BACK {
            return true;
        }
        if !FOCUS.contains(&command) {
            return false;
        }
        self.focus = command;
        if self.busy() {
            self.notice("Проверка ещё выполняется. Esc отменяет черновик.", false);
            return false;
        }
        self.error = false;
        if let Err(error) = self.action(hwnd, ci, command) {
            self.notice(error, true);
        }
        false
    }
}
