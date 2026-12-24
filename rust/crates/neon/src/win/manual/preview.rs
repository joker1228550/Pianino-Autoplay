//! Owned, cancellable preparation of the current local arrangement.
//! No game draft, MIDI target, endpoint open or keyboard injection.
use super::*;
use pianino_neon::queue_work::{Lane, Task};
use std::sync::{Arc, atomic::Ordering};

const TIMER: usize = 0x4d505245;

struct Prepared {
    guide: Guide,
    song: pianino_midi::Song,
    chart: Chart,
    duration: u64,
}

type Work = Result<Prepared, &'static str>;

struct Pending {
    project: pianino_midi::Project,
    mapping: keys::Mapping,
    tone: pianino_preview::Tone,
    selection: pianino_preview::BankSelection,
    position: (Phase, u64),
    title: String,
    link: Option<(crate::library::Id, [u8; 32])>,
    task: Option<Task<Work>>,
}

pub(crate) struct PreviewPreparation {
    lane: Lane<Work>,
    pending: Option<Pending>,
}

impl Default for PreviewPreparation {
    fn default() -> Self {
        Self {
            lane: Lane::new("workspace-manual-preview"),
            pending: None,
        }
    }
}

impl PreviewPreparation {
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(in crate::win) fn cancel(&mut self, hwnd: Handle) {
        if self.pending.take().is_some() {
            unsafe { KillTimer(hwnd, TIMER) };
        }
    }
}

pub(in crate::win) fn prepare_preview(hwnd: Handle, app: &mut App) -> Result<(), String> {
    if !workspace::manual_preview_available(app) {
        return Err("Остановите текущий сеанс и выберите локальное звучание.".into());
    }
    let project = app.book.project.clone();
    let source = project.clone();
    let bank = Arc::clone(&app.bank);
    let mapping = app.keyboard;
    let tone = app.sound.applied;
    let selection = app.player.bank_selection();
    if unsafe { SetTimer(hwnd, TIMER, 35, 0) } == 0 {
        return Err("Не удалось запустить подготовку ручного режима.".into());
    }
    let task = app.manual_prepare.lane.submit(move |cancel| {
        let check = || {
            if cancel.load(Ordering::Acquire) {
                Err("Подготовка отменена.")
            } else {
                Ok(())
            }
        };
        check()?;
        let song = game::piano(source.song()).into_owned();
        let guide = Guide::new_cancellable(&song, mapping, check)?;
        let duration =
            Preview::prepare_selected_bank(&song, &bank, 100, None, None, tone, selection)
                .map_err(|_| "Невозможно подготовить локальную партию")?
                .status()
                .duration;
        check()?;
        let chart = Chart::new(&song);
        check()?;
        Ok(Prepared {
            guide,
            song,
            chart,
            duration,
        })
    });
    let task = match task {
        Ok(task) => task,
        Err(error) => {
            unsafe { KillTimer(hwnd, TIMER) };
            return Err(error);
        }
    };
    app.manual_prepare.pending = Some(Pending {
        project,
        mapping,
        tone,
        selection,
        position: app.player.read(),
        title: app.title.clone(),
        link: app.music_link,
        task: Some(task),
    });
    app.hud_error = Some("Готовим исходную партию. Звук не запущен.".into());
    invalidate(hwnd);
    Ok(())
}

pub(in crate::win) fn preview_route(hwnd: Handle, app: &mut App, msg: u32, wp: usize) -> bool {
    if msg != 0x113 || wp != TIMER {
        return false;
    }
    let Some(pending) = &mut app.manual_prepare.pending else {
        return true;
    };
    let Some(result) = Task::take(&mut pending.task) else {
        return true;
    };
    unsafe { KillTimer(hwnd, TIMER) };
    let pending = app
        .manual_prepare
        .pending
        .take()
        .expect("completed preview");
    if !workspace::manual_preview_available(app)
        || !app.book.project.shares_snapshot(&pending.project)
        || app.keyboard != pending.mapping
        || app.sound.applied != pending.tone
        || app.player.bank_selection() != pending.selection
        || app.player.read() != pending.position
        || app.title != pending.title
        || app.music_link != pending.link
    {
        app.hud_error = Some("Студия изменилась. Повторите выбор ручного режима.".into());
        invalidate(hwnd);
        return true;
    }
    let result = result
        .and_then(|prepared| prepared.map_err(str::to_owned))
        .and_then(|p| {
            let mut player = Player::new(p.song, Arc::clone(&app.bank), app.ci, p.duration, None)?;
            player.set_bank_selection(pending.selection)?;
            player.set_sound(pending.tone, 1., 0, p.duration);
            player.set_volume(app.player.volume());
            player.rehearse = app.player.rehearse;
            player.manual()?;
            Ok((p.guide, p.chart, p.duration, player))
        });
    match result {
        Ok((guide, chart, duration, player)) => {
            let overlay = Box::new(std::mem::take(&mut app.overlay));
            app.manual = Some(Visit {
                guide,
                player: std::mem::replace(&mut app.player, player),
                chart: std::mem::replace(&mut app.chart, chart),
                duration: std::mem::replace(&mut app.duration, duration),
                return_to: ReturnTo::Preview(overlay),
            });
            accessibility::product_focus();
            app.workspace_import = None;
            app.hud_error = None;
            app.cache = canvas::Cache::default();
            reset_view(hwnd, app);
        }
        Err(error) => {
            app.hud_error = Some(error);
            invalidate(hwnd);
        }
    }
    true
}
