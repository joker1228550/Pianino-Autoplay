//! One geometry for painting and mouse input in the Majestic review.
mod acapella;
mod changes;
use super::*;
use crate::win::game::{INSPECT, SUSTAIN, TAILS, acapella as p09};
use crate::win::manual::ENTRY;
use pianino_assist::majestic::Clock;
use pianino_midi::{Project, Song};
const GOLD: u32 = 0xffcb87;
const PINK: u32 = 0xff99ae;

// The source may already have lost unsafe repeats on import. Keep that
// count separate from the old subdivisions removed by this review.
fn repeat_note(project: &Project, restored: usize) -> Option<(String, u32)> {
    let sheet = project.sheet();
    if sheet.is_some_and(|s| s.sustain_invalid) {
        return Some((
            "Разметка 3.17.9 устарела. Все нажатия считаются ручными.".into(),
            GOLD,
        ));
    }
    let removed = sheet.map_or(0, |s| s.sustain_removed);
    let origin = match sheet.and_then(|s| s.sustain.as_ref()) {
        Some(plan) if plan.unmarked => "3.17.8   ·   Сверено с MIDI",
        _ if removed > 0 => "3.17.9",
        Some(_) => "3.17.9   ·   Метки проверены",
        None if restored > 0 => "Метки MIDI",
        None => return None,
    };
    if !project.edits().is_empty() {
        return Some((
            format!("{origin}   ·   Есть правки. При подготовке все нажатия считаются ручными."),
            GOLD,
        ));
    }
    let counts = if removed > 0 {
        format!("Убрано повторов при открытии  {removed}   ·   При подготовке  {restored}")
    } else {
        format!("Пересчитано автоповторов  {restored}")
    };
    Some((
        format!("{origin}   ·   {counts}   ·   Ручные нажатия защищены"),
        CYAN,
    ))
}

#[derive(Clone, Copy)]
pub(super) struct Button(pub usize, pub i32, pub i32, pub i32, pub i32);
impl Button {
    fn hit(self, x: i32, y: i32) -> bool {
        (self.1..self.1 + self.3).contains(&x) && (self.2..self.2 + self.4).contains(&y)
    }
}
pub(crate) struct ReviewAction {
    pub(crate) key: usize,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) bounds: crate::accessibility::Bounds,
    pub(crate) enabled: bool,
}

impl Layout {
    /// The normal Studio's primary actions share one visible row. The
    /// minimum logical width is 850; no actions hide in a menu or overlap.
    /// Keep the legacy adaptation route separate from performance setup.
    pub(super) fn studio_nav_button(&self, slot: usize) -> Button {
        if self.r2 {
            let base = [116, 90, 84, 84, 68, 56, 70];
            let extra = ((self.w - self.studio_offset() - 80 - 592).max(0) / 7).min(64);
            let x = self.studio_offset()
                + 48
                + base[..slot].iter().sum::<i32>()
                + slot as i32 * (4 + extra);
            return Button(slot, x, self.studio_top() + 9, base[slot] + extra, 32);
        }
        let widths = [160, 112, 104, 112, 78, 70, 82];
        let extra = ((self.w - 850).max(0) / 7).min(64);
        let x = 48 + widths[..slot].iter().sum::<i32>() + slot as i32 * (6 + extra);
        let top = if self.h < 680 { 149 } else { 170 };
        Button(slot, x, top + 9, widths[slot] + extra, 34)
    }
    fn game_entry(&self, _app: &App) -> Button {
        self.studio_nav_button(1)
    }
    pub(super) fn compose_button(&self, _app: &App) -> Button {
        self.studio_nav_button(4)
    }
    pub fn compose_hit(&self, app: &App, x: i32, y: i32) -> bool {
        if self.workspace {
            return false;
        }
        let (x, y) = self.logical_point(x, y);
        app.practice.is_none() && self.compose_button(app).hit(x, y)
    }
    pub(crate) fn accessible_game_entry(&self, app: &App) -> crate::accessibility::Bounds {
        let Button(_, x, y, w, h) = self.game_entry(app);
        self.accessible_rect(x, y, w, h)
    }
    pub(crate) fn performance_hit(&self, app: &App, x: i32, y: i32) -> bool {
        if self.workspace {
            return false;
        }
        let (x, y) = self.logical_point(x, y);
        crate::win::game::entry_available(app) && self.studio_nav_button(0).hit(x, y)
    }
    pub(crate) fn accessible_performance_entry(&self) -> crate::accessibility::Bounds {
        let Button(_, x, y, w, h) = self.studio_nav_button(0);
        self.accessible_rect(x, y, w, h)
    }
    pub(super) fn assist_button_rect(&self, practice: bool) -> Button {
        if practice {
            Button(
                2,
                48 + self.studio_offset(),
                self.studio_top() + 9,
                if self.r2 && self.w < 1050 { 144 } else { 164 },
                34,
            )
        } else {
            self.studio_nav_button(2)
        }
    }
    fn assist_button(&self, app: &App) -> Button {
        self.assist_button_rect(app.practice.is_some())
    }
    pub(crate) fn assist_hit(&self, app: &App, x: i32, y: i32) -> bool {
        if self.workspace {
            return false;
        }
        let (x, y) = self.logical_point(x, y);
        crate::win::game::assist_available(app) && self.assist_button(app).hit(x, y)
    }
    pub(crate) fn accessible_assist_entry(&self, app: &App) -> crate::accessibility::Bounds {
        let Button(_, x, y, w, h) = self.assist_button(app);
        self.accessible_rect(x, y, w, h)
    }

    pub(crate) fn accessible_game_loading(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(36, self.h / 2 - 12, self.w - 72, 24)
    }

    pub(crate) fn accessible_game_review(&self, app: &App) -> Vec<ReviewAction> {
        use crate::win::game::{ROW, SOURCE};
        let p = &app.game;
        if !p.open || p.acapella.is_some() {
            return Vec::new();
        }
        let buttons = if p.inspecting {
            let Some(changes) = p.changes.as_ref() else {
                return Vec::new();
            };
            self.navigation(changes, app.book.project.song().notes.len())
        } else {
            let mut buttons = self.game_buttons(app);
            if p.draft.is_some() && p.confirm == 0 && !p.loading() {
                buttons.extend(self.game_cards());
            }
            buttons
        };
        buttons
            .into_iter()
            .filter_map(|Button(key, x, y, w, h)| {
                let (tail, label) = if p.inspecting {
                    match key {
                        27 => ("changes.back", "Назад к сравнению"),
                        SOURCE => ("changes.source", "Открыть исходную ноту"),
                        0x41 => ("changes.before", "Прослушать исходный фрагмент"),
                        0x42 => ("changes.after", "Прослушать адаптированный фрагмент"),
                        0x20 => ("changes.pause", "Пауза или продолжение"),
                        sc::STOP => ("changes.stop", "Остановить прослушивание"),
                        0x21 => ("changes.previous", "Предыдущее изменение"),
                        0x22 => ("changes.next", "Следующее изменение"),
                        0x25 => ("changes.previous-attack", "Предыдущее нажатие"),
                        0x27 => ("changes.next-attack", "Следующее нажатие"),
                        0x26 => ("changes.up", "Предыдущая исходная нота"),
                        0x28 => ("changes.down", "Следующая исходная нота"),
                        9 => ("changes.other-source", "Другой источник общей ноты"),
                        ROW.. => {
                            let index = key - ROW;
                            let note = app.book.project.song().notes.get(index)?;
                            return Some(ReviewAction {
                                key,
                                id: format!("game.changes.note.{index}"),
                                name: format!(
                                    "Нота {}: MIDI {}, тик {}",
                                    index + 1,
                                    note.pitch,
                                    note.start_tick
                                ),
                                bounds: self.accessible_rect(x, y, w, h),
                                enabled: true,
                            });
                        }
                        _ => return None,
                    }
                } else {
                    match key {
                        27 if p.confirm != 0 => ("back", "Отмена подтверждения"),
                        27 => ("back", "Назад в Студию"),
                        13 if p.confirm == 0x53 => ("confirm", "Подтвердить сохранение копии MIDI"),
                        13 if p.confirm != 0 => ("confirm", "Подтвердить изменение темпа"),
                        13 => ("apply", "Применить адаптацию"),
                        0x53 => ("save", "Сохранить отдельный MIDI"),
                        0x52 => ("restore", "Вернуть исходную партию"),
                        sc::POLICY if p.reliable => ("policy", "Надёжный ввод"),
                        sc::POLICY => ("policy", "Обычный расчёт"),
                        0x54 if !p.timing.automatic() => {
                            ("tempo", "Ручные интервалы · исходный темп")
                        }
                        0x54 if p.slower => ("tempo", "Сохранить темп"),
                        0x54 => ("tempo", "Разрешить замедление"),
                        SUSTAIN if p.measured => {
                            ("sustain", "Звучание 2 секунды · замер владельца")
                        }
                        SUSTAIN => ("sustain", "Совместимость 3.17.9"),
                        TAILS => ("tails", "Повторы в паузах"),
                        p09::ENTRY => ("acapella", "Настроить игру и акапеллу"),
                        INSPECT => ("inspect", "Что изменилось"),
                        ENTRY => ("steps", "Репетиция по шагам"),
                        0x25 => ("previous", "Предыдущий такт"),
                        0x27 => ("next", "Следующий такт"),
                        0x20 => ("pause", "Пауза или продолжение"),
                        0x73 => ("stop", "Остановить прослушивание"),
                        0x41 => ("before", "Прослушать исходную партию"),
                        0x42 => ("after", "Прослушать адаптированную партию"),
                        _ => return None,
                    }
                };
                Some(ReviewAction {
                    key,
                    id: format!("game.{tail}"),
                    name: label.into(),
                    bounds: self.accessible_rect(x, y, w, h),
                    enabled: p.inspecting || key != 0x54 || p.timing.automatic(),
                })
            })
            .collect()
    }

    pub(crate) fn accessible_game_status(&self, app: &App) -> crate::accessibility::Bounds {
        let center = if app.game.inspecting {
            self.h - 101
        } else if app.game.draft.as_ref().is_some_and(|r| {
            r.report.acoustic.is_some()
                || repeat_note(&app.book.project, r.report.restored).is_some()
        }) {
            self.h - 95
        } else {
            self.h - 103
        };
        self.accessible_rect(36, center - 9, self.w - 72, 18)
    }

    pub(crate) fn accessible_game_acoustic(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(36, self.h - 125, self.w - 72, 18)
    }

    pub fn game_open(&self, app: &App, x: i32, y: i32) -> bool {
        if self.workspace {
            return false;
        }
        app.practice.is_none()
            && self.game_entry(app).hit(
                (x as f32 / self.scale) as i32 - self.offset,
                (y as f32 / self.scale) as i32,
            )
    }
    // Cards stay on screen for confirmation, even while their listen
    // commands are disabled. Keep painting independent of hit-testing.
    fn game_cards(&self) -> [Button; 2] {
        let center = self.w / 2;
        let top = if self.workspace { 176 } else { 134 };
        let height = self.h - top - 234;
        [
            Button(0x41, 34, top, center - 42, height),
            Button(0x42, center + 8, top, self.w - center - 42, height),
        ]
    }
    fn game_options_top(&self) -> i32 {
        if self.workspace { 122 } else { 80 }
    }
    fn game_page_buttons(&self) -> [Button; 2] {
        if self.workspace {
            [
                Button(p09::ENTRY, 34, 78, 184, 34),
                Button(INSPECT, 230, 78, 168, 34),
            ]
        } else {
            [
                Button(p09::ENTRY, 298, 15, (self.w - 655).min(184), 34),
                Button(INSPECT, self.w - 346, 15, 168, 34),
            ]
        }
    }
    // Reserve a positive roll even at 850×500 after moving the real page
    // navigation below the common header. Footer/timing rows stay put.
    fn game_card_rows(&self, Button(_, _, y, _, h): Button) -> (i32, i32, i32, i32) {
        if self.workspace {
            (y + 17, y + 35, h - 61, y + h - 13)
        } else {
            (y + 25, y + 49, h - 94, y + h - 23)
        }
    }
    fn game_buttons(&self, app: &App) -> Vec<Button> {
        let (w, h) = (self.w, self.h);
        let foot = h - 68;
        let p = &app.game;
        let mut v = vec![Button(27, 34, foot, 130, 42)];
        if p.confirm != 0 {
            v.push(Button(13, w - 250, foot, 216, 42));
            return v;
        }
        if p.loading() {
            return v;
        }
        if p.active.is_some() {
            v.push(Button(0x52, 174, foot, 155, 42))
        }
        let options_top = self.game_options_top();
        v.push(Button(0x54, w - 300, options_top, 266, 38));
        v.push(Button(sc::POLICY, w - 508, options_top, 198, 38));
        if let Some(r) = &p.draft {
            let legacy_tails = r.report.acoustic.is_none() && r.report.clock != Clock::Beats;
            v.push(Button(
                SUSTAIN,
                w - 746,
                options_top,
                if legacy_tails { 92 } else { 228 },
                38,
            ));
            if legacy_tails {
                v.push(Button(TAILS, w - 644, options_top, 126, 38));
            }
            v.extend([
                Button(0x25, 34, h - 224, 40, 32),
                Button(0x27, 166, h - 224, 40, 32),
                Button(0x20, 220, h - 224, 144, 32),
                Button(0x73, 374, h - 224, 108, 32),
            ]);
            let x = if p.active.is_some() {
                (w - 575).max(336)
            } else {
                w - 575
            };
            v.extend(self.game_page_buttons());
            v.push(Button(ENTRY, x, foot, w - 425 - x, 42));
            if r.report.playable() {
                v.extend([
                    Button(0x53, w - 415, foot, 176, 42),
                    Button(13, w - 227, foot, 193, 42),
                ])
            }
        }
        v
    }
    pub fn game_hit(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        if let Some(panel) = &app.game.acapella {
            return self
                .p09_current_hit(panel, x, y)
                .filter(|&key| panel.button_enabled(key));
        }
        if app.game.inspecting {
            return self.change_hit(
                app.game.changes.as_ref()?,
                app.book.project.song().notes.len(),
                x,
                y,
            );
        }
        let cards = self
            .game_cards()
            .into_iter()
            .filter(|_| app.game.draft.is_some() && app.game.confirm == 0);
        self.game_buttons(app)
            .into_iter()
            .filter(|b| b.0 != 0x54 || app.game.timing.automatic())
            .chain(cards)
            .find(|b| {
                b.hit(
                    (x as f32 / self.scale) as i32 - self.offset,
                    (y as f32 / self.scale) as i32,
                )
            })
            .map(|b| b.0)
    }
}

impl Canvas<'_> {
    fn studio_nav_label(&mut self, slot: usize, label: &str, focus: bool, primary: bool) {
        let Button(_, x, y, w, h) = self.layout.studio_nav_button(slot);
        if focus {
            self.round(x - 2, y - 2, w + 4, h + 4, 10, PURPLE);
        }
        self.cta(x, y, w, h, primary);
        self.label_as(
            if primary {
                Role::SelectionText
            } else {
                Role::ButtonText
            },
            (x + 4, y + h / 2, w - 8),
            label,
            (13, 700),
            if primary { BG } else { WHITE },
            1,
        );
    }
    pub(super) fn composition_entry(&mut self, app: &App, _top: i32) {
        self.studio_nav_label(4, "+ Новая", app.focus == Some(7), false);
    }
    pub(super) fn game_entry(&mut self, app: &App, _top: i32) {
        self.studio_nav_label(
            1,
            "Адаптация",
            app.focus == Some(crate::win::game::ENTRY_FOCUS),
            false,
        );
    }
    pub(super) fn performance_entry(&mut self, app: &App) {
        self.studio_nav_label(
            0,
            "Majestic / MP3",
            app.focus == Some(crate::win::game::SETUP_FOCUS),
            true,
        );
    }
    pub(super) fn assist_entry(&mut self, app: &App) {
        self.studio_nav_label(
            2,
            "Assist (ПК)",
            app.focus == Some(crate::win::game::ASSIST_FOCUS),
            false,
        );
    }
    pub(super) fn preview_exit(&mut self, app: &App, _top: i32) {
        // Local Assist keeps its existing toolbar and note area; a separate
        // explicit return replaces the otherwise unused left heading.
        let Button(_, x, y, width, height) = self.layout.assist_button(app);
        self.cta(x, y, width, height, false);
        if app.focus == Some(crate::win::game::ASSIST_FOCUS) {
            self.round(x - 2, y - 2, width + 4, height + 4, 10, PURPLE);
            self.cta(x, y, width, height, false);
        }
        self.label(
            (x + 4, y + height / 2, width - 8),
            "Выйти из Assist",
            13,
            700,
            WHITE,
            1,
        );
    }
    fn game_music(&mut self, b: Button, song: &Song, app: &App) {
        let Button(key, x, y, w, h) = b;
        let (heading, roll_top, roll_height, footer) = self.layout.game_card_rows(b);
        let second = key == 0x42;
        let p = &app.game;
        let r = p.draft.as_ref().unwrap();
        let active = p.side == key - 0x40 && p.phase.busy();
        let c = if second { CYAN } else { 0xc3a7ff };
        self.panel(x, y, w, h, c);
        if p.review_focus == Some(key) {
            self.round(x - 2, y - 2, w + 4, h + 4, 12, WHITE);
            self.panel(x, y, w, h, c);
        }
        self.round(
            x + 16,
            heading - 13,
            30,
            27,
            8,
            if active { c } else { mix(SURFACE, c, 1, 6) },
        );
        self.label(
            (x + 16, heading, 30),
            if second { "B" } else { "A" },
            15,
            700,
            if active { BG } else { c },
            1,
        );
        self.label(
            (x + 58, heading, w - 170),
            if second {
                "Для Majestic"
            } else {
                "До подготовки"
            },
            17,
            700,
            WHITE,
            0,
        );
        self.label(
            (x + w - 103, heading, 85),
            &format!("{}%", if second { r.report.speed } else { 100 }),
            18,
            700,
            c,
            2,
        );
        let x0 = x + 19;
        let y0 = roll_top;
        let width = w - 38;
        let height = roll_height;
        let first = p.anchor;
        let end = app
            .book
            .project
            .song()
            .duration_ticks
            .max(r.song.duration_ticks);
        let last = (first + u64::from(song.ppq) * 32).min(end).max(first + 1);
        // Use a shared section, including the same measure after slowing.
        // A short burst with long trailing silence needs a closer view.
        let last = if first == 0 && song.notes.len() <= 128 {
            let audible = app
                .book
                .project
                .song()
                .notes
                .iter()
                .chain(&r.song.notes)
                .map(|n| n.end_tick)
                .max()
                .unwrap_or(last);
            last.min(audible.saturating_add(audible / 8).max(1))
        } else {
            last
        };
        for line in 0..=4 {
            self.bar(x0, y0 + line * height / 4, width, 1, 0x282945)
        }
        for line in 0..=8 {
            self.bar(x0 + line * width / 8, y0, 1, height, 0x282945)
        }
        let px = |t: u64| {
            x0 + ((t.clamp(first, last) - first) as u128 * width as u128 / u128::from(last - first))
                as i32
        };
        for (i, n) in song
            .notes
            .iter()
            .enumerate()
            .take_while(|(_, n)| n.start_tick < last)
            .filter(|(_, n)| n.end_tick > first)
            .take(1200)
        {
            let start = px(n.start_tick);
            let len = (px(n.end_tick) - start - 2).max(2).min(x0 + width - start);
            let yy = y0 + (108 - i32::from(n.pitch)).clamp(0, 88) * (height - 4) / 88;
            let col = if second && r.generated[i] {
                GOLD
            } else if n.channel == 9 {
                MUTED
            } else {
                c
            };
            let stripe = if song.notes.len() <= 64 && song.notes.iter().all(|m| m.pitch == n.pitch)
            {
                14
            } else {
                4
            };
            self.round(
                start,
                (yy - (stripe - 4) / 2).clamp(y0, y0 + height - stripe),
                len,
                stripe,
                2,
                col,
            );
        }
        self.label(
            (x + 18, footer, w / 2),
            &format!(
                "{} нот   /   {}",
                song.notes.len(),
                mmss(song.duration_us * u64::from(RATE) / 1_000_000)
            ),
            14,
            600,
            MUTED,
            0,
        );
        if p.confirm != 0 {
            let late = if second {
                r.report.after.worst_us()
            } else {
                r.report.before.worst_us()
            };
            self.label(
                (x + w / 2 - 20, footer, w / 2 + 2),
                &format!("Опоздание {:.1} мс", late as f64 / 1e3),
                14,
                700,
                if late > 90_000 { PINK } else { CYAN },
                2,
            );
            return;
        }
        let name = match (active, p.phase) {
            (true, Phase::Paused) => "Пауза",
            (true, _) => "Звучит",
            _ => "Слушать",
        };
        self.triangle(x + w - 118, footer, c);
        self.label((x + w - 101, footer, 83), name, 14, 700, c, 1);
    }
    pub(super) fn game(&mut self, app: &App) {
        let (w, h) = (self.layout.w, self.layout.h);
        let p = &app.game;
        if let Some(panel) = &p.acapella {
            self.acapella(panel);
            return;
        }
        if p.inspecting
            && let (Some(c), Some(r)) = (&p.changes, &p.draft)
        {
            self.changes(app, c, r);
            return;
        }
        if p.draft.is_none() || p.confirm != 0 || p.loading() {
            self.label((298, 32, w - 655), "Подготовить к игре", 17, 700, WHITE, 0);
        }
        self.label(
            (w - 174, 32, 140),
            if app.keyboard == keys::Mapping::Virtual {
                "Virtual Piano"
            } else {
                "Studio"
            },
            15,
            700,
            CYAN,
            2,
        );
        let title = match p.confirm {
            13 => "Изменение темпа",
            0x53 => "Сохранение копии",
            _ => "Сравнение партий",
        };
        let title = match app.book.project.sheet() {
            Some(s) => format!("{title}    /    Ноты {}", s.version),
            None => title.to_owned(),
        };
        let tails = p.confirm == 0 && p.draft.is_some();
        let title = if !self.layout.workspace && tails && w < 1130 {
            "Ноты"
        } else {
            &title
        };
        let title_pos = if self.layout.workspace {
            if tails && !p.loading() {
                (414, 95, w - 448)
            } else {
                (36, 95, w - 72)
            }
        } else {
            (36, 99, if tails { w - 790 } else { w - 552 })
        };
        self.label(
            title_pos,
            title,
            if w < 1000 { 17 } else { 22 },
            700,
            WHITE,
            0,
        );
        let mut status = String::new();
        let mut color = MUTED;
        let mut status_y = h - 103;
        if let Some(review) = &p.draft {
            let r = &review.report;
            let [before, after] = self.layout.game_cards();
            self.game_music(before, app.book.project.song(), app);
            self.game_music(after, &review.song, app);
            if p.confirm != 0 {
                let message = if r.speed != 100 {
                    format!(
                        "Темп   100%   →   {}%      /      Расчётное опоздание   {:.1} мс   →   {:.1} мс",
                        r.speed,
                        r.before.worst_us() as f64 / 1000.,
                        r.after.worst_us() as f64 / 1000.
                    )
                } else {
                    "Одна дорожка фортепиано без ударных, педали и смены инструментов".into()
                };
                self.label((36, h - 208, w - 72), &message, 15, 600, WHITE, 0);
            } else {
                let frame = app
                    .book
                    .project
                    .song()
                    .tempo_map
                    .tick_to_frame(p.anchor, RATE)
                    .unwrap_or_default();
                self.label(
                    (75, h - 208, 90),
                    &crate::desk::time(frame),
                    14,
                    600,
                    WHITE,
                    1,
                );
                if !r.after.choice.automatic() {
                    self.label(
                        (495, h - 217, w - 532),
                        &format!(
                            "Ручной · нажатие {} · Shift {} мс",
                            r.after.hold_ms, r.after.modifier_lead_ms
                        ),
                        12,
                        600,
                        GOLD,
                        2,
                    );
                    self.label(
                        (495, h - 198, w - 532),
                        &format!(
                            "Группа {} · пауза {} · повтор {} мс",
                            r.after.max_notes_per_burst, r.after.burst_gap_ms, r.after.key_gap_ms
                        ),
                        12,
                        600,
                        GOLD,
                        2,
                    );
                } else {
                    self.label(
                        (495, h - 208, w - 532),
                        &if let Some(profile) =
                            app.book.project.sheet().and_then(|s| s.profile.as_ref())
                        {
                            format!(
                                "{}   ·   Удержание {} мс   ·   Повтор {} мс   ·   Shift {} мс",
                                profile.name,
                                r.after.hold_ms,
                                r.after.key_gap_ms,
                                r.after.modifier_lead_ms
                            )
                        } else if r.added > 0 {
                            "Золотым отмечены повторы".into()
                        } else {
                            "Сравнение с одной позиции".into()
                        },
                        13,
                        600,
                        GOLD,
                        2,
                    );
                }
            }
            // Leave the timing, error or confirmation line visible even
            // when provenance needs a second line in the compact layout.
            let note = repeat_note(&app.book.project, r.restored);
            let repeats = if note.is_some() {
                "Новые повторы"
            } else {
                "Повторы"
            };
            if let Some(acoustic) = r.acoustic {
                self.label(
                    (36, h - 116, w - 72),
                    &acoustic.label(),
                    13,
                    600,
                    if acoustic.uncovered_notes == 0 {
                        CYAN
                    } else {
                        GOLD
                    },
                    0,
                );
                status_y = h - 95;
            } else if let Some((text, tint)) = &note {
                self.label((36, h - 116, w - 72), text, 13, 600, *tint, 0);
                status_y = h - 95;
            }
            let col = (w - 68) / 4;
            let cells = [
                ("Смена октавы", r.folded),
                ("Объединено", r.merged),
                (repeats, r.added),
                ("Убрано ударных", r.drums),
            ];
            self.round(34, h - 180, w - 68, 51, 12, 0x171932);
            for (i, (label, count)) in cells.iter().enumerate() {
                let left = 34 + i as i32 * col;
                if i > 0 {
                    self.bar(left, h - 165, 1, 21, 0x343855)
                }
                self.label((left + 15, h - 155, col - 65), label, 14, 600, MUTED, 0);
                self.label(
                    (left + col - 65, h - 155, 51),
                    &count.to_string(),
                    16,
                    700,
                    if i == 2 { GOLD } else { WHITE },
                    2,
                );
            }
            let late = r.after.worst_us() as f64 / 1000.;
            if !r.playable() {
                color = PINK;
                status = if r.unavailable + r.after.collisions > 0 {
                    "Есть недоступные ноты или совпадающие назначения. Проверьте раскладку.".into()
                } else if !r.after.choice.automatic() {
                    format!(
                        "Ручные интервалы не помещаются в исходный темп: {late:.1} мс. Измените интервалы для новой подготовки."
                    )
                } else if r.after.dispatch_checked && r.after.dispatch_us > r.after.late_us {
                    format!(
                        "На {:.2} с   ·   По плану {:.1} мс, с учётом таймера {late:.1} мс. {}",
                        review.song.notes[r.after.peak_index].start_us as f64 / 1e6,
                        r.after.late_us as f64 / 1000.,
                        if p.slower {
                            "Измените ноты."
                        } else {
                            "Разрешите замедление."
                        }
                    )
                } else if p.slower {
                    "Даже при замедлении партии не хватает времени между нажатиями.".into()
                } else {
                    format!(
                        "Перегрузка на {:.1} с  ·  опоздание {late:.1} мс. Разрешите замедление или измените ноты.",
                        review.song.notes[r.after.peak_index].start_us as f64 / 1e6
                    )
                };
            } else if r.speed < 100 {
                color = GOLD;
                status = format!(
                    "Предложен темп {}%   /   Максимальное опоздание по плану снизилось с {:.1} до {late:.1} мс",
                    r.speed,
                    r.before.worst_us() as f64 / 1000.
                );
            } else if r.dense + r.skipped_conflict > 0 && !r.rejected {
                status = format!(
                    "Пропуски повторов   /   Плотные места: {}   /   Конфликты: {}   /   Исходные нажатия сохранены",
                    r.dense, r.skipped_conflict
                );
            } else if r.rejected || r.grid_limited {
                status = "Дополнительные повторы ограничены. Приоритет у исходных нот.".into();
            } else if r.acoustic.is_some() {
                status = note.map_or_else(
                    || {
                        "Повторы по 2 с в реальном времени. Неполные остатки не продлеваются."
                            .into()
                    },
                    |(text, _)| text,
                );
            } else if r.clock == Clock::Tails {
                status="Длинные ноты в паузах звучат повторно. Между нажатиями одной ноты не менее 2 с.".into();
            } else if r.clock == Clock::Onsets {
                status="Для длинных нот используются начала других нот. В паузах можно добавить повторные нажатия.".into();
            } else {
                status = format!(
                    "Темп сохранён   /   Конфликты клавиш: {}   /   Опоздание по плану: {late:.1} мс   /   Сдвинуто: {}",
                    r.after.conflicts, r.shifted
                );
            }
            if p.confirm != 0 {
                color = GOLD;
                status = if p.confirm == 0x53 {
                    format!(
                        "Сохранить копию при темпе {}%?   {}",
                        r.speed,
                        p.target.file_name().unwrap_or_default().to_string_lossy()
                    )
                } else {
                    format!(
                        "Снизить темп до {}% для этой партии? Исходный файл сохранится без изменений.",
                        r.speed
                    )
                };
            }
        }
        if p.loading() {
            self.label(
                (36, h / 2, w - 72),
                crate::win::game::PREPARING_LABEL,
                17,
                600,
                MUTED,
                1,
            )
        }
        if !p.status.is_empty() {
            status.clone_from(&p.status);
            color = if p.error { PINK } else { CYAN }
        }
        self.label((36, status_y, w - 72), &status, 14, 600, color, 0);
        self.bar(35, h - 82, w - 70, 1, 0x2a2c47);
        for b in self.layout.game_buttons(app) {
            let Button(key, x, y, bw, bh) = b;
            let text = match key {
                27 => {
                    if p.confirm != 0 {
                        "Отмена  Esc"
                    } else {
                        "Назад  Esc"
                    }
                }
                13 => {
                    if p.confirm != 0 {
                        "Подтвердить  Enter"
                    } else {
                        "Применить  Enter"
                    }
                }
                sc::POLICY => {
                    if p.reliable {
                        "Надёжный ввод"
                    } else {
                        "Обычный расчёт"
                    }
                }
                SUSTAIN if p.measured => "Звучание 2 с · замер",
                SUSTAIN => "3.17.9",
                TAILS
                    if p.draft
                        .as_ref()
                        .is_some_and(|r| r.report.clock == Clock::Tails) =>
                {
                    "✓ В паузах"
                }
                TAILS => "В паузах",
                INSPECT => "Что изменилось",
                p09::ENTRY => "Акапелла и запуск",
                ENTRY => "По шагам",
                0x53 => "Сохранить MIDI",
                0x52 if app.book.project.sheet().is_some() => "Вернуть ноты",
                0x52 => "Вернуть MIDI",
                0x54 => {
                    if !p.timing.automatic() {
                        "Ручной · исходный темп"
                    } else if p.slower {
                        "Сохранить темп"
                    } else {
                        "Разрешить замедление"
                    }
                }
                0x20 => {
                    if p.phase == Phase::Paused {
                        "Играть"
                    } else {
                        "Пауза"
                    }
                }
                0x73 => "Стоп",
                0x25 => "−",
                0x27 => "+",
                _ => "",
            };
            if p.review_focus == Some(key)
                || (key == TAILS && p.tail_focus)
                || (key == ENTRY && p.steps_focus)
                || (key == INSPECT && p.inspect_focus)
                || (key == p09::ENTRY && p.acapella_focus)
            {
                self.round(x - 2, y - 2, bw + 4, bh + 4, 13, WHITE);
            }
            self.cta(x, y, bw, bh, key == 13);
            self.action_label(
                (x, y + bh / 2, bw),
                &app.keys
                    .caption(sc::GAME, if key == 0x20 { sc::PAUSE } else { key }, text),
                if key == 13 {
                    BG
                } else if key == 0x54 && !p.timing.automatic() {
                    MUTED
                } else {
                    WHITE
                },
            );
        }
    }
}

#[cfg(test)]
mod studio_workflow_tests {
    use super::*;

    #[test]
    fn r2_review_navigation_and_music_clear_the_common_header_at_every_scale() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1280, 720),
            (1584, 821),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 192, 240] {
                let mut l = Layout::new(width, height, dpi);
                l.workspace = true;
                l.offset = if l.w < 1160 || l.h < 680 { 0 } else { 184 };
                l.w -= l.offset;
                let nav = l.game_page_buttons();
                assert_eq!(nav[0].0, p09::ENTRY);
                assert_eq!(nav[1].0, INSPECT);
                for b in nav {
                    assert!(b.2 >= 64 && b.2 + b.4 + 6 <= l.game_options_top());
                    assert!(b.1 >= 34 && b.1 + b.3 <= 398);
                    assert!(b.hit(b.1, b.2));
                    assert!(b.hit(b.1 + b.3 - 1, b.2 + b.4 - 1));
                    assert!(!b.hit(b.1 + b.3, b.2));
                }
                assert!(nav[0].1 + nav[0].3 + 8 <= nav[1].1);
                for b in l.game_cards() {
                    let (heading, top, height, footer) = l.game_card_rows(b);
                    assert!(l.game_options_top() + 38 + 8 <= b.2);
                    assert!(b.2 + b.4 + 8 <= l.h - 224);
                    assert!(heading - 13 >= b.2 && heading + 14 < top);
                    // A unison is drawn as a 14px stripe and clamps to this roll.
                    assert!(height >= 14 && top + height + 8 <= footer);
                    assert!(footer + 9 <= b.2 + b.4);
                }
            }
        }
    }

    #[test]
    fn primary_workflow_buttons_fit_and_do_not_overlap_at_every_scale() {
        for (width, height) in [(850, 500), (880, 520), (1024, 640), (1920, 1080)] {
            for dpi in [96, 120, 144, 192, 240] {
                let l = Layout::new(width, height, dpi);
                let buttons = (0..7)
                    .map(|slot| l.studio_nav_button(slot))
                    .collect::<Vec<_>>();
                for (i, b) in buttons.iter().enumerate() {
                    assert!(b.1 >= 48 && b.1 + b.3 <= l.w - 48);
                    assert!(b.3 > 0 && b.4 == 34);
                    assert!(b.hit(b.1 + b.3 / 2, b.2 + b.4 / 2));
                    for other in &buttons[..i] {
                        assert!(other.1 + other.3 < b.1);
                    }
                }
            }
        }
    }
}
