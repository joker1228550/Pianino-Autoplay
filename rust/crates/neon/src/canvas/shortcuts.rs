//! Keep mouse hit boxes and rendering in one logical coordinate system.
use super::*;
use crate::shortcuts::{self as sc, ACTIONS, Control as C, Editor, GROUPS};

#[derive(Clone, Copy)]
pub struct Area(pub C, pub i32, pub i32, pub i32, pub i32);

impl Layout {
    pub fn shortcut_controls(&self, p: &Editor) -> Vec<Area> {
        let (w, h) = (self.w, self.h);
        if p.confirming_empty() || p.swap.is_some() {
            let (confirm, keep) = if p.confirming_empty() {
                (C::ConfirmEmpty, C::KeepEmpty)
            } else {
                (C::Swap, C::Keep)
            };
            // The initial Empty button occupies a different slot. Repeating
            // that click cannot also confirm the destructive draft change.
            return vec![
                Area(confirm, 32, h - 63, 248, 40),
                Area(keep, w - 280, h - 63, 248, 40),
            ];
        }
        let mut v = Vec::new();
        // Reserve the full hint line above the footer even at 850 × 500.
        // The actions on the right keep their own seven-row spacing.
        let dy = ((h - 218) / sc::VISIBLE_GROUPS as i32).clamp(28, 56);
        for (row, i) in p.visible_groups().enumerate() {
            v.push(Area(C::Group(i), 36, 118 + row as i32 * dy, 202, dy - 4));
        }
        let step = ((h - 211) / 7).clamp(40, 66);
        for (row, i) in p.rows().enumerate() {
            let y = 118 + row as i32 * step;
            v.push(Area(C::Bind(i), w - 337, y, 172, step - 6));
            v.push(Area(C::Clear(i), w - 156, y, 112, step - 6));
        }
        if p.focus == C::Find {
            v.retain(|a| matches!(a.0, C::Group(_) | C::Bind(_)));
            if let Some(destination) = p.selected_destination() {
                v.retain(|a| matches!(a.0, C::Group(_)));
                v.push(Area(
                    C::OpenDestination(destination),
                    275,
                    174,
                    (w - 319).min(440),
                    40,
                ));
                if let Some(row) = p.selected_binding() {
                    v.push(Area(C::Bind(row), w - 337, 326, 172, 40));
                }
            } else if let Some(row) = p.rehearsal_match() {
                // A discovered command has one explicit navigation action.
                // Keep assigning its shortcut separate from opening its page.
                v.retain(|a| matches!(a.0, C::Group(_)));
                v.push(Area(C::OpenRehearsal, 275, 174, (w - 319).min(440), 40));
                v.push(Area(C::Bind(row), w - 337, 326, 172, 40));
            } else if let Some(item) = p.selected_setting() {
                v.retain(|a| matches!(a.0, C::Group(_)));
                v.push(Area(item.control, 275, 174, (w - 319).min(440), 40));
            } else if p.matches.is_empty() {
                v.retain(|a| matches!(a.0, C::Group(_)));
            }
            v.push(Area(C::Find, w - 400, 73, 354, 34));
            v.push(Area(C::ClearSearch, 275, h - 63, 174, 40));
            v.push(Area(C::Cancel, 459, h - 63, 153, 40));
            v.push(Area(C::CloseSearch, w - 222, h - 63, 190, 40));
            return v;
        }
        if p.group == sc::DATA_GROUP {
            v.push(Area(C::OpenData, 275, 118 + 2 * step, 210, 38));
            v.push(Area(C::OpenAppearance, 497, 118 + 2 * step, w - 541, 38));
            v.push(Area(C::OpenPlayback, 275, 118 + 3 * step, 280, 38));
            v.push(Area(C::OpenUpdates, 567, 118 + 3 * step, w - 611, 38));
            v.push(Area(C::OpenPreparation, 275, 118 + 4 * step, 280, 38));
            v.push(Area(
                C::OpenAudioDiagnostics,
                567,
                118 + 4 * step,
                w - 611,
                38,
            ));
            v.push(Area(C::OpenMidiImport, 275, 118 + 5 * step, 280, 38));
            v.push(Area(C::OpenKeyboardTiming, 275, 118 + 6 * step, 280, 38));
        }
        v.extend([
            if self.workspace {
                Area(C::OpenHelp, 275, 73, 108, 34)
            } else {
                Area(C::OpenHelp, w - 140, 16, 108, 34)
            },
            Area(C::Reset, 32, h - 63, 142, 40),
            Area(C::Extended, 182, h - 63, 158, 40),
            Area(C::Empty, 348, h - 63, 146, 40),
            Area(C::Cancel, w - 338, h - 63, 131, 40),
            Area(C::Save, w - 198, h - 63, 166, 40),
            Area(C::Find, w - 400, 73, 223, 34),
            Area(C::Undo, w - 169, 73, 123, 34),
        ]);
        v
    }
    pub fn shortcut_hit(&self, p: &Editor, x: i32, y: i32) -> Option<C> {
        self.shortcut_controls(p)
            .into_iter()
            .find(|&Area(_, l, t, w, h)| {
                (self.xpx(l)..self.xpx(l + w)).contains(&x)
                    && (self.px(t)..self.px(t + h)).contains(&y)
            })
            .map(|a| a.0)
    }
    pub fn tools(&self, app: &App) -> Vec<(usize, i32, i32, &'static str)> {
        let w = self.w;
        if app.placement.editing() {
            return vec![
                (13, w - 246, 120, "Сохранить"),
                (27, w - 358, 100, "Отмена"),
                (0x52, w - 480, 110, "Движение"),
                (crate::hud::IMPORT, 32, 152, "Прежний HUD…"),
                (crate::hud::RESET_POSITION, 196, 160, "Вернуть положение"),
            ];
        }
        let mut tools =
            self.playback_tools(app.practice.as_ref(), app.state, app.placement.visible());
        if self.workspace {
            tools.retain(|&(key, _, _, _)| key != 0x804);
        }
        tools
    }
    pub(super) fn playback_tools(
        &self,
        practice: Option<&crate::training::Training>,
        phase: Phase,
        hud_active: bool,
    ) -> Vec<(usize, i32, i32, &'static str)> {
        let slots = lesson::toolbar::Slots::new(
            self.w,
            practice.is_some_and(|training| training.is_saved_clip_active()),
        );
        if self.r2 && self.w < 1050 {
            let right = if practice.is_none() {
                self.w - 36 - self.studio_phase_width()
            } else {
                slots.shortcut_left
            };
            let hud = right - 8 - 44;
            let controls = hud - 8 - 88;
            let mut items = vec![(0x48, hud, 44, if hud_active { "HUD ✓" } else { "HUD" })];
            if !phase.busy() {
                items.push((0x804, controls, 88, "Управление"));
                if practice.is_none() {
                    items.push((sc::FILE, controls - 8 - 70, 70, "Открыть"));
                }
            }
            return items;
        }
        let mut v = vec![(
            0x48,
            slots.hud_left,
            68,
            if hud_active { "HUD ✓" } else { "HUD" },
        )];
        if !phase.busy() {
            v.push((0x804, slots.controls_left, 128, "Управление"));
            if practice.is_none() {
                v.push((sc::FILE, slots.file_left, 94, "Открыть"));
            }
        }
        v
    }
    pub fn tools_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let cy = self.hud_tools_y(app.placement.editing());
        if !(self.px(cy - 18)..self.px(cy + 18)).contains(&y) {
            return None;
        }
        self.tools(app)
            .into_iter()
            .find(|&(_, l, width, _)| (self.xpx(l)..self.xpx(l + width)).contains(&x))
            .map(|r| r.0)
    }
    pub fn quick(&self, app: &App) -> Vec<(usize, i32, i32, String)> {
        let mut items = vec![];
        let mut x = 275;
        let mut add = |k, w, text: String| {
            items.push((k, x, w, text));
            x += w + 8;
        };
        add(
            0x4d,
            144,
            if app.player.rehearse {
                "Отсчёт 3 с  ·  вкл."
            } else {
                "Отсчёт 3 с  ·  выкл."
            }
            .into(),
        );
        add(0x50, 138, "Настроить HUD".into());
        if app.practice.is_none() {
            add(sc::CATALOG, 140, "Источники нот".into());
        }
        if app.practice.is_some() {
            add(0x22, 40, "−".into());
            add(0x21, 40, "+".into());
            if let Some(offer) = crate::win::workspace::offer(app) {
                add(0x4e, 162, offer.label());
            }
        }
        items
    }
    pub fn quick_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        let t = 118 + 6 * ((self.h - 211) / 7).clamp(40, 66);
        if !(self.px(t)..self.px(t + 34)).contains(&y) {
            return None;
        }
        self.quick(app)
            .into_iter()
            .find(|&(_, l, width, _)| (self.xpx(l)..self.xpx(l + width)).contains(&x))
            .map(|r| r.0)
    }
}
impl Canvas<'_> {
    pub(super) fn shortcuts(&mut self, app: &App, p: &Editor) {
        let (w, h) = (self.layout.w, self.layout.h);
        if p.confirming_empty() || p.swap.is_some() {
            self.shortcut_confirmation(p);
            return;
        }
        self.label((296, 32, 234), "Управление", 18, 700, WHITE, 0);
        self.label(
            (w - 320, 32, 160),
            &format!("Назначено {} / {}", p.draft.count(), sc::COUNT),
            14,
            600,
            CYAN,
            2,
        );
        self.label((49, 90, 118), "Разделы ↕", 14, 700, MUTED, 0);
        self.label((167, 90, 63), "Задано", 13, 600, MUTED, 2);
        // In R2 the real Help action occupies the old group-title slot;
        // the selected group remains named in the left column at all sizes.
        let group_left = if self.layout.workspace { 397 } else { 275 };
        let group_width = w - 405 - group_left;
        if group_width >= 100 {
            self.label(
                (group_left, 90, group_width),
                GROUPS[p.group],
                17,
                700,
                WHITE,
                0,
            );
        }
        let searching = p.focus == C::Find;
        if p.swap.is_some() {
            self.label(
                (w - 400, 90, 354),
                "Подтвердите обмен или нажмите другую клавишу",
                13,
                600,
                MUTED,
                2,
            );
        } else if searching && p.match_count() == 0 {
            self.label((275, 150, w - 320), "Ничего не найдено", 16, 600, MUTED, 0);
        }
        if searching && let Some(destination) = p.selected_destination() {
            let info = destination.info();
            self.label((275, 140, w - 319), info.title, 16, 700, CYAN, 0);
            self.label((275, 239, w - 319), info.path, 13, 400, MUTED, 0);
            self.label(
                (275, 266, w - 319),
                crate::win::shortcuts::navigation::requirement(app, destination)
                    .unwrap_or(info.description),
                13,
                400,
                MUTED,
                0,
            );
            self.label(
                (275, 294, w - 319),
                &crate::win::shortcuts::navigation::context(app),
                13,
                400,
                MUTED,
                0,
            );
        }
        if searching && let Some(item) = p.selected_setting() {
            self.label((275, 140, w - 319), "Настройка", 16, 700, CYAN, 0);
            self.label((275, 245, w - 319), item.description, 13, 400, MUTED, 0);
            self.label(
                (275, 270, w - 319),
                "Открытие панели не меняет сохранённые значения.",
                13,
                400,
                MUTED,
                0,
            );
        }
        if let Some(row) = p.rehearsal_match() {
            self.label((275, 140, w - 319), ACTIONS[row].name, 16, 700, CYAN, 0);
            for (y, text) in [
                (239, sc::REHEARSAL_PATH),
                (
                    266,
                    crate::win::rehearsal::search_requirement(app)
                        .unwrap_or("Вход и запись включаются отдельно в репетиции."),
                ),
            ] {
                self.label((275, y, w - 319), text, 13, 400, MUTED, 0);
            }
        }
        let step = ((h - 211) / 7).clamp(40, 66);
        let mut counts = [(0, 0); GROUPS.len()];
        for (action, key) in ACTIONS.iter().zip(p.draft.0) {
            let (assigned, total) = &mut counts[action.group];
            *assigned += i32::from(key != 0);
            *total += 1;
        }
        self.bar(252, 82, 1, h - 188, BORDER);
        for Area(c, x, y, bw, bh) in self.layout.shortcut_controls(p) {
            let focus = c == p.focus;
            let hot = Some(c) == p.hover;
            let mut ink = WHITE;
            let mut fill = SURFACE;
            let title = match c {
                C::Group(i) => {
                    if p.group == i {
                        fill = 0x13323d;
                        ink = CYAN
                    } else {
                        fill = BG;
                        ink = MUTED
                    }
                    GROUPS[i].to_owned()
                }
                C::Bind(i) => {
                    let active = p.listening == Some(i);
                    let found = searching && p.matches.get(p.cursor) == Some(&i);
                    let key = sc::name(p.draft.0[i]);
                    self.label(
                        (275, y + bh / 2, w - 622),
                        if p.rehearsal_match() == Some(i) || p.selected_destination().is_some() {
                            "Назначение клавиши"
                        } else {
                            ACTIONS[i].name
                        },
                        if w < 960 { 14 } else { 16 },
                        600,
                        if active || found { CYAN } else { WHITE },
                        0,
                    );
                    if let (Some(from), Some(to)) = (p.listening, p.swap)
                        && (i == from || i == to)
                    {
                        ink = 0xffd098;
                        fill = 0x392b30;
                        let next = sc::name(p.draft.0[if i == from { to } else { from }]);
                        if key.len() + next.len() > 16 {
                            format!("→ {next}")
                        } else {
                            format!("{key} → {next}")
                        }
                    } else if active {
                        fill = 0x153e47;
                        ink = CYAN;
                        "Нажмите клавишу".into()
                    } else if key.is_empty() {
                        ink = MUTED;
                        "Назначить".into()
                    } else {
                        ink = CYAN;
                        fill = 0x15303d;
                        key
                    }
                }
                C::Clear(i) => {
                    ink = if p.draft.0[i] == 0 {
                        0x78819e
                    } else {
                        0xffacb9
                    };
                    "Убрать".into()
                }
                C::Cancel if searching => "К назначениям".into(),
                C::Undo => {
                    if !p.can_undo() {
                        ink = MUTED;
                    }
                    "Шаг назад".into()
                }
                C::Find if searching => {
                    let count = p.match_count();
                    let pos = if count == 0 { 0 } else { p.cursor + 1 };
                    let skip = p.query.chars().count().saturating_sub(18);
                    let tail: String = p.query.chars().skip(skip).collect();
                    format!("{tail}│     {pos}/{count}")
                }
                C::Find => sc::search_hint(&app.keys).into(),
                C::OpenData => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Открыть данные".into()
                }
                C::OpenPreparation => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Параметры подготовки…".into()
                }
                C::OpenMidiImport => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Импорт MIDI…".into()
                }
                C::OpenKeyboardTiming => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Тайминги клавиш…".into()
                }
                C::OpenAppearance => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Масштаб текста…".into()
                }
                C::OpenPlayback => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Повтор прослушивания…".into()
                }
                C::OpenUpdates => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Обновления…".into()
                }
                C::OpenDiagnostics => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Диагностика и отчёт…".into()
                }
                C::OpenHelp => "Помощь…".into(),
                C::OpenAudioDiagnostics => {
                    ink = CYAN;
                    fill = 0x15303d;
                    "Проверка звучания…".into()
                }
                C::OpenDestination(destination) => {
                    if crate::win::shortcuts::navigation::requirement(app, destination).is_none() {
                        ink = CYAN;
                        fill = 0x15303d;
                    } else {
                        ink = MUTED;
                    }
                    format!("Открыть: {}", destination.info().title)
                }
                C::ClearSearch => "Очистить запрос".into(),
                C::CloseSearch => "Закрыть поиск".into(),
                C::OpenRehearsal => {
                    if crate::win::rehearsal::search_requirement(app).is_none() {
                        ink = CYAN;
                        fill = 0x15303d;
                    } else {
                        ink = MUTED;
                    }
                    sc::REHEARSAL_TITLE.into()
                }
                C::Reset => "По умолчанию".into(),
                C::Extended => "Расширенные".into(),
                C::Empty => {
                    ink = 0xffacb9;
                    "Убрать все".into()
                }
                C::ConfirmEmpty => "Убрать из черновика".into(),
                C::KeepEmpty => "Оставить назначения".into(),
                C::Cancel => "Отмена".into(),
                C::Swap => {
                    ink = BG;
                    fill = CYAN;
                    "Поменять местами  Enter".into()
                }
                C::Keep => "Оставить как есть  Esc".into(),
                C::Save => {
                    ink = BG;
                    fill = CYAN;
                    "Сохранить".into()
                }
            };
            if let C::Bind(i) = c
                && i > 0
                && ACTIONS[i - 1].group == p.group
                && p.rehearsal_match().is_none()
                && p.selected_destination().is_none()
            {
                self.bar(275, y - 4, w - 626, 1, 0x191c32);
            }
            if hot || focus {
                self.round(
                    x - 2,
                    y - 2,
                    bw + 4,
                    bh + 4,
                    10,
                    if focus { PURPLE } else { BORDER },
                );
            }
            self.round(x, y, bw, bh, 9, fill);
            if let C::Group(i) = c {
                let (assigned, total) = counts[i];
                if p.group == i {
                    self.round(x + 5, y + 5, 3, bh - 10, 2, CYAN);
                }
                self.label((x + 13, y + bh / 2, bw - 56), &title, 14, 700, ink, 0);
                self.label(
                    (x + bw - 42, y + bh / 2, 33),
                    &format!("{assigned}/{total}"),
                    13,
                    600,
                    if assigned == 0 && p.group != i {
                        0x858fb4
                    } else {
                        ink
                    },
                    2,
                );
            } else {
                self.label(
                    (x, y + bh / 2, bw),
                    &title,
                    if step < 43 { 13 } else { 14 },
                    700,
                    ink,
                    1,
                );
            }
        }
        if p.group == 0 && p.swap.is_none() && !searching {
            for (_, x, bw, txt) in self.layout.quick(app) {
                let y = 118 + 6 * step;
                self.round(x, y, bw, 34, 9, 0x26233e);
                self.label((x, y + 17, bw), &txt, 13, 700, 0xd7c9ff, 1);
            }
        }
        if p.group == sc::ACAPELLA_GROUP && (!searching || !p.matches.is_empty()) {
            let y = 118 + 3 * step + 18;
            self.label(
                (275, y, w - 319),
                "В окне «Подготовить к игре» · сохранённая композиция.",
                12,
                600,
                MUTED,
                0,
            );
            self.label(
                (275, y + 20, w - 319),
                "Переходы доступны после окончания текущей работы.",
                12,
                400,
                MUTED,
                0,
            );
        }
        if p.group == sc::DATA_GROUP && !searching && p.swap.is_none() {
            self.label(
                (275, 118 + step + 12, w - 319),
                "Объём профиля и очистка выбранного кэша.",
                13,
                400,
                MUTED,
                0,
            );
        }
        let info = if p.group == sc::CATALOG_GROUP && p.listening.is_none() && p.notice.is_empty() {
            "Ctrl+Enter — открыть каталог     ·     Enter — назначить клавишу     ·     Esc — назад"
        } else if !p.notice.is_empty() {
            p.notice.as_str()
        } else if searching {
            "↑ ↓ — результаты     ·     Enter — открыть выбранное     ·     Esc — выйти из поиска"
        } else if p.listening.is_some_and(|i| ACTIONS[i].scope == sc::TEXT) {
            "F1–F24 или Ctrl с буквой, цифрой, Enter или F1–F24.  Del — убрать, Esc — отменить."
        } else if p.listening.is_some() {
            "F1–F24, буквы, цифры или Ctrl с клавишей.  Del — убрать, Esc — отменить."
        } else if p.draft == app.keys {
            "Enter — назначить     ·     Del — убрать     ·     ← → разделы     ·     Esc — выйти"
        } else {
            "Есть несохранённые изменения. Нажмите «Сохранить» или выберите «Отмена»."
        };
        self.label(
            (36, h - 88, w - 72),
            info,
            14,
            600,
            if p.notice.is_empty() { MUTED } else { 0xffb7a1 },
            0,
        );
    }
    fn shortcut_confirmation(&mut self, p: &Editor) {
        let (w, h) = (self.layout.w, self.layout.h);
        let empty = p.confirming_empty();
        self.label(
            (36, 88, w - 72),
            if empty {
                "Убрать все назначения?"
            } else {
                "Поменять назначения местами?"
            },
            20,
            700,
            WHITE,
            0,
        );
        for (index, line) in p.confirmation_lines().iter().enumerate() {
            self.label(
                (36, 142 + index as i32 * 28, w - 72),
                line,
                14,
                500,
                MUTED,
                0,
            );
        }
        self.label(
            (36, h - 88, w - 72),
            "Tab — выбрать действие · Enter — подтвердить выбор · Esc — оставить прежнее",
            13,
            500,
            MUTED,
            0,
        );
        for Area(control, x, y, width, height) in self.layout.shortcut_controls(p) {
            if p.focus == control || p.hover == Some(control) {
                self.round(
                    x - 2,
                    y - 2,
                    width + 4,
                    height + 4,
                    10,
                    if p.focus == control { PURPLE } else { BORDER },
                );
            }
            let confirm = matches!(control, C::ConfirmEmpty | C::Swap);
            self.round(x, y, width, height, 9, if confirm { CYAN } else { SURFACE });
            self.label(
                (x, y + height / 2, width),
                match control {
                    C::ConfirmEmpty => "Убрать из черновика",
                    C::Swap => "Поменять местами",
                    _ => "Оставить назначения",
                },
                14,
                700,
                if confirm { BG } else { WHITE },
                1,
            );
        }
    }
    pub(super) fn tools(&mut self, app: &App, cy: i32) {
        for (id, x, width, name) in self.layout.tools(app) {
            let focus = app.placement.editing() && app.desktop.hud_focus == Some(id)
                || matches!(
                    (id, app.focus),
                    (0x804, Some(4)) | (sc::FILE, Some(5)) | (0x48, Some(6))
                );
            if focus {
                self.round(x - 2, cy - 19, width + 4, 38, 12, PURPLE);
            }
            self.round(
                x,
                cy - 17,
                width,
                34,
                10,
                if id == 0x804 { 0x2b2649 } else { 0x182437 },
            );
            self.label(
                (x, cy, width),
                name,
                14,
                700,
                if id == 0x804 { 0xd4c5ff } else { CYAN },
                1,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_search_primary_secondary_and_return_controls_do_not_overlap() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 120),
            (1366, 768, 144),
            (1920, 1080, 192),
        ] {
            let mut layout = Layout::new(w, h, dpi);
            layout.workspace = true;
            layout.offset = if layout.w >= 1160 && layout.h >= 680 {
                184
            } else {
                0
            };
            layout.w -= layout.offset;
            let mut editor = Editor::new(sc::Bindings::extended());
            editor.find();
            for destination in sc::DESTINATIONS {
                assert!(editor.replace_query(destination.title));
                for _ in 0..editor.match_count() {
                    if editor.selected_destination() == Some(destination.destination) {
                        break;
                    }
                    editor.cycle(false);
                }
                assert_eq!(editor.selected_destination(), Some(destination.destination));
                let areas = layout.shortcut_controls(&editor);
                assert_eq!(
                    areas
                        .iter()
                        .filter(|area| matches!(area.0, C::OpenDestination(_)))
                        .count(),
                    1
                );
                for control in [C::ClearSearch, C::CloseSearch, C::Cancel] {
                    assert_eq!(areas.iter().filter(|area| area.0 == control).count(), 1);
                }
                for (i, &Area(control, x, y, width, height)) in areas.iter().enumerate() {
                    assert!(x >= 0 && y >= 64 && width > 0 && height >= 24);
                    assert!(x + width <= layout.w && y + height <= layout.h);
                    assert_eq!(
                        layout.shortcut_hit(
                            &editor,
                            layout.xpx(x + width / 2),
                            layout.px(y + height / 2)
                        ),
                        Some(control)
                    );
                    for &Area(_, left, top, other_width, other_height) in &areas[i + 1..] {
                        assert!(
                            x + width <= left
                                || left + other_width <= x
                                || y + height <= top
                                || top + other_height <= y
                        );
                    }
                    for (top, bottom) in [(128, 152), (229, 249), (256, 276), (284, 304)] {
                        assert!(x + width <= 275 || y + height <= top || y >= bottom);
                    }
                }
            }
        }
    }

    #[test]
    fn rehearsal_search_keeps_open_binding_and_explanation_disjoint_at_every_size() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (880, 520, 120),
            (1366, 768, 96),
            (1366, 768, 120),
            (1920, 1080, 144),
            (2560, 1440, 192),
        ] {
            let mut layout = Layout::new(w, h, dpi);
            layout.workspace = true;
            layout.offset = if layout.w >= 1160 && layout.h >= 680 {
                184
            } else {
                0
            };
            layout.w -= layout.offset;
            let mut editor = Editor::new(sc::Bindings::default());
            editor.find();
            for query in ["педаль", "дубль"] {
                assert!(editor.replace_query(query));
                for _ in 0..editor.match_count() {
                    let row = editor.rehearsal_match().unwrap();
                    let areas = layout.shortcut_controls(&editor);
                    assert_eq!(areas.iter().filter(|a| a.0 == C::OpenRehearsal).count(), 1);
                    assert_eq!(
                        areas.iter().filter(|a| matches!(a.0, C::Bind(_))).count(),
                        1
                    );
                    assert!(areas.iter().any(|a| a.0 == C::Bind(row)));
                    for (i, &Area(control, x, y, width, height)) in areas.iter().enumerate() {
                        assert!(x >= 0 && y >= 64 && width > 0 && height >= 24);
                        assert!(x + width <= layout.w && y + height <= layout.h);
                        assert_eq!(
                            layout.shortcut_hit(
                                &editor,
                                layout.xpx(x + width / 2),
                                layout.px(y + height / 2)
                            ),
                            Some(control),
                        );
                        for &Area(_, left, top, other_width, other_height) in &areas[i + 1..] {
                            assert!(
                                x + width <= left
                                    || left + other_width <= x
                                    || y + height <= top
                                    || top + other_height <= y,
                                "overlapping rehearsal search controls: {w}x{h}/{dpi}",
                            );
                        }
                        // The result title, route and current requirement are
                        // painted at these same centers above the binding row.
                        for (top, bottom) in [(128, 152), (229, 249), (256, 276)] {
                            assert!(x + width <= 275 || y + height <= top || y >= bottom);
                        }
                    }
                    editor.cycle(false);
                }
                editor.input('ж');
                assert!(editor.rehearsal_match().is_none());
                assert!(
                    !layout
                        .shortcut_controls(&editor)
                        .iter()
                        .any(|a| a.0 == C::OpenRehearsal)
                );
            }
        }
    }

    #[test]
    fn r2_help_is_visible_below_the_common_header_with_a_real_hit_target() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1280, 720, 96),
            (1920, 1080, 144),
        ] {
            let mut layout = Layout::new(w, h, dpi);
            layout.workspace = true;
            layout.offset = if layout.w < 1160 || layout.h < 680 {
                0
            } else {
                184
            };
            layout.w -= layout.offset;
            let panel = Editor::new(sc::Bindings::default());
            let areas = layout.shortcut_controls(&panel);
            let &Area(_, x, y, width, height) = areas.iter().find(|a| a.0 == C::OpenHelp).unwrap();
            assert!(y >= 64 && x + width <= layout.w);
            assert_eq!(
                layout.shortcut_hit(&panel, layout.xpx(x + width / 2), layout.px(y + height / 2)),
                Some(C::OpenHelp)
            );
            for &Area(c, left, top, bw, bh) in &areas {
                if c != C::OpenHelp {
                    assert!(
                        x + width <= left || left + bw <= x || y + height <= top || top + bh <= y
                    );
                }
            }
        }
    }

    #[test]
    fn named_setting_search_has_one_visible_destination_without_hidden_binding_actions() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1280, 720, 96),
            (1280, 720, 144),
            (1920, 1080, 192),
            (2560, 1440, 192),
        ] {
            let layout = Layout::new(w, h, dpi);
            let mut panel = Editor::new(sc::Bindings::default());
            for query in [
                "масштаб текст",
                "импорт октава",
                "ручные интервалы",
                "надежный темп",
                "явный выбор кэша",
                "обновления",
            ] {
                panel.find();
                for c in query.chars() {
                    panel.input(c);
                }
                let target = panel.selected_setting().unwrap().control;
                let areas = layout.shortcut_controls(&panel);
                assert_eq!(areas.iter().filter(|a| a.0 == target).count(), 1);
                for (i, &Area(c, x, y, width, height)) in areas.iter().enumerate() {
                    assert!(
                        matches!(
                            c,
                            C::Group(_) | C::Find | C::Cancel | C::ClearSearch | C::CloseSearch
                        ) || c == target
                    );
                    assert!(x >= 0 && y >= 0 && x + width <= layout.w && y + height <= layout.h);
                    assert_eq!(
                        layout.shortcut_hit(
                            &panel,
                            layout.px(x + width / 2),
                            layout.px(y + height / 2)
                        ),
                        Some(c)
                    );
                    for &Area(_, left, top, bw, bh) in &areas[i + 1..] {
                        assert!(
                            x + width <= left
                                || left + bw <= x
                                || y + height <= top
                                || top + bh <= y,
                            "overlapping search controls at {w}x{h}/{dpi}"
                        );
                    }
                }
                panel.input('ж');
                assert_eq!(panel.match_count(), 0);
                assert!(layout.shortcut_controls(&panel).iter().all(|a| matches!(
                    a.0,
                    C::Group(_) | C::Find | C::Cancel | C::ClearSearch | C::CloseSearch
                )));
            }
        }
    }

    #[test]
    fn every_group_is_reachable_above_the_footer_at_each_size() {
        for (w, h, dpi) in [
            (850, 500, 96),
            (880, 520, 96),
            (1280, 720, 96),
            (1280, 720, 144),
            (1920, 1080, 192),
            (2560, 1440, 192),
        ] {
            let layout = Layout::new(w, h, dpi);
            let mut panel = Editor::new(sc::Bindings::extended());
            for i in 0..GROUPS.len() {
                panel.select(i);
                let areas = layout.shortcut_controls(&panel);
                assert!(areas.iter().any(|area| area.0 == C::Group(i)));
                assert_eq!(
                    areas
                        .iter()
                        .filter(|area| matches!(area.0, C::Group(_)))
                        .count(),
                    sc::VISIBLE_GROUPS
                );
                for &Area(c, x, y, width, height) in &areas {
                    if matches!(c, C::Group(_) | C::Bind(_) | C::Clear(_)) {
                        assert!(y >= 116 && y + height <= layout.h - 99);
                        assert!(height >= 24);
                    }
                    assert_eq!(
                        layout.shortcut_hit(
                            &panel,
                            layout.px(x + width / 2),
                            layout.px(y + height / 2)
                        ),
                        Some(c)
                    );
                }
            }
        }
    }
}
