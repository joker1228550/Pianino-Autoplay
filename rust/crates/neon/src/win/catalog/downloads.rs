//! One application-owned queue outlives the browsing panel. The UI sends
//! captured commands and reads immutable snapshots; it never reopens its store.
use super::*;
use crate::catalog_download::{
    Command, Config, Runner, Stage, View,
    selection::{Position, same_order},
};
use crate::library::Id;
use std::sync::atomic::AtomicU64;

#[cfg(test)]
mod tests;

pub(super) const TIMER: usize = 42;
static NEXT_ENQUEUE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
pub struct Draft {
    pub item: domain::Item,
    pub destination: Option<Id>,
    pub request: Option<u64>,
}

/// A queued command is not yet a saved job. Only its matching durable outcome
/// can dismiss the captured form; unrelated revisions cannot acknowledge it.
pub(super) fn accept_draft_result(panel: &mut Panel, view: &View) -> bool {
    let Some(request) = panel.queue_draft.as_ref().and_then(|draft| draft.request) else {
        return false;
    };
    let Some(outcome) = view
        .last_enqueue
        .as_ref()
        .filter(|outcome| outcome.request == request)
    else {
        return false;
    };
    if outcome.accepted {
        panel.queue_draft = None;
        panel.material.open = false;
        panel.change_tab(3);
        panel.focus = Hit::QueueStart;
    } else {
        panel.queue_draft.as_mut().unwrap().request = None;
        panel.focus = Hit::QueueConfirm;
    }
    panel.message(outcome.message.clone(), !outcome.accepted);
    true
}

impl Draft {
    pub fn destination_name<'a>(&self, view: &'a View) -> Option<&'a str> {
        match self.destination {
            None => Some("Вся музыка"),
            Some(id) => view
                .collections
                .iter()
                .find(|(current, _)| *current == id)
                .map(|(_, name)| name.as_str()),
        }
    }
}

pub(super) fn attach(hwnd: Handle, app: &mut App) {
    if app.catalog_download.is_none() {
        let directory = app
            .catalog
            .as_ref()
            .and_then(|panel| panel.root.as_ref())
            .map(|root| root.join("Catalog"));
        if let Some(queue_directory) = directory {
            let config = Config {
                queue_directory,
                music_directory: music::directory(app.ci),
                ci: app.ci,
            };
            match Runner::spawn(config) {
                Ok(runner) => app.catalog_download = Some(runner),
                Err(message) => {
                    if let Some(panel) = &mut app.catalog {
                        panel.downloads = Arc::new(View {
                            message,
                            error: true,
                            ..View::default()
                        });
                    }
                }
            }
        }
    }
    synchronize(hwnd, app);
    arm(hwnd, app);
}

fn blocked(app: &App) -> bool {
    app.player.read().0.busy()
        || app
            .audition
            .as_ref()
            .is_some_and(|(_, p)| p.read().0.busy())
        || app.catalog.as_ref().is_some_and(|panel| {
            panel.material.loading()
                || panel.material.writing()
                || panel
                    .material
                    .listening
                    .as_ref()
                    .is_some_and(|p| p.player.read().0.busy())
        })
}

fn accept_view(panel: &mut Panel, view: &Arc<View>) -> bool {
    let changed = panel.downloads.revision != view.revision
        || panel.downloads.commands_pending != view.commands_pending;
    // The list may shrink while the user browses another row, a material
    // card, or an enqueue form. Capture identities before replacing it.
    let position = (changed && panel.tab == 3 && !same_order(&panel.downloads.jobs, &view.jobs))
        .then(|| {
            Position {
                row: panel.row,
                top: panel.top,
                focused: match panel.focus {
                    Hit::Row(at) => Some(at),
                    _ => None,
                },
            }
            .reconcile(&panel.downloads.jobs, &view.jobs)
        });
    panel.downloads = view.clone();
    let acknowledged = accept_draft_result(panel, view);
    // A real enqueue transition from another tab has no captured queue
    // position. On tab 3, both accepted and rejected forms retain its jobs;
    // the acknowledgement still owns its explicit button focus and notice.
    if let Some(position) = position {
        panel.row = position.row;
        panel.top = position.top;
        if matches!(panel.focus, Hit::Row(_)) {
            panel.focus = position.focused.map_or(Hit::Tab(3), Hit::Row);
        }
        if !panel.material.open && panel.queue_draft.is_none() {
            // A Down/Up gesture captured before the rows changed cannot
            // activate the new occupant of the same screen coordinates.
            panel.pressed = None;
        }
    }
    if changed && !acknowledged && panel.tab == 3 && panel.queue_draft.is_none() {
        panel.message(view.message.clone(), view.error);
    }
    changed || acknowledged
}

fn synchronize(hwnd: Handle, app: &mut App) -> bool {
    let Some(runner) = &app.catalog_download else {
        return false;
    };
    runner.set_blocked(blocked(app));
    let view = runner.view();
    let mut changed = app
        .catalog
        .as_mut()
        .is_some_and(|panel| accept_view(panel, &view));
    if view.library_revision > app.catalog_library_revision {
        app.catalog_library_revision = view.library_revision;
        if let Some(panel) = &mut app.music {
            if panel.message.is_empty() {
                panel.message = "Результат очереди сохранён. Откройте «Мою музыку» заново, чтобы обновить список.".into();
            }
        }
        notice_bridge::emit(
            hwnd,
            app,
            pianino_neon::notifications::Event::new(
                pianino_neon::notifications::Category::Results,
                "Очередь загрузки",
                "Результат сохранён в библиотеке. Текущая партия остаётся в студии.",
            ),
        );
        changed = true;
    }
    changed
}

pub(super) fn arm(hwnd: Handle, app: &App) {
    if app.catalog_download.as_ref().is_some_and(Runner::polls) {
        // SAFETY: the timer belongs to this live application window.
        unsafe {
            SetTimer(hwnd, TIMER, 50, 0);
        }
    }
}

fn send(hwnd: Handle, app: &mut App, command: Command) -> bool {
    // Publish manual preparation/playback blocking before Start can wake the
    // owner, rather than waiting for the next UI timer after the command.
    if let Some(runner) = &app.catalog_download {
        runner.set_blocked(blocked(app));
    }
    let result = app
        .catalog_download
        .as_ref()
        .ok_or_else(|| "Папка очереди недоступна. Проверьте профиль приложения.".to_owned())
        .and_then(|runner| runner.send(command));
    synchronize(hwnd, app);
    let accepted = result.is_ok();
    if let Err(error) = result {
        if let Some(panel) = &mut app.catalog {
            panel.message(error, true);
        }
    }
    arm(hwnd, app);
    invalidate(hwnd);
    accepted
}

pub(super) fn activate(hwnd: Handle, app: &mut App, hit: Hit) {
    match hit {
        Hit::QueueEnqueue => {
            let Some(panel) = &mut app.catalog else {
                return;
            };
            let item = panel.queue_item();
            if let Some(item) = item.filter(|item| material::item_provider(item).is_some()) {
                panel.queue_draft = Some(Draft {
                    item,
                    destination: None,
                    request: None,
                });
                panel.focus = Hit::QueueDestination;
                panel.select_all = false;
                panel.surrogate = None;
                panel.composing = false;
                panel.note.clear();
                panel.error = false;
            }
            invalidate(hwnd);
        }
        Hit::QueueDestination => {
            if let Some(panel) = &mut app.catalog {
                if let Some(draft) = &mut panel.queue_draft {
                    let index = draft.destination.and_then(|id| {
                        panel
                            .downloads
                            .collections
                            .iter()
                            .position(|(current, _)| *current == id)
                    });
                    draft.destination = match draft.destination {
                        None => panel.downloads.collections.first().map(|(id, _)| *id),
                        Some(_) => index
                            .and_then(|at| panel.downloads.collections.get(at + 1))
                            .map(|(id, _)| *id),
                    };
                }
            }
            invalidate(hwnd);
        }
        Hit::QueueDraftCancel => {
            if let Some(panel) = &mut app.catalog {
                panel.queue_draft = None;
                panel.focus = if panel.material.open {
                    Hit::MaterialBack
                } else {
                    Hit::QueueEnqueue
                };
            }
            invalidate(hwnd);
        }
        Hit::QueueConfirm => {
            let captured = app.catalog.as_ref().and_then(|panel| {
                let draft = panel.queue_draft.as_ref()?;
                let name = draft.destination_name(&panel.downloads)?.to_owned();
                Some((draft.clone(), name))
            });
            if let Some((draft, name)) = captured {
                let request = match NEXT_ENQUEUE.fetch_update(
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                    |value| value.checked_add(1),
                ) {
                    Ok(request) => request,
                    Err(_) => {
                        if let Some(panel) = &mut app.catalog {
                            panel.message("Не удалось создать подтверждение задания. Откройте приложение заново.", true);
                        }
                        invalidate(hwnd);
                        return;
                    }
                };
                let destination = crate::catalog_queue::Destination {
                    id: draft
                        .destination
                        .map_or_else(|| "neon:all".into(), |id| format!("neon:{id}")),
                    name,
                };
                let command = Command::Enqueue {
                    request: Some(request),
                    songs: vec![crate::catalog_queue::NewJob {
                        url: draft.item.id,
                        title: draft.item.title,
                    }],
                    destination,
                };
                if let Some(panel) = &mut app.catalog {
                    panel.queue_draft.as_mut().unwrap().request = Some(request);
                    panel.message("Сохраняем задание…", false);
                }
                if !send(hwnd, app, command) {
                    if let Some(draft) = app
                        .catalog
                        .as_mut()
                        .and_then(|panel| panel.queue_draft.as_mut())
                    {
                        draft.request = None;
                    }
                    invalidate(hwnd);
                }
            }
        }
        Hit::QueueImport => {
            let chosen = if app.ci {
                Ok(std::env::var_os("PIANINO_CATALOG_QUEUE_SOURCE")
                    .map(PathBuf::from)
                    .into_iter()
                    .collect::<Vec<_>>())
            } else {
                document::pick_folder(hwnd, false)
            };
            match chosen {
                Ok(paths) if paths.len() == 1 => {
                    send(hwnd, app, Command::Import(paths[0].clone()));
                }
                Ok(_) => {}
                Err(error) => {
                    if let Some(panel) = &mut app.catalog {
                        panel.message(error, true);
                    }
                    invalidate(hwnd);
                }
            }
        }
        _ => {
            let ids = app
                .catalog
                .as_ref()
                .and_then(|panel| panel.jobs().get(panel.row).map(|job| job.id.clone()))
                .into_iter()
                .collect();
            let command = match hit {
                Hit::QueueStart => Command::Start,
                Hit::QueuePause => Command::Pause,
                Hit::QueueCancel => Command::Cancel(ids),
                Hit::QueueRetry => Command::Retry(ids),
                Hit::QueueClear => Command::ClearFinished,
                Hit::QueueReload => Command::Reload,
                _ => return,
            };
            send(hwnd, app, command);
        }
    }
}

pub(super) fn route(hwnd: Handle, app: &mut App, msg: u32, wp: usize) -> Option<isize> {
    if msg == 0x113 && wp == TIMER {
        let changed = synchronize(hwnd, app);
        if app
            .catalog_download
            .as_ref()
            .is_none_or(|runner| !runner.polls())
        {
            // SAFETY: removes only the queue owner's application timer.
            unsafe {
                KillTimer(hwnd, TIMER);
            }
        }
        if changed {
            invalidate(hwnd);
        }
        return Some(0);
    }
    if msg == 0x10
        && app.catalog_download.as_ref().is_some_and(|runner| {
            runner
                .view()
                .active
                .as_ref()
                .is_some_and(|active| active.stage == Stage::Publishing)
        })
    {
        app.hud_error = Some("Завершаем сохранение результата очереди…".into());
        arm(hwnd, app);
        invalidate(hwnd);
        return Some(0);
    }
    None
}

pub(super) fn metric(app: &App, metric: usize) -> isize {
    let Some(runner) = &app.catalog_download else {
        return -1;
    };
    let view = runner.view();
    match metric {
        60 => isize::from(view.running),
        61 => isize::from(view.active.is_some()),
        62 => view.active.as_ref().map_or(0, |active| match active.stage {
            Stage::Fetching => 1,
            Stage::Decoding => 2,
            Stage::Preparing => 3,
            Stage::Publishing => 4,
            Stage::ReceiptPending => 5,
            Stage::Prepared => 6,
        }),
        63 => isize::from(view.loading),
        64 => isize::from(view.available),
        65 => view.jobs.len() as isize,
        66 => isize::from(view.error),
        67 => isize::from(view.library_available),
        68 => isize::from(
            app.catalog
                .as_ref()
                .is_some_and(|panel| panel.queue_draft.is_some()),
        ),
        69 => app
            .catalog
            .as_ref()
            .and_then(|panel| panel.queue_draft.as_ref())
            .and_then(|d| d.destination)
            .map_or(0, |id| id as isize),
        70 => app
            .catalog
            .as_ref()
            .and_then(|panel| view.jobs.get(panel.row))
            .map_or(-1, |job| job.attempts as isize),
        71 => isize::from(view.blocked),
        72 => view
            .jobs
            .iter()
            .filter(|job| job.state == crate::catalog_queue::State::Complete)
            .count() as isize,
        73 => view.library_revision as isize,
        74 => isize::from(view.commands_pending),
        75 => app
            .catalog
            .as_ref()
            .and_then(|panel| view.jobs.get(panel.row))
            .and_then(|job| job.entry_id.as_deref())
            .and_then(|id| id.strip_prefix("neon:"))
            .and_then(|id| id.parse::<isize>().ok())
            .unwrap_or(0),
        76 => isize::from(
            view.active
                .as_ref()
                .is_some_and(|active| active.cancel_requested),
        ),
        77 => app
            .catalog
            .as_ref()
            .and_then(|panel| panel.queue_draft.as_ref())
            .and_then(|d| d.item.id.rsplit('/').next())
            .and_then(|id| id.parse::<isize>().ok())
            .unwrap_or(0),
        83 => material::provider_number(
            app.catalog
                .as_ref()
                .and_then(|panel| view.jobs.get(panel.row))
                .and_then(|job| crate::catalog_download::provider(&job.url).ok()),
        ),
        84 => material::provider_number(
            view.active
                .as_ref()
                .and_then(|active| view.jobs.iter().find(|job| job.id == active.id))
                .and_then(|job| crate::catalog_download::provider(&job.url).ok()),
        ),
        85 => material::provider_number(
            app.catalog
                .as_ref()
                .and_then(|panel| panel.queue_draft.as_ref())
                .and_then(|draft| material::item_provider(&draft.item)),
        ),
        _ => -1,
    }
}
