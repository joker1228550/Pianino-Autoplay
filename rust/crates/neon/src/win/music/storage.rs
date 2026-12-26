//! Keep the studio's working document and the library snapshot independent.
//! Apply updates to a clone and adopt its index only on successful completion.
use super::*;

pub(super) enum Task {
    Save {
        bytes: Vec<u8>,
        title: String,
        link: Option<(Id, [u8; 32])>,
        set: Option<Id>,
    },
    Locate(Id, PathBuf),
}
pub(super) struct Written {
    lib: Library,
    id: Id,
    saved: bool,
}
pub(super) type Writer = JoinHandle<Result<Written, String>>;

pub(super) fn start_write(hwnd: Handle, p: &mut Panel, task: Task) -> Result<(), String> {
    let mut lib = p.lib.clone();
    let saving = matches!(task, Task::Save { .. });
    // SAFETY: use only the library timer. While committing, this panel
    // cannot be left or switched to another task.
    if unsafe { SetTimer(hwnd, TIMER, 50, 0) } == 0 {
        return Err("Не удалось запустить таймер записи.".into());
    }
    let job = std::thread::Builder::new()
        .name("music-write".into())
        .spawn(move || {
            let id = match task {
                Task::Save {
                    bytes,
                    title,
                    link,
                    set,
                } => {
                    // Check the complete snapshot with the ordinary reader before
                    // changing the index. A studio song must reopen as a score.
                    if !matches!(
                        Input::read(&lib.directory().join("check.pianino"), &bytes)?,
                        Input::Score(_)
                    ) {
                        return Err("Сначала создайте партию из черновика.".into());
                    }
                    lib.save_snapshot(&bytes, &title, link, set)?
                }
                Task::Locate(id, path) => {
                    lib.relink(id, path)?;
                    id
                }
            };
            Ok(Written {
                lib,
                id,
                saved: saving,
            })
        });
    match job {
        Ok(j) => {
            p.writer = Some(j);
            p.notice(
                if saving {
                    "Сохраняем проект из студии…"
                } else {
                    "Проверяем выбранный файл…"
                },
                false,
            );
            Ok(())
        }
        Err(_) => {
            stop_timer(hwnd);
            Err("Не удалось начать запись.".into())
        }
    }
}
pub(super) fn finish(hwnd: Handle, app: &mut App) {
    let p = app.music.as_mut().unwrap();
    if !p.writer.as_ref().is_some_and(|j| j.is_finished()) {
        return;
    }
    stop_timer(hwnd);
    let result = p
        .writer
        .take()
        .unwrap()
        .join()
        .unwrap_or_else(|_| Err("Запись прервалась.".into()));
    let requested_setup = p.performance_after_save.take();
    let mut open_setup = None;
    match result {
        Err(why) => p.notice(why, true),
        Ok(Written { lib, id, saved }) => {
            p.lib = lib;
            if saved {
                open_setup = requested_setup;
                p.saves += 1;
                let s = p
                    .lib
                    .songs()
                    .iter()
                    .find(|s| s.id == id)
                    .expect("committed song");
                app.music_link = Some((id, s.digest));
                p.view.query.clear();
                p.view.unchecked = false;
                p.view.favorites = false;
            }
            p.rebuild(Some(id));
            let message = if saved {
                "Партия сохранена в «Моей музыке». Рабочий проект и его история остались в студии."
            } else {
                "Путь обновлён. Содержимое файла совпадает с прежней записью."
            };
            p.notice(message, false)
        }
    }
    if let Some(target) = open_setup {
        super::close(hwnd, app);
        if let Err(error) = game::open_direct_to(hwnd, app, target) {
            app.hud_error = Some(error.into());
        }
    }
    invalidate(hwnd)
}
