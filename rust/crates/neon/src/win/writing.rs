//! Local input for an explicit notation draft. While editing, even keys
//! with custom studio bindings are text. No system-wide hooks or hotkeys.
use super::*;
use crate::notes::{pad::Motion, writing::*};

pub(super) fn activate(app: &mut App, take: source::Take) {
    if app.practice.is_some() && app.state == Phase::Finished {
        app.pending = Some(take);
        app.book.message = Some("Разбор сохранён. Изменения прозвучат при следующем запуске.");
    } else {
        take.activate(app)
    }
}

pub(super) fn metric(app: &App, k: usize) -> isize {
    let b = &app.book;
    if k == 160 {
        return b.text.is_some() as isize;
    }
    if k == 161 {
        return b.backup.is_some() as isize;
    }
    if k == 179 {
        return app.text_paint_ns;
    }
    if k == 178 {
        return app.chart.notes.len() as isize;
    }
    if k == 177 {
        return app.painted_text_bytes as isize;
    }
    if k == 176 {
        return app.measure_full_scan as isize;
    }
    if k == 175 {
        return b.text.as_ref().is_some_and(Editor::independent) as isize;
    }
    let Some(e) = &b.text else { return -1 };
    match k {
        162 => e.pad.text().len() as isize,
        163 => e.pad.caret() as isize,
        164 => e.error.as_ref().map_or(-1, |i| i.start as isize),
        165 => e.saved as isize,
        166 => e.pad.matches().len() as isize,
        167 => e.pad.selected().len() as isize,
        168 => e.pad.top() as isize,
        169 => e.focused as isize,
        170 => e.playing as isize,
        171 => e.find as isize,
        172 => e.pad.to_utf16(e.pad.caret()) as isize,
        173 => e.pad.line_count() as isize,
        174 => e.composing as isize,
        _ => -1,
    }
}

fn stop(app: &mut App) {
    source::stop(app);
    if let Some(e) = &mut app.book.text {
        e.playing = false;
    }
}

fn unchanged(app: &App, expected: EditorRevision) -> Result<(), String> {
    if app
        .book
        .text
        .as_ref()
        .is_some_and(|editor| editor.semantic_revision() == expected && !editor.composing)
    {
        Ok(())
    } else {
        Err("Текст или правила изменились. Повторите прослушивание или применение.".into())
    }
}

fn press(hwnd: Handle, app: &mut App, k: usize) -> Result<(), String> {
    if k == CATALOG {
        stop(app);
        return catalog::open_for_text(hwnd, app);
    }
    if k == TIMING {
        stop(app);
        return legacy_timing::open(hwnd, app);
    }
    if k == versions::TEXT_ENTRY {
        stop(app);
        versions::open(hwnd, app);
        return Ok(());
    }
    let playing = app.audition.is_some();
    if !matches!(k, COPY | FIND | PREV | NEXT) {
        stop(app)
    }
    let b = &mut app.book;
    let Some(e) = &mut b.text else { return Ok(()) };
    let confirmed = std::mem::take(&mut e.confirm) == k;
    e.focused = 0;
    if !matches!(k, FIND | PREV | NEXT) {
        e.find = false
    }
    match k {
        BACK => {
            if !e.saved && !confirmed {
                e.confirm = k;
                e.error = None;
                e.status =
                    "Сохраните черновик или снова нажмите Esc, чтобы отменить правки текста."
                        .into();
                return Ok(());
            }
            let separate = e.independent();
            if !e.saved {
                versions::protect(app, crate::recovery::Reason::Switch)?;
            }
            let b = &mut app.book;
            b.close_text();
            if separate {
                sync_layer(hwnd, app);
            } else {
                b.message = Some("Редактор закрыт. Звучит последняя применённая партия.");
            }
            app.hover = None;
        }
        UNDO | REDO => {
            if k == UNDO {
                e.undo();
            } else {
                e.redo();
            }
        }
        CUT | COPY => {
            if !e.pad.selected().is_empty() {
                clipboard::copy(hwnd, e.pad.selected())?;
                if k == CUT {
                    e.pad.cut();
                    e.edited()
                } else {
                    e.status = "Выделенный текст скопирован".into()
                }
            }
        }
        PASTE => {
            let value = clipboard::paste(hwnd)?;
            e.pad.replace(&value)?;
            e.edited();
        }
        FIND => {
            e.find = true;
            e.status = "Введите запрос. Enter ищет дальше, Shift + Enter возвращает назад.".into()
        }
        PREV | NEXT => {
            if !e.pad.find_next(k == PREV) {
                e.status = "Совпадений нет".into()
            } else {
                e.status.clear()
            }
        }
        SAVE | SAVE_AS if e.independent() => {
            if let Some(path) = document::destination(hwnd, app.ci, e, k == SAVE_AS)? {
                e.save_draft(&path)?;
                e.error = None;
            }
        }
        SAVE_AS => {
            if let Some(path) = document::destination(hwnd, app.ci, e, true)? {
                b.save_as(&path)?;
                document::retarget(app, path);
                let editor = app.book.text.as_mut().unwrap();
                editor.error = None;
                editor.status =
                    "Копия сохранена с исходником и текстом. Теперь вы редактируете копию.".into();
            }
        }
        SAVE => {
            e.error = e.compile().err();
            b.save()?;
            let e = b.text.as_mut().unwrap();
            e.status = if e.error.is_some() {
                "Черновик сохранён с ошибкой. «Слушать» покажет её место."
            } else {
                "Черновик сохранён в .pianino. Для изменения партии нажмите «Применить»."
            }
            .into();
        }
        PLAY if playing => e.status = "Прослушивание остановлено".into(),
        APPLY | PLAY => {
            let expected = e.semantic_revision();
            let Some(project) = e.check() else {
                return Ok(());
            };
            if k == PLAY {
                let (mut player, _) = source::audition(app, project.song(), 0)?;
                playback::configure(app.ci, &mut player)?;
                unchanged(app, expected)?;
                player.action(0);
                app.audition = Some((6, player));
                let e = app.book.text.as_mut().unwrap();
                e.playing = true;
                e.status = "Звучит текстовый черновик".into();
            } else if e.independent() {
                let Some(path) = document::destination(hwnd, app.ci, e, false)? else {
                    return Ok(());
                };
                let take = source::Take::for_document(app, &project)?;
                versions::protect(app, crate::recovery::Reason::Switch)?;
                unchanged(app, expected)?;
                let book = app
                    .book
                    .text
                    .as_ref()
                    .unwrap()
                    .create_score(&path, &project)?;
                document::install(hwnd, app, path, book, take);
            } else {
                if b.backup.is_some()
                    && (!b.project.edits().is_empty()
                        || !b.project.mix().is_empty()
                        || !b.project.bookmarks().is_empty())
                    && !confirmed
                {
                    e.confirm = k;
                    e.status="Ещё раз «Применить» заменит правки и закладки текстовой партии. Исходник сохранится.".into();
                    return Ok(());
                }
                let take = source::Take::prepare(app, &project)?;
                versions::protect(app, crate::recovery::Reason::Switch)?;
                unchanged(app, expected)?;
                app.book.apply_text(&project)?;
                app.game.active = None;
                activate(app, take);
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn accessibility_action(hwnd: Handle, app: &mut App, key: usize) {
    accessibility::product_focus();
    if let Err(error) = press(hwnd, app, key)
        && let Some(editor) = &mut app.book.text
    {
        editor.error = None;
        editor.status = error;
    }
    refresh(hwnd, app);
    invalidate(hwnd);
}
fn set_query(e: &mut Editor, s: &str) -> Result<(), String> {
    if s.len() > crate::notes::pad::MAX_BYTES {
        return Err("Слишком длинный запрос".into());
    }
    e.pad.set_query(s);
    e.status = if s.is_empty() {
        "Введите текст для поиска".into()
    } else {
        format!(
            "Совпадений  {}     Enter   Далее     Shift + Enter   Назад",
            e.pad.matches().len()
        )
    };
    Ok(())
}
fn type_text(app: &mut App, s: &str) -> Result<(), String> {
    stop(app);
    let e = app.book.text.as_mut().unwrap();
    if e.find {
        let mut query = e.pad.query().to_owned();
        query.push_str(s);
        return set_query(e, &query);
    }
    e.pad.replace(s)?;
    e.edited();
    Ok(())
}

fn key(hwnd: Handle, app: &mut App, k: usize, repeat: bool) -> Result<(), String> {
    // SAFETY: synchronous thread-local modifier state for this WM_KEYDOWN.
    let down = |vk| unsafe { GetKeyState(vk) < 0 };
    // AltGr input belongs to WM_CHAR. Do not consume menu/system shortcuts.
    if down(18) || down(91) || down(92) || k > 255 {
        return Ok(());
    }
    let ctrl = down(17);
    let shift = down(16);
    let chord = k as u16 | if ctrl { sc::CTRL } else { 0 };
    let command = if shift {
        None
    } else {
        app.keys.resolve(sc::TEXT, chord)
    };
    let e = app.book.text.as_mut().unwrap();
    e.suppress_scan = None;
    e.skip_enter = k == 13;
    if k == 9 {
        match (shift, e.focused) {
            (false, APPLY) | (true, 0) => {
                e.find = false;
                e.focused = versions::TEXT_ENTRY;
            }
            (true, versions::TEXT_ENTRY) => e.focused = APPLY,
            (false, versions::TEXT_ENTRY) => e.focused = 0,
            _ => e.tab(shift),
        }
        return Ok(());
    }
    if e.find {
        match (command, ctrl, k) {
            (_, false, 27) => {
                e.find = false;
                e.status.clear();
                return Ok(());
            }
            (_, false, 13) => return press(hwnd, app, if shift { PREV } else { NEXT }),
            (_, false, 8) | (Some(SELECT_ALL), _, _) => {
                let mut q = e.pad.query().to_owned();
                if command == Some(SELECT_ALL) {
                    q.clear()
                } else {
                    q.truncate(q.len() - e.pad.query_tail(1).len());
                }
                return set_query(e, &q);
            }
            (Some(PASTE), _, _) if !repeat => return type_text(app, &clipboard::paste(hwnd)?),
            _ => return Ok(()),
        }
    }
    let movement = match (ctrl, k) {
        (true, 0x25) => Some(Motion::WordLeft),
        (true, 0x27) => Some(Motion::WordRight),
        (true, 0x24) => Some(Motion::Start),
        (true, 0x23) => Some(Motion::Finish),
        (_, 0x25) => Some(Motion::Left),
        (_, 0x27) => Some(Motion::Right),
        (_, 0x26) => Some(Motion::Up),
        (_, 0x28) => Some(Motion::Down),
        (_, 0x24) => Some(Motion::Home),
        (_, 0x23) => Some(Motion::End),
        (_, 0x21) => Some(Motion::PageUp),
        (_, 0x22) => Some(Motion::PageDown),
        _ => None,
    };
    if let Some(m) = movement {
        e.focused = 0;
        e.confirm = 0;
        e.pad.move_caret(m, shift);
        return Ok(());
    }
    let action = match (command, ctrl, k) {
        (Some(SELECT_ALL), _, _) => {
            e.confirm = 0;
            e.pad.select_all();
            return Ok(());
        }
        (Some(id), _, _) => id,
        (_, false, 8 | 0x2e) => {
            if k == 8 {
                e.pad.backspace()
            } else {
                e.pad.delete()
            }
            e.edited();
            stop(app);
            return Ok(());
        }
        (_, false, 27) => BACK,
        (_, false, 13) if e.focused != 0 => e.focused,
        (_, false, 13) => return type_text(app, "\n"),
        _ => return Ok(()),
    };
    if action == SAVE_AS && !e.can_save_as() {
        return Ok(());
    }
    if !repeat || matches!(action, UNDO | REDO) {
        press(hwnd, app, action)?
    }
    Ok(())
}

fn pointer(
    hwnd: Handle,
    app: &mut App,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> Result<(), String> {
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    let hit = l.note_hit(app, x, y);
    let e = app.book.text.as_mut().unwrap();
    if msg == 0x202 {
        if e.dragging {
            e.dragging = false;
            // SAFETY: this window captured the mouse at the start of this drag.
            unsafe {
                ReleaseCapture();
            }
        }
        return Ok(());
    }
    if msg == 0x201 && hit != Some(BODY) {
        return if let Some(k) = hit {
            press(hwnd, app, k)
        } else {
            Ok(())
        };
    }
    if msg == 0x201 || (e.dragging && wp & 1 != 0) {
        let (x, y) = l.logical_point(x, y);
        let (left, top, cw, ch, cols, rows) = l.text_grid();
        if msg == 0x201 {
            e.dragging = true;
            e.find = false;
            e.focused = 0;
            e.confirm = 0;
            // SAFETY: only this window's own left-button selection.
            unsafe {
                SetCapture(hwnd);
            }
        }
        if y < top {
            e.pad.scroll(-1)
        } else if y >= top + rows as i32 * ch {
            e.pad.scroll(1)
        }
        let row = ((y - top) / ch).clamp(0, rows as i32 - 1) as usize;
        let col = ((x - left + cw / 2) / cw).clamp(0, cols as i32) as usize;
        e.pad
            .select_hit(e.pad.top() + row, col, msg != 0x201 || wp & 4 != 0);
    }
    app.hover = hit.map(|k| k + 4);
    Ok(())
}

pub(super) fn route(
    hwnd: Handle,
    app: &mut App,
    l: &canvas::Layout,
    msg: u32,
    wp: usize,
    lp: isize,
) -> bool {
    // Product input can move focus between the body, search, and toolbar.
    // Do not let a retained UIA focus override the editor's resulting state.
    // UIA-routed Tab/Enter already returned before reaching this handler.
    if matches!(
        msg,
        0x100 | 0x102 | ime::START | ime::CHARACTER | ime::UPDATE
    ) {
        accessibility::product_focus();
    }
    let e = app.book.text.as_mut().unwrap();
    let (_, _, _, _, cols, rows) = l.text_grid();
    e.pad.layout(cols, rows);
    if let Some(top) = e.restored_top.take() {
        e.pad.restore_top(top)
    }
    let result = match msg {
        ime::START => {
            ime::reset(e);
            if std::mem::take(&mut e.dragging) {
                // SAFETY: only a drag started in this window owns this capture.
                unsafe {
                    ReleaseCapture();
                }
            }
            e.composing = true;
            e.focused = 0;
            if !e.find {
                e.pad.reveal();
            }
            ime::place(hwnd, l, e);
            invalidate(hwnd);
            // DefWindowProc owns the preedit window.
            return false;
        }
        0x05 if e.composing => {
            ime::place(hwnd, l, e);
            return false;
        }
        ime::END => {
            e.composing = false;
            e.surrogate = None;
            return false;
        }
        ime::LAYOUT_CHANGED => {
            ime::reset(e);
            return false;
        }
        ime::UPDATE if lp & ime::RESULT != 0 => {
            e.surrogate = None;
            let result = match ime::result(hwnd) {
                Ok(text) if text.is_empty() => Ok(()),
                Ok(text) => type_text(app, &text),
                Err(err) => Err(err.into()),
            };
            ime::place(hwnd, l, app.book.text.as_ref().unwrap());
            ime::remaining(hwnd, wp, lp);
            result
        }
        // Direct Unicode results from input methods using WM_IME_CHAR.
        // Consume them here so the default procedure cannot echo WM_CHAR.
        ime::CHARACTER => {
            let Some(c) = e.char_unit(wp as u16).filter(|c| !c.is_control()) else {
                return true;
            };
            type_text(app, c.encode_utf8(&mut [0; 4]))
        }
        // Provisional key presses must not trigger editing or studio actions,
        // move the insertion point, or leak provisional text to the document.
        0x100 if e.composing => {
            // TranslateMessage may deliver the confirming Enter's WM_CHAR
            // after WM_IME_ENDCOMPOSITION, when normal text input resumes.
            e.skip_enter = wp == 13;
            return true;
        }
        0x102 | 0x200 | 0x201 | 0x20a if e.composing => return true,
        0x104 if e.composing && wp == 0x79 && lp & (1 << 29) == 0 => return true,
        0x100 | 0x104 if msg == 0x100 || (wp == 0x79 && lp & (1 << 29) == 0) => {
            key(hwnd, app, wp, lp & (1 << 30) != 0)
        }
        0x102 => {
            if e.suppress_scan
                .take()
                .is_some_and(|scan| scan == (lp >> 16) & 255)
            {
                return true;
            }
            // Ctrl+digits may still produce a printable character on some
            // layouts. AltGr (Ctrl+Alt) remains available to the user.
            // SAFETY: the calling window processes its own local input.
            if unsafe { GetKeyState(17) < 0 && GetKeyState(18) >= 0 } {
                return true;
            }
            let Some(c) = e.char_unit(wp as u16) else {
                return true;
            };
            let skip = std::mem::take(&mut e.skip_enter);
            if c == '\r' && !skip {
                type_text(app, "\n")
            } else if c.is_control() {
                return true;
            } else {
                type_text(app, c.encode_utf8(&mut [0; 4]))
            }
        }
        0x200..=0x202 => pointer(hwnd, app, l, msg, wp, lp),
        0x20a => {
            e.pad.scroll(if ((wp >> 16) as i16) > 0 { -3 } else { 3 });
            Ok(())
        }
        0x215 => {
            e.dragging = false;
            return false;
        }
        8 => {
            ime::reset(e);
            e.dragging = false;
            stop(app);
            return false;
        }
        _ => return false,
    };
    if let Err(err) = result
        && let Some(e) = &mut app.book.text
    {
        e.error = None;
        e.status = err
    }
    if msg != 0x200 {
        refresh(hwnd, app);
    }
    invalidate(hwnd);
    true
}
