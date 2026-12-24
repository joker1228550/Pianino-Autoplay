//! Read-only saved P09 configuration, never a game or audio admission.
//! Refresh on returning to Studio or changing the exact library edition.
use super::*;
use pianino_neon::{
    acapella::{
        binding::SongIdentity,
        configuration::{NO_LINK, SavedVocal},
        profile::{Mode, key_label},
    },
    queue_work::{Lane, Task},
};

const TIMER: usize = 0x57524459;

#[derive(Clone, PartialEq, Eq)]
struct Pin {
    root: Option<PathBuf>,
    song: Option<SongIdentity>,
}

#[derive(Debug, PartialEq, Eq)]
struct Summary {
    mode: Option<Mode>,
    saved_profile: bool,
    mic: Option<String>,
    output: Option<bool>,
    vocal: &'static str,
    filename: Option<String>,
    issue: Option<&'static str>,
}

impl Summary {
    fn unavailable() -> Self {
        Self {
            mode: None,
            saved_profile: false,
            mic: None,
            output: None,
            vocal: "Недоступно",
            filename: None,
            issue: Some("Не удалось прочитать сохранённую конфигурацию."),
        }
    }

    fn from_records(records: SavedVocal) -> Self {
        let saved_profile = records.profile.is_some();
        let profile = records.profile.unwrap_or_default();
        let valid = records.access.profile_available();
        let (vocal, filename) = match (records.access.binding_issue, records.binding) {
            (Some(NO_LINK), _) => ("Вне библиотеки", None),
            (Some(_), _) => ("Ошибка привязки", None),
            (None, None) => ("Не добавлена", None),
            (None, Some(binding)) => (
                if binding.needs_relink() {
                    "Нужен путь"
                } else if binding.settings.enabled {
                    "Включена"
                } else {
                    "Выключена"
                },
                binding
                    .path()
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned()),
            ),
        };
        Self {
            mode: valid.then_some(profile.mode),
            saved_profile,
            mic: valid.then(|| key_label(profile.config.voice.physical())),
            output: valid.then_some(profile.vocal.is_some()),
            vocal,
            filename,
            issue: records.access.vocal_issue(),
        }
    }

    fn output_label(&self) -> &'static str {
        match self.output {
            Some(true) => "Выход задан",
            Some(false) => "Выход не задан",
            None => "Выход неизвестен",
        }
    }

    fn mode_label(&self, automatic: bool) -> &'static str {
        match self.mode {
            None => "Неизвестен",
            Some(mode) if (mode == Mode::Automatic) != automatic => "Выбрать",
            Some(Mode::Chords) if !automatic && self.saved_profile => "По аккордам",
            Some(_) if !automatic && self.saved_profile => "Непрерывно",
            Some(_) if self.saved_profile => "Сохранён",
            Some(_) => "По умолчанию",
        }
    }

    fn chords_label(&self) -> &'static str {
        match self.mode {
            None => "Неизвестен",
            Some(Mode::Chords) if self.saved_profile => "Сохранён",
            Some(Mode::Chords) => "По умолчанию",
            Some(_) => "Выбрать",
        }
    }

    fn description(&self) -> String {
        let mode = self.mode.map_or("неизвестен", Mode::label);
        let mic = self.mic.as_deref().unwrap_or("неизвестен");
        let mut text = format!(
            "Профиль {}: {}. Микрофон: {}. {}. Акапелла: {}",
            if self.mode.is_none() {
                "недоступен"
            } else if self.saved_profile {
                "сохранён"
            } else {
                "по умолчанию"
            },
            mode,
            mic,
            self.output_label(),
            self.vocal,
        );
        if let Some(name) = &self.filename {
            text.push_str(" — ");
            text.push_str(name);
        }
        text.push_str(". Файл и устройства не проверены.");
        if let Some(issue) = self.issue {
            text.push(' ');
            text.push_str(issue);
        }
        text
    }
}

pub(crate) struct State {
    pin: Option<Pin>,
    result: Option<Summary>,
    lane: Lane<Summary>,
    active: Option<Task<Summary>>,
    armed: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            pin: None,
            result: None,
            lane: Lane::new("studio-p09-readiness"),
            active: None,
            armed: false,
        }
    }
}

impl State {
    fn disarm(&mut self, hwnd: Handle) {
        if self.armed {
            // SAFETY: this owner has a unique completion timer.
            unsafe { KillTimer(hwnd, TIMER) };
            self.armed = false;
        }
    }

    fn reset(&mut self, hwnd: Handle) {
        self.active = None;
        self.result = None;
        self.disarm(hwnd);
    }
}

pub(in crate::win) fn sync(hwnd: Handle, app: &mut App) -> bool {
    if !enabled(hwnd) {
        return false;
    }
    let pin = (music::quick::visible(app) && !app.loading.active()).then(|| Pin {
        root: music::directory(app.ci).map(|root| root.join("P09")),
        song: app
            .music_link
            .map(|(id, digest)| SongIdentity { id, digest }),
    });
    let idle = !app.state.busy() && !app.player.read().0.busy() && app.audition.is_none();
    let state = &mut app.workspace_readiness;
    let mut changed = false;
    if state.pin != pin {
        state.reset(hwnd);
        state.pin = pin;
        changed = true;
    }
    if !idle && state.active.is_some() {
        state.active = None;
        state.disarm(hwnd);
    }
    if let Some(result) = Task::take(&mut state.active) {
        state.disarm(hwnd);
        state.result = Some(result.unwrap_or_else(|_| Summary::unavailable()));
        changed = true;
    }
    if idle
        && state.active.is_none()
        && state.result.is_none()
        && let Some(pin) = state.pin.clone()
    {
        // SAFETY: no callback or external pointer; only our timer is disarmed.
        state.armed = unsafe { SetTimer(hwnd, TIMER, 50, 0) } != 0;
        if state.armed
            && let Ok(task) = state.lane.submit(move |_| {
                pin.root
                    .as_deref()
                    .map_or_else(Summary::unavailable, |root| {
                        Summary::from_records(SavedVocal::load(root, pin.song))
                    })
            })
        {
            state.active = Some(task);
        } else {
            state.disarm(hwnd);
            state.result = Some(Summary::unavailable());
            changed = true;
        }
    }
    if changed {
        invalidate(hwnd);
    }
    changed
}

pub(crate) fn secondary(app: &App, action: StudioAction) -> Option<&str> {
    let summary = app.workspace_readiness.result.as_ref();
    Some(match action {
        StudioAction::Window => app.workspace_target.label().unwrap_or("Не выбрано"),
        StudioAction::Assist => "Локально",
        StudioAction::Automatic => summary.map_or("Чтение…", |s| s.mode_label(true)),
        StudioAction::Manual => summary.map_or("Чтение…", |s| s.mode_label(false)),
        StudioAction::Chords => summary.map_or("Чтение…", Summary::chords_label),
        StudioAction::Vocal => summary.map_or("Чтение…", |s| s.vocal),
        StudioAction::Register => "Для вокала",
        StudioAction::VocalFile => summary.map_or("Чтение…", |s| {
            s.filename.as_deref().unwrap_or(s.vocal)
        }),
        StudioAction::Output => summary.map_or("Чтение…", Summary::output_label),
        StudioAction::Voice => summary.map_or("Чтение…", |s| {
            s.mic.as_deref().unwrap_or("Неизвестно")
        }),
        StudioAction::CableTest => "По запросу",
        StudioAction::GamePlay => {
            if app.workspace_target.label().is_some() {
                "Окно выбрано"
            } else {
                "Не выбрано"
            }
        }
        _ => return None,
    })
}

pub(crate) fn help(app: &App, action: StudioAction) -> String {
    if action == StudioAction::Register && !music::quick::registration_available(app) {
        return "Сохраните правки в проекте .pianino или откройте неизменённый MIDI; библиотека должна быть доступна.".into();
    }
    if action == StudioAction::VocalFile && app.music_link.is_none() {
        return "Сначала добавьте и откройте композицию из библиотеки. MIDI без вокала доступно отдельно.".into();
    }
    if matches!(
        action,
        StudioAction::Automatic
            | StudioAction::Manual
            | StudioAction::Chords
            | StudioAction::Window
            | StudioAction::Vocal
            | StudioAction::VocalFile
            | StudioAction::Output
            | StudioAction::Voice
            | StudioAction::CableTest
            | StudioAction::GamePlay
    ) {
        let summary = app.workspace_readiness.result.as_ref().map_or_else(
            || "Чтение сохранённой конфигурации.".into(),
            Summary::description,
        );
        let target = app.workspace_target.label().map_or_else(
            || "Окно игры не выбрано.".to_owned(),
            |label| format!("Выбранное окно: {label}. Перед запуском проверяется заново."),
        );
        format!("{}. {} {}", action.help(), summary, target)
    } else {
        action.help().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pianino_neon::acapella::{configuration::Access, profile::Profile};

    #[test]
    fn summary_does_not_admit_unlinked_or_damaged_records() {
        let plain = Summary::from_records(SavedVocal {
            song: None,
            profile: None,
            binding: None,
            access: Access {
                profile_issue: None,
                binding_issue: Some(NO_LINK),
            },
        });
        assert_eq!(plain.mode_label(true), "По умолчанию");
        assert_eq!(plain.vocal, "Вне библиотеки");
        assert_eq!(plain.output_label(), "Выход не задан");
        assert!(plain.description().contains("не проверены"));

        let damaged = Summary::from_records(SavedVocal {
            song: Some(SongIdentity {
                id: 1,
                digest: [1; 32],
            }),
            profile: None,
            binding: None,
            access: Access {
                profile_issue: Some("Повреждён профиль"),
                binding_issue: Some("Повреждена привязка"),
            },
        });
        assert_eq!(damaged.mode, None);
        assert_eq!(damaged.mic, None);
        assert_eq!(damaged.output_label(), "Выход неизвестен");
        assert_eq!(damaged.vocal, "Ошибка привязки");

        let saved = Summary::from_records(SavedVocal {
            song: Some(SongIdentity {
                id: 1,
                digest: [1; 32],
            }),
            profile: Some(Profile {
                mode: Mode::Chords,
                vocal: Some("endpoint-id".into()),
                ..Profile::default()
            }),
            binding: None,
            access: Access::default(),
        });
        assert_eq!(saved.mode_label(false), "По аккордам");
        assert_eq!(saved.chords_label(), "Сохранён");
        assert_eq!(plain.chords_label(), "Выбрать");
        assert_eq!(damaged.chords_label(), "Неизвестен");
        assert_eq!(saved.vocal, "Не добавлена");
        assert_eq!(saved.output_label(), "Выход задан");
        assert!(!saved.description().contains("endpoint-id"));
    }
}
