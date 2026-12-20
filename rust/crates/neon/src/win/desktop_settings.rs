//! Explicit persistence on the existing HUD and sound surfaces. The ordinary
//! profile follows LOCALAPPDATA selected by the native profile launcher.
use super::*;
use crate::desktop_settings::{Preview, Settings, Snapshot, Store};

const UNAVAILABLE: &str = "Папка настроек HUD и звука недоступна. Действующие значения сохранены.";

pub(super) struct State {
    store: Option<Store>,
    temporary: bool,
    pub initial: Settings,
    pub warning: Option<String>,
    hud_snapshot: Option<Snapshot>,
}
impl State {
    pub fn new(ci: bool) -> Self {
        let override_path = ci
            .then(|| std::env::var_os("PIANINO_DESKTOP_PROFILE"))
            .flatten();
        let temporary = ci && override_path.is_none();
        let path = if ci {
            override_path.map(PathBuf::from).filter(|p| p.is_absolute())
        } else {
            sc::location().map(|p| p.with_file_name("desktop-settings.v1"))
        };
        let store = path.map(Store::new);
        let loaded = if temporary {
            Ok(None)
        } else {
            store
                .as_ref()
                .ok_or(UNAVAILABLE)
                .and_then(Store::load)
                .map(Some)
        };
        let (initial, warning) = match loaded {
            Ok(snapshot) => (snapshot.map(|s| s.settings).unwrap_or_default(), None),
            Err(error) => (Settings::default(), Some(error.to_owned())),
        };
        Self {
            store,
            temporary,
            initial,
            warning,
            hud_snapshot: None,
        }
    }

    pub fn snapshot(&self) -> Result<Option<Snapshot>, String> {
        if self.temporary {
            return Ok(None);
        }
        self.store
            .as_ref()
            .ok_or(UNAVAILABLE)
            .and_then(Store::load)
            .map(Some)
            .map_err(str::to_owned)
    }

    pub fn save_preview(
        &self,
        next: Preview,
        expected: Option<&Snapshot>,
        legacy: Option<&crate::desktop_settings::legacy::Review>,
    ) -> Result<(), String> {
        if self.temporary {
            return legacy.map_or(Ok(()), |source| source.verify().map_err(str::to_owned));
        }
        let store = self.store.as_ref().ok_or(UNAVAILABLE)?;
        let expected = expected
            .ok_or("Снова откройте «Звучание», чтобы перечитать настройки перед сохранением.")?;
        match legacy {
            Some(source) => store.save_preview_review(next, expected, Some(source)),
            None => store.save_preview(next, expected),
        }
        .map(|_| ())
        .map_err(str::to_owned)
    }

    fn save_hud(&self, next: crate::desktop_settings::Hud) -> Result<(), String> {
        if self.temporary {
            return Ok(());
        }
        let store = self.store.as_ref().ok_or(UNAVAILABLE)?;
        let expected = self
            .hud_snapshot
            .as_ref()
            .ok_or("Снова откройте настройку HUD, чтобы перечитать профиль перед сохранением.")?;
        store
            .save_hud(next, expected)
            .map(|_| ())
            .map_err(str::to_owned)
    }
}

pub(super) fn hud_command(hwnd: Handle, app: &mut App, key: usize, repeat: bool) -> bool {
    if key == 0x50 && !repeat && !app.placement.editing() {
        app.desktop.hud_snapshot = None;
        match app.desktop.snapshot() {
            Ok(snapshot) => {
                let value = snapshot
                    .as_ref()
                    .map_or(app.placement.saved.stored(), |s| s.settings.hud);
                app.placement.draft(value);
                app.desktop.hud_snapshot = snapshot;
                app.hud_error = None;
            }
            Err(error) => {
                app.placement.key(key, false);
                app.hud_error = Some(error);
            }
        }
        return true;
    }
    if key == 13 && !repeat && app.placement.editing() {
        if let Err(error) = app.desktop.save_hud(app.placement.settings().stored()) {
            app.hud_error = Some(error);
            return true;
        }
        app.placement.key(key, false);
        app.desktop.hud_snapshot = None;
        app.hud_error = None;
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::SettingsSaved,
                "HUD",
                "Положение, масштаб, прозрачность и движение сохранены",
            ),
        );
        return true;
    }
    let was_editing = app.placement.editing();
    let result = app.placement.key(key, repeat);
    if !app.placement.editing() {
        app.desktop.hud_snapshot = None;
        if was_editing && key == 27 && !repeat {
            app.hud_error = None;
        }
    }
    result
}

pub(super) fn metric(app: &App, key: usize, part: isize) -> isize {
    let hud = app.placement.settings().stored();
    match key {
        710 => app.placement.editing() as isize,
        711 => app.placement.active as isize,
        712 => hud.x.into(),
        713 => hud.y.into(),
        714 => hud.zoom.into(),
        715 => hud.opacity.into(),
        716 => hud.still as isize,
        717 => app.player.volume().into(),
        718 => crate::runtime::selected_output().is_some() as isize,
        719 => app.hud_error.is_some() as isize,
        720 => app
            .sound
            .picker
            .as_ref()
            .map_or(app.sound.remember, |p| p.remember) as isize,
        721 => app.sound.error as isize,
        722 => app.sound.picker.as_ref().map_or(-1, |p| p.cursor as isize),
        723 => crate::runtime::selected_output().map_or(0, |id| {
            // Read-only digest words, never the private endpoint text.
            let digest = pianino_midi::project_file::sha256(id.as_bytes());
            usize::try_from(part)
                .ok()
                .filter(|p| *p < 8)
                .map_or(-1, |p| {
                    u32::from_le_bytes(digest[p * 4..p * 4 + 4].try_into().unwrap()) as isize
                })
        }),
        724 => {
            (crate::runtime::selected_route().profile
                == pianino_output::latency::BufferProfile::LowLatency) as isize
        }
        725 => {
            (app.sound
                .picker
                .as_ref()
                .map_or(app.sound.buffer_profile, |p| p.buffer_profile)
                == pianino_output::latency::BufferProfile::LowLatency) as isize
        }
        _ => -1,
    }
}
