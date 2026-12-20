//! First music-only import and reopening live in the existing transfer panel.
//! Owned background reads/writes can be stopped; an open child keeps its owner.
use super::*;
use crate::music_transfer::session::{Input, Preview, Receipt};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

#[derive(Default)]
pub(super) struct State {
    pub input: Input,
    plan: Option<Preview>,
    session: Option<(PathBuf, Receipt)>,
    pub job: Option<Job>,
    child: Arc<AtomicU32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Preview,
    Create,
    Inspect,
    Launch,
}
enum Outcome {
    Preview(Preview),
    Session(PathBuf, Receipt),
    Closed,
}
pub(super) struct Job {
    epoch: u64,
    phase: Phase,
    stop: Arc<AtomicBool>,
    task: Option<JoinHandle<Result<Outcome, String>>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub(super) fn invoke(
    exe: &Path,
    args: &[OsString],
    stop: &AtomicBool,
    writing: bool,
) -> Result<String, String> {
    recognition::command::run(
        exe,
        args,
        stop,
        Duration::from_secs(if writing { 1200 } else { 300 }),
        crate::music_transfer::session::LIMIT,
        256 * 1024,
    )
}

impl State {
    pub fn clear(&mut self) {
        self.plan = None;
        self.session = None;
        // A cancelled operation still drains before another starts.
    }
    fn cancellable(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.phase != Phase::Launch)
    }
}

impl Panel {
    pub fn music_mode(&self) -> bool {
        self.tab == 1 && self.music_only
    }
    pub fn music_legacy(&self) -> bool {
        self.music_state.input == Input::Legacy
    }
    pub(super) fn music_ready(&self) -> bool {
        self.music_state.plan.is_some()
    }
    pub(super) fn music_visible(&self, key: usize) -> bool {
        matches!(key, 0..=3 | 5 | 9..=11 | 13..=15 | 27 | 28) || key == 4 && self.music_legacy()
    }
    pub(super) fn music_enabled(&self, key: usize) -> bool {
        if self.busy() {
            return key == 9 && self.music_state.cancellable();
        }
        key != 10 || self.done || self.from.is_some() && self.to.is_some()
    }
    pub(super) fn music_chosen(&self, key: usize) -> bool {
        match key {
            1 | 15 => true,
            27 => self.music_legacy(),
            28 => !self.music_legacy(),
            _ => false,
        }
    }
    pub(super) fn music_id(&self, key: usize) -> Option<&'static str> {
        Some(match key {
            15 => "import.music",
            27 => "import.music.legacy",
            28 => "import.music.package",
            4 if self.music_mode() => "import.music.local",
            _ => return None,
        })
    }
    pub(super) fn music_title(&self, key: usize) -> Option<&'static str> {
        if key == 15 && self.tab == 1 {
            return Some("Моя музыка");
        }
        if !self.music_mode() {
            return None;
        }
        Some(match key {
            27 => "Старая библиотека",
            28 => "Готовый комплект",
            3 if self.music_legacy() => "Старая программа",
            3 => "Папка комплекта",
            4 => "LocalAppData",
            5 => "Куда сохранить",
            9 if self.ready() || self.music_state.cancellable() => "Отмена   Esc",
            10 | 11 if self.busy() => "Подождите…",
            10 if self.done => "Новая проверка",
            10 if self.ready() => "Создать копию",
            10 => "Проверить музыку",
            11 if self.music_state.session.is_some() => "Открыть копию",
            11 => "Открыть готовую…",
            _ => return None,
        })
    }

    fn music_pick(&mut self, hwnd: Handle, ci: bool, key: usize) -> Result<(), String> {
        let path = if ci {
            let name = match key {
                3 if self.music_legacy() => "PIANINO_MUSIC_LEGACY",
                3 => "PIANINO_MUSIC_SOURCE",
                4 => "PIANINO_MUSIC_LOCAL",
                _ => "PIANINO_MUSIC_DESTINATION",
            };
            std::env::var_os(name).map(PathBuf::from)
        } else {
            document::pick_folder(hwnd, false)?.pop()
        };
        if let Some(path) = path {
            self.reset();
            match key {
                3 => self.from = Some(path),
                4 => self.profile = Some(path),
                _ => self.to = Some(path),
            }
            self.note =
                "Проверим музыку и сохранённую корзину. Старые настройки не требуются.".into();
        }
        Ok(())
    }

    fn music_spawn(
        &mut self,
        hwnd: Handle,
        phase: Phase,
        task: impl FnOnce(Arc<AtomicBool>) -> Result<Outcome, String> + Send + 'static,
    ) -> Result<(), String> {
        // Reserve observation before starting a command capable of writing.
        if unsafe { SetTimer(hwnd, TIMER, 40, 0) } == 0 {
            return Err(BAD.into());
        }
        self.epoch = self.epoch.wrapping_add(1);
        let stop = Arc::new(AtomicBool::new(false));
        let work_stop = Arc::clone(&stop);
        let job = std::thread::Builder::new()
            .name("music-transfer".into())
            .spawn(move || task(work_stop));
        let task = match job {
            Ok(task) => task,
            Err(_) => {
                stop_timer(hwnd);
                return Err(BAD.into());
            }
        };
        self.music_state.job = Some(Job {
            epoch: self.epoch,
            phase,
            stop,
            task: Some(task),
        });
        self.failed = false;
        self.note = match phase {
            Phase::Preview => "Проверяем музыку, оригиналы и сохранённую корзину…",
            Phase::Create => "Создаём отдельную музыкальную копию и проверяем её…",
            Phase::Inspect => "Проверяем сохранённую копию и рабочую библиотеку…",
            Phase::Launch => "Копия открывается отдельно. Для возврата закройте её окно.",
        }
        .into();
        Ok(())
    }

    fn music_start(&mut self, hwnd: Handle) -> Result<(), String> {
        if self.done {
            self.reset();
            return Ok(());
        }
        let source = self.from.clone().ok_or("Выберите источник музыки.")?;
        let parent = self
            .to
            .clone()
            .ok_or("Выберите папку для отдельной копии.")?;
        let local = self
            .profile
            .clone()
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
            .ok_or(BAD)?;
        let input = self.music_state.input;
        let exe = recognition::companion()?;
        if let Some(preview) = self.music_state.plan.clone() {
            let hash = crate::music_transfer::hex(&preview.package);
            let target = parent.join(format!("PianinoMusic-{}", &hash[..12]));
            self.music_spawn(hwnd, Phase::Create, move |stop| {
                let args: Vec<OsString> = if input == Input::Legacy {
                    vec![
                        "--create-legacy-music-profile".into(),
                        source.into_os_string(),
                        local.into_os_string(),
                        hash.into(),
                        target.clone().into_os_string(),
                    ]
                } else {
                    vec![
                        "--create-music-profile".into(),
                        source.into_os_string(),
                        hash.into(),
                        target.clone().into_os_string(),
                    ]
                };
                let actual = Receipt::parse(&invoke(&exe, &args, &stop, true)?)?;
                let mut expected = preview;
                expected.published = true;
                if actual.input != input || actual.preview != expected {
                    return Err(BAD.into());
                }
                let checked = Receipt::parse(&invoke(
                    &exe,
                    &[
                        "--inspect-music-profile".into(),
                        target.clone().into_os_string(),
                    ],
                    &stop,
                    false,
                )?)?;
                if actual != checked {
                    return Err(BAD.into());
                }
                Ok(Outcome::Session(target, actual))
            })
        } else {
            self.music_spawn(hwnd, Phase::Preview, move |stop| {
                let args = if input == Input::Legacy {
                    vec![
                        "--preview-legacy-music".into(),
                        source.into_os_string(),
                        local.into_os_string(),
                    ]
                } else {
                    vec!["--preview-music-transfer".into(), source.into_os_string()]
                };
                let preview = Preview::parse(&invoke(&exe, &args, &stop, false)?)?;
                if preview.published {
                    return Err(BAD.into());
                }
                Ok(Outcome::Preview(preview))
            })
        }
    }

    fn music_open(&mut self, hwnd: Handle, ci: bool) -> Result<(), String> {
        let exe = recognition::companion()?;
        if let Some((path, receipt)) = self.music_state.session.clone() {
            let studio = std::env::current_exe().map_err(|_| BAD)?;
            let child = Arc::clone(&self.music_state.child);
            return self.music_spawn(hwnd, Phase::Launch, move |stop| {
                super::music_launch::launch(&exe, &studio, &path, &receipt, ci, &child, &stop)?;
                Ok(Outcome::Closed)
            });
        }
        let path = if ci {
            std::env::var_os("PIANINO_MUSIC_SAVED").map(PathBuf::from)
        } else {
            document::pick_folder(hwnd, false)?.pop()
        };
        let Some(path) = path else {
            return Ok(());
        };
        self.reset();
        self.music_spawn(hwnd, Phase::Inspect, move |stop| {
            let receipt = Receipt::parse(&invoke(
                &exe,
                &[
                    "--inspect-music-profile".into(),
                    path.clone().into_os_string(),
                ],
                &stop,
                false,
            )?)?;
            Ok(Outcome::Session(path, receipt))
        })
    }

    pub(super) fn cancel_music(&mut self) {
        if self.music_state.cancellable() {
            if let Some(job) = &self.music_state.job {
                job.stop.store(true, Ordering::Release);
            }
            self.reset();
            self.note = "Останавливаем операцию. Дождитесь завершения фонового модуля.".into();
        }
    }
}

pub(super) fn activate(hwnd: Handle, app: &mut App, key: usize) -> bool {
    let Some(p) = app.import.as_mut() else {
        return false;
    };
    if p.tab == 1 && key == 15 {
        p.reset();
        p.music_only = true;
        p.current_stock = false;
        p.from = None;
        p.profile = None;
        p.focus = 3;
        p.note = "Выберите старую библиотеку или готовый музыкальный комплект.".into();
        return true;
    }
    if !p.music_mode() {
        return false;
    }
    let result = match key {
        27 | 28 => {
            p.reset();
            p.music_state.input = if key == 27 {
                Input::Legacy
            } else {
                Input::Package
            };
            p.from = None;
            p.profile = None;
            p.focus = 3;
            p.note = "Проверим музыку и корзину. Старые настройки не переносятся.".into();
            Ok(())
        }
        3..=5 => p.music_pick(hwnd, app.ci, key),
        9 if p.busy() => {
            p.cancel_music();
            Ok(())
        }
        10 => p.music_start(hwnd),
        11 => p.music_open(hwnd, app.ci),
        _ => return false,
    };
    if let Err(reason) = result {
        p.error(reason);
    }
    true
}

pub(super) fn poll(hwnd: Handle, app: &mut App) {
    let Some(p) = app.import.as_mut() else {
        return;
    };
    if !p
        .music_state
        .job
        .as_ref()
        .is_some_and(|job| job.task.as_ref().is_some_and(JoinHandle::is_finished))
    {
        return;
    }
    stop_timer(hwnd);
    let mut job = p.music_state.job.take().unwrap();
    let epoch = job.epoch;
    let phase = job.phase;
    // Preserve the stop guard until the bounded operation has actually exited.
    let outcome = job
        .task
        .take()
        .unwrap()
        .join()
        .unwrap_or_else(|_| Err(BAD.into()));
    drop(job);
    if epoch != p.epoch {
        p.note = if phase == Phase::Create {
            "Создание остановлено. Папка могла сохраниться; проверьте её через «Открыть готовую…» или выберите другое место для новой попытки."
        } else {
            "Проверка отменена. Музыкальные данные не изменены."
        }.into();
        p.epoch = p.epoch.wrapping_add(1);
        invalidate(hwnd);
        return;
    }
    p.epoch = p.epoch.wrapping_add(1);
    match outcome {
        Ok(Outcome::Preview(preview)) => {
            p.detail = format!("Активных: {} · в корзине: {} · нет автокартинок: {}", preview.active, preview.trash, preview.missing_automatic);
            p.note = "Музыка проверена. Создать отдельную копию в выбранной папке?".into();
            p.music_state.plan = Some(preview);
        }
        Ok(Outcome::Session(path, receipt)) => {
            p.detail = format!("Активных: {} · в корзине: {} · настройки не переносились", receipt.preview.active, receipt.preview.trash);
            p.note = "Копия проверена. Нажмите «Открыть копию», когда будете готовы.".into();
            p.music_state.plan = None;
            p.music_state.session = Some((path, receipt));
            p.done = true;
        }
        Ok(Outcome::Closed) => p.note = "Окно музыкальной копии закрыто. Исходная Studio остаётся открытой.".into(),
        Err(reason) => p.error(if phase == Phase::Create {
            format!("{reason} Готовность копии не подтверждена. Проверьте папку через «Открыть готовую…»; для новой попытки выберите другое место.")
        } else { reason }),
    }
    invalidate(hwnd);
}

pub(super) fn metric(app: &App, id: usize) -> isize {
    let Some(p) = app.import.as_ref() else {
        return -1;
    };
    match id {
        892 => p.music_mode() as isize,
        893 => p.music_ready() as isize,
        894 => p.music_state.session.is_some() as isize,
        895 => p.music_state.child.load(Ordering::Acquire) as isize,
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn music_modes_are_separate_from_settings_and_reset_revokes_approval() {
        let mut panel = Panel {
            tab: 1,
            music_only: true,
            ..Default::default()
        };
        assert!(panel.visible(3) && panel.visible(4) && panel.visible(11));
        assert!(!panel.visible(6) && !panel.visible(7) && !panel.visible(8));
        assert!(!panel.enabled(10));
        panel.from = Some(PathBuf::from("source"));
        panel.to = Some(PathBuf::from("target"));
        assert!(panel.enabled(10));
        panel.music_state.plan = Some(Preview {
            package: [1; 32],
            active: 1,
            trash: 0,
            missing_automatic: 1,
            files: 3,
            published: false,
        });
        let epoch = panel.accessibility_revision();
        assert!(panel.ready());
        panel.reset();
        panel.music_state.input = Input::Package;
        assert!(!panel.ready() && !panel.visible(4));
        assert_ne!(epoch, panel.accessibility_revision());
        assert_eq!(panel.id(15), "import.music");
        assert_eq!(panel.id(27), "import.music.legacy");
        assert_eq!(panel.id(28), "import.music.package");
        assert!(panel.chosen(15) && panel.chosen(28) && !panel.chosen(13));
    }

    #[test]
    fn music_cancel_revokes_approval_requests_process_stop_and_retains_completion_owner() {
        for phase in [Phase::Preview, Phase::Create, Phase::Inspect, Phase::Launch] {
            let mut panel = Panel {
                tab: 1,
                music_only: true,
                ..Default::default()
            };
            let stop = Arc::new(AtomicBool::new(false));
            panel.music_state.job = Some(Job {
                epoch: panel.epoch,
                phase,
                stop: Arc::clone(&stop),
                task: Some(std::thread::spawn(|| Ok(Outcome::Closed))),
            });
            let epoch = panel.epoch;
            assert_eq!(panel.enabled(9), phase != Phase::Launch);
            panel.cancel_music();
            assert!(panel.busy());
            assert!(!panel.enabled(10) && !panel.enabled(11));
            assert_eq!(stop.load(Ordering::Acquire), phase != Phase::Launch);
            assert_eq!(epoch != panel.epoch, phase != Phase::Launch);
            let mut job = panel.music_state.job.take().unwrap();
            job.task.take().unwrap().join().unwrap().unwrap();
            drop(job);
            assert!(stop.load(Ordering::Acquire));
        }
    }
}
