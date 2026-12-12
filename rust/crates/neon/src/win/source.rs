//! Build a replacement completely before publishing it. An existing Assist
//! score remains attached to the played version until the next full start.
use super::*;
use pianino_midi::{Project, project_file};
use pianino_preview::RATE;
use std::sync::Arc;

pub(super) struct Take {
    player: Player,
    practice: Option<Training>,
    chart: Chart,
    duration: u64,
}
impl Take {
    pub(super) fn retone(&mut self, tone: pianino_preview::Tone, frames: u64) {
        self.player.set_sound(tone, 1., 0, frames);
        if let Some(t) = &mut self.practice {
            t.length = frames;
            self.duration = pianino_preview::scaled_frame(frames, t.session.speed());
        } else {
            self.duration = frames;
        }
    }
    pub(super) fn prepare(app: &App, project: &Project) -> Result<Self, &'static str> {
        let song = if app.practice.is_none() && !app.sound.play_version {
            project.original()
        } else {
            project.song()
        };
        let playable = game::piano(song);
        let song = &*playable;
        let duration = Preview::prepare_tone(song, &app.bank, 100, None, None, app.sound.applied)
            .map_err(|_| "Проверьте диапазон, длительность и число звучащих нот")?
            .status()
            .duration;
        let mut chart = Chart::new(song);
        let mut practice = app
            .practice
            .as_ref()
            .map(|prev| {
                let name = ["beginner", "easy", "medium", "hard", "expert"]
                    [prev.session.ceiling() as usize];
                Training::new(
                    song,
                    &chart,
                    duration,
                    name,
                    prev.session.speed(),
                    prev.hints,
                )
            })
            .transpose()?;
        let mask = practice.as_ref().map(|t| t.session.assigned().to_vec());
        let mut player = Player::new(song.clone(), Arc::clone(&app.bank), app.ci, duration, mask)
            .map_err(|_| "Не удалось открыть проигрыватель")?;
        player.set_sound(app.sound.applied, 1., 0, duration);
        let duration = if let Some(t) = &mut practice {
            t.apply(&mut chart, &mut player)?
        } else {
            duration
        };
        Ok(Self {
            player,
            practice,
            chart,
            duration,
        })
    }

    pub(super) fn activate(mut self, app: &mut App) {
        if let (Some(old), Some(t)) = (&app.practice, &mut self.practice) {
            t.focused = old.focused
        }
        self.player.rehearse = app.player.rehearse;
        self.player.set_volume(app.player.volume());
        app.player = self.player;
        app.practice = self.practice;
        app.duration = self.duration;
        app.chart = self.chart;
        app.frame = 0;
        app.overlay = canvas::overlay::Storage::default();
    }
}
pub(super) fn read(path: &Path) -> Result<crate::notes::Book, String> {
    let bytes = read_file(path, project_file::MAX_PROJECT_BYTES)?;
    crate::notes::Book::read(path, &bytes)
}
pub(super) fn available(app: &App) -> bool {
    app.manual.is_none()
        && !app.state.busy()
        && !app.placement.editing()
        && app.practice.as_ref().is_none_or(|t| t.desk.is_none())
}
pub(super) fn stop(app: &mut App) {
    if let Some((_, mut player)) = app.audition.take() {
        player.action(2)
    }
}
fn listen(app: &mut App, k: usize) -> Result<(), &'static str> {
    let b = &app.book;
    let p = if k == 0x42 && b.draft.is_some() {
        b.candidate(13)?
    } else {
        b.project.clone()
    };
    let song = if k == 0x41 { p.original() } else { p.song() };
    let playable = game::piano(song);
    let song = &*playable;
    let duration = Preview::prepare_tone(song, &app.bank, 100, None, None, app.sound.applied)
        .map_err(|_| "Эту версию нельзя воспроизвести. Проверьте состав партии")?
        .status()
        .duration;
    let original = b.original().start_tick;
    let edited = b.edit().position(original)?;
    let frame = |tick| {
        song.tempo_map
            .tick_to_frame(tick, RATE)
            .ok_or("Слишком длинный фрагмент")
    };
    let from = b.audition_start()?;
    let end = frame(original.max(edited))?
        .saturating_add(3 * u64::from(RATE))
        .min(duration);
    let mask = vec![false; song.notes.len()];
    let mut player = Player::new(
        song.clone(),
        Arc::clone(&app.bank),
        app.ci,
        duration,
        Some(mask.clone()),
    )
    .map_err(|_| "Ошибка запуска прослушивания")?;
    player.set_sound(app.sound.applied, 1., 0, duration);
    player.configure_range(100, mask, Some(from..end))?;
    player.set_volume(app.player.volume());
    player.action(0);
    app.audition = Some((if k == 0x41 { 1 } else { 2 }, player));
    Ok(())
}
pub(super) fn watch(hwnd: Handle, app: &mut App) -> bool {
    let Some((_, player)) = &app.audition else {
        return false;
    };
    let phase = player.read().0;
    if app.book.stream_phase != phase as usize {
        app.book.stream_phase = phase as usize;
        invalidate(hwnd);
    }
    if phase.busy() {
        return true;
    }
    if phase == Phase::Error {
        app.book.message = Some("Проверьте устройство Windows. Прослушивание прервано");
        app.book.error = true;
    }
    stop(app);
    invalidate(hwnd);
    false
}

fn stream(app: &mut App, k: usize) -> Result<(), String> {
    use pianino_midi::legacy_stream::{self, Stream};
    let which = match k {
        0x41 | sc::SAVE_A => Stream::MidiEvents,
        0x42 | sc::SAVE_B => Stream::SourceData,
        27 => {
            stop(app);
            app.book.streams = false;
            return Ok(());
        }
        sc::STOP => {
            stop(app);
            return Ok(());
        }
        sc::PAUSE => {
            if let Some((_, p)) = &mut app.audition {
                p.action(1)
            }
            return Ok(());
        }
        _ => return Ok(()),
    };
    if matches!(k, sc::SAVE_A | sc::SAVE_B) {
        let path = app
            .book
            .stream_path(which)
            .ok_or("Слишком много копий в папке")?;
        legacy_stream::save(&path, &app.book.project, which)?;
        app.book.export_note = Some(format!(
            "Сохранено рядом с проектом   ·   {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        return Ok(());
    }
    let bytes = legacy_stream::encode(&app.book.project, which)?;
    let project =
        Project::new(&bytes).map_err(|_| "Не удалось прочитать MIDI для прослушивания")?;
    if project.song().notes.iter().all(|n| n.channel == 9) {
        return Err("Нет мелодических нот для фортепиано. MIDI можно сохранить.".into());
    }
    let (mut player, _) = game::make(app, project.song(), 0)?;
    stop(app);
    player.action(0);
    app.audition = Some((if which == Stream::MidiEvents { 3 } else { 4 }, player));
    Ok(())
}

fn command(app: &mut App, k: usize) -> Result<(), &'static str> {
    let b = &mut app.book;
    b.message = None;
    b.export_note = None;
    b.error = false;
    if !b.open {
        if k >= crate::notes::SELECT {
            b.jump(k)
        }
        b.open = true;
        return Ok(());
    }
    if b.streams {
        if let Err(err) = stream(app, k) {
            app.book.export_note = Some(err);
            app.book.error = true;
        }
        return Ok(());
    }
    if k == sc::STREAMS && b.draft.is_none() {
        b.streams = true;
        return Ok(());
    }
    if k == 27 {
        if b.draft.take().is_none() {
            b.open = false
        }
        return Ok(());
    }
    if k == sc::STOP {
        return Ok(());
    }
    if matches!(k, 0x41 | 0x42) {
        return listen(app, k);
    }
    if b.draft.is_some() {
        if k != 13 {
            b.adjust(k);
            return Ok(());
        }
    } else {
        match k {
            13 | 0x45 => {
                b.begin();
                return Ok(());
            }
            sc::EXPORT => {
                b.export_edits();
                return Ok(());
            }
            0x53 => return b.save(),
            0x49 => return b.export(),
            0x5a | 0x59 | 0x52 => (),
            _ => {
                b.jump(k);
                return Ok(());
            }
        }
    }
    let next = b.candidate(k)?;
    if next.revision() != b.project.revision() {
        let take = Take::prepare(app, &next)?;
        app.game.active = None;
        app.book.project = next;
        app.book.changed();
        if app.practice.is_some() && app.state == Phase::Finished {
            app.pending = Some(take);
            app.book.message =
                Some("Разбор сохранён. Новая партия вступит в силу при следующем запуске");
        } else {
            take.activate(app);
            app.book.message = Some(if k == 0x52 {
                "Восстановлена исходная партия. Выберите «Сохранить»"
            } else {
                "Изменения применены. Выберите «Сохранить»"
            });
        }
    }
    app.book.draft = None;
    Ok(())
}
pub(super) fn handle(hwnd: Handle, app: &mut App, k: usize) {
    if !available(app) {
        return;
    }
    if !app.book.streams {
        if k == sc::PAUSE {
            if let Some((_, player)) = &mut app.audition {
                player.action(1);
                refresh(hwnd, app);
                invalidate(hwnd);
            }
            return;
        }
        stop(app);
    }
    if let Err(reason) = command(app, k) {
        app.book.message = Some(reason);
        app.book.error = true;
    }
    app.hover = None;
    app.focus = None;
    refresh(hwnd, app);
    invalidate(hwnd);
    sync_layer(hwnd, app);
}
