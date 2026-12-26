//! One measured layout serves the learning paint, pointer and accessibility
//! routes. Notes come from the current song and the selected exercise range.
use super::*;
use crate::desk::Page;
use crate::win::workspace::{LearningControl as C, LearningTab as Tab};

#[derive(Clone, Copy)]
struct Geometry {
    width: i32,
    height: i32,
    short: bool,
    tabs: i32,
    profile: i32,
    tools: i32,
    card: Rect,
    side: Option<Rect>,
}
impl Geometry {
    fn new(width: i32, height: i32) -> Self {
        let short = height < 680;
        let top = if short { 228 } else { 304 };
        let bottom = height - 84;
        let side_width = if width >= 1280 && !short { 304 } else { 0 };
        let card = Rect::new(24, top, width - 48 - side_width, bottom - top);
        Self {
            width,
            height,
            short,
            tabs: if short { 105 } else { 143 },
            profile: if short { 148 } else { 199 },
            tools: if short { 191 } else { 262 },
            card,
            side: (side_width != 0)
                .then(|| Rect::new(card.x + card.width + 16, top, side_width - 16, bottom - top)),
        }
    }
    fn row(&self, y: i32, height: i32, n: usize) -> Vec<Rect> {
        let width = self.width - 48;
        (0..n)
            .map(|i| {
                let x = 24 + width * i as i32 / n as i32;
                let end = 24 + width * (i + 1) as i32 / n as i32;
                Rect::new(x, y, end - x - if i + 1 == n { 0 } else { 7 }, height)
            })
            .collect()
    }
    fn settings(&self) -> Vec<Rect> {
        let width = self.card.width - 24;
        (0..4)
            .map(|i| {
                Rect::new(
                    self.card.x + 12 + width * i / 4,
                    self.card.y + if self.short { 31 } else { 35 },
                    width / 4 - 6,
                    32,
                )
            })
            .collect()
    }
    fn range(&self) -> Vec<Rect> {
        let x = self.card.x + 12;
        let y = self.card.y + if self.short { 69 } else { 75 };
        let choose = if self.card.width < 720 { 120 } else { 164 };
        let whole = if self.card.width < 720 { 72 } else { 132 };
        let mut out = vec![Rect::new(x, y, choose, 30)];
        for i in 0..4 {
            out.push(Rect::new(x + choose + 8 + i * 38, y, 32, 30));
        }
        out.push(Rect::new(x + choose + 166, y, whole, 30));
        out
    }
    fn notes(&self) -> [Rect; 3] {
        let whole = self.range()[5];
        let x = whole.x + whole.width + 8;
        [
            Rect::new(x, whole.y, 30, 30),
            Rect::new(x + 36, whole.y, 30, 30),
            Rect::new(
                x + 72,
                whole.y,
                self.card.x + self.card.width - 12 - x - 72,
                30,
            ),
        ]
    }
    fn transport(&self) -> Vec<Rect> {
        let y = self.height - 64;
        vec![
            Rect::new(24, y, 188, 40),
            Rect::new(222, y, 112, 40),
            Rect::new(344, y, 80, 40),
            Rect::new(434, y, 174, 40),
            Rect::new(self.width - 166, y, 34, 40),
            Rect::new(self.width - 58, y, 34, 40),
        ]
    }
    fn piano(&self) -> Rect {
        let height = if self.short { 38 } else { 76 };
        Rect::new(
            self.card.x + 12,
            self.card.y + self.card.height - height - 10,
            self.card.width - 24,
            height,
        )
    }
    fn roll(&self) -> Rect {
        let y = self.card.y + if self.short { 119 } else { 135 };
        Rect::new(
            self.card.x + 40,
            y,
            self.card.width - 56,
            (self.piano().y - y - 12).max(16),
        )
    }
}

fn viewport(app: &App) -> Option<(std::ops::Range<u64>, u64)> {
    let t = app.practice.as_ref()?;
    let d = t.desk.as_ref()?;
    let selected = d.range();
    let cursor = selected
        .start
        .saturating_add(app.frame.saturating_mul(u64::from(d.speed)) / 100);
    let window = u64::from(RATE) * 16;
    let focus = if d.page == Page::Playing {
        cursor
    } else {
        d.selected_note(&t.original)
            .map_or(selected.start, |index| t.original[index].0)
    };
    let from = focus
        .saturating_sub(u64::from(RATE) * 2)
        .max(selected.start)
        .min(selected.end.saturating_sub(window).max(selected.start));
    Some((from..selected.end.min(from.saturating_add(window)), cursor))
}

fn time_captions(g: Geometry, range: std::ops::Range<u64>) -> Vec<Caption> {
    let roll = g.roll();
    const IDS: [&str; 6] = [
        "learning.time.0",
        "learning.time.1",
        "learning.time.2",
        "learning.time.3",
        "learning.time.4",
        "learning.time.5",
    ];
    IDS.into_iter()
        .enumerate()
        .map(|(i, id)| {
            let frame = range.start
                + ((u128::from(range.end.saturating_sub(range.start)) * i as u128) / 5) as u64;
            let x = roll.x + roll.width * i as i32 / 5;
            Caption {
                id,
                rect: Rect::new(
                    (x - 36).clamp(roll.x, roll.x + roll.width - 72),
                    roll.y - 20,
                    72,
                    18,
                ),
                text: crate::desk::time(frame),
                size: if g.short { 10 } else { 12 },
                weight: 500,
                ink: MUTED,
            }
        })
        .collect()
}

struct Caption {
    id: &'static str,
    rect: Rect,
    text: String,
    size: i32,
    weight: i32,
    ink: u32,
}

fn fragment_setup_caption(g: Geometry) -> Caption {
    let roll = g.roll();
    let height = roll.height.min(24);
    Caption {
        id: "learning.exercise.setup-required",
        rect: Rect::new(
            roll.x + 8,
            roll.y + (roll.height - height) / 2,
            roll.width - 16,
            height,
        ),
        text: "Откройте «Настроить помощь», затем выберите фрагмент.".into(),
        size: if g.short { 12 } else { 14 },
        weight: 600,
        ink: MUTED,
    }
}

fn side_captions(
    side: Option<Rect>,
    problem: Option<&pianino_preview::practice::Problem>,
    progress: &str,
) -> Vec<Caption> {
    let Some(side) = side else { return Vec::new() };
    let mut rows = vec![Caption {
        id: "learning.reason.title",
        rect: Rect::new(side.x + 16, side.y + 12, side.width - 32, 24),
        text: "Почему этот фрагмент".into(),
        size: 17,
        weight: 700,
        ink: WHITE,
    }];
    let lines = if let Some(problem) = problem {
        [
            format!("Пропуски: {}", problem.results.miss),
            format!("Лишние атаки: {}", problem.results.wrong),
            "Участок выбран по измеренным ошибкам.".into(),
        ]
    } else {
        [
            "Фрагмент выбран вами.".into(),
            "После исполнения появятся ошибки.".into(),
            "Два успешных повтора повышают темп.".into(),
        ]
    };
    for (index, (id, text)) in [
        "learning.reason.line.0",
        "learning.reason.line.1",
        "learning.reason.line.2",
    ]
    .into_iter()
    .zip(lines)
    .enumerate()
    {
        rows.push(Caption {
            id,
            rect: Rect::new(
                side.x + 16,
                side.y + 54 + index as i32 * 30,
                side.width - 32,
                24,
            ),
            text,
            size: 13,
            weight: 600,
            ink: MUTED,
        });
    }
    if !progress.is_empty() {
        rows.push(Caption {
            id: "learning.reason.progress",
            rect: Rect::new(side.x + 16, side.y + 172, side.width - 32, 24),
            text: progress.into(),
            size: 13,
            weight: 600,
            ink: CYAN,
        });
    }
    rows
}

/// The painted captions are also the complete semantic text for this tab.
/// A hidden tab never publishes phantom results over the exercise controls.
fn captions(app: &App, g: Geometry) -> Vec<Caption> {
    let mut out = Vec::new();
    let mut add = |id, rect, text, size, ink| {
        out.push(Caption {
            id,
            rect,
            text,
            size,
            weight: 600,
            ink,
        })
    };
    let selected = app
        .assist_preferences
        .settings()
        .profile
        .as_ref()
        .map(|p| p.skill())
        .or_else(|| app.practice.as_ref().and_then(|t| t.skill.as_ref()));
    if !g.short {
        add(
            "learning.profile.selection",
            Rect::new(40, g.profile + 5, g.width - 440, 24),
            if selected.is_some() {
                "Следующая партия: измеренный профиль"
            } else {
                "Профиль: базовый · оценка не пройдена"
            }
            .into(),
            14,
            WHITE,
        );
    }
    add(
        "learning.profile",
        Rect::new(
            40,
            g.profile + if g.short { 8 } else { 26 },
            g.width - 440,
            20,
        ),
        profile_label(app),
        12,
        MUTED,
    );
    add(
        "learning.material",
        Rect::new(
            g.card.x + 14,
            g.card.y + 3,
            g.card.width
                - if app.workspace.learning_tab == Tab::Exercises {
                    320
                } else {
                    28
                },
            30,
        ),
        if app.book.is_home() {
            "Выберите свою композицию для обучения".into()
        } else {
            app.title.clone()
        },
        if g.short { 15 } else { 20 },
        WHITE,
    );
    let status = app
        .hud_error
        .as_deref()
        .or_else(|| app.practice.as_ref().and_then(|t| t.notice))
        .unwrap_or(
            "Бирюзовый: ваша партия · фиолетовый: сопровождение · упражнение отдельно от рекорда",
        );
    add(
        "learning.status",
        Rect::new(25, g.height - 20, g.width - 50, 18),
        status.into(),
        12,
        MUTED,
    );
    let lines: Vec<String> = match app.workspace.learning_tab {
        Tab::Exercises => {
            if let Some(preview) = &app.workspace.learning_preview {
                add("learning.exercise.summary", Rect::new(g.card.x + g.card.width - 294, g.card.y + 6,
                    280, 24), preview.summary.clone(), 11, MUTED);
            }
            Vec::new()
        }
        Tab::Profile => vec![profile_label(app),
            "Профиль учитывает скорость, повторы, переходы, подтверждённые аккорды и поправку ритма.".into(),
            "Оценка использует Virtual Piano. Выбранный профиль применяется к следующей полной партии.".into(),
            "Повтор фрагмента сохраняет профиль исходной попытки. Настройте помощь для новой партии.".into()],
        Tab::Review => {
            if let Some(t) = &app.practice {
                if t.session.events().is_empty() {
                    vec!["Попытка ещё не сыграна. После упражнения появятся измеренные ошибки.".into()]
                } else {
                    let r = t.session.score().results;
                    let (mut early, mut late) = (0, 0);
                    for event in t.session.events() {
                        if event.error_ms.is_some_and(|ms| ms < 0.) { early += 1; }
                        if event.error_ms.is_some_and(|ms| ms > 0.) { late += 1; }
                    }
                    vec![format!("Сыграно {} из {} · пропуски {} · лишние {}", r.hits(), r.expected(), r.miss, r.wrong),
                        r.accuracy().map_or("Точность: —".into(), |v| format!("Точность: {:.1}%", v * 100.)),
                        format!("Ранние атаки: {early} · поздние атаки: {late}. Сохраните разбор для просмотра всех событий.")]
                }
            } else { vec!["Сначала настройте полуавтомат и сыграйте свою партию.".into()] }
        }
        Tab::History => {
            let mut lines = vec!["Учебные попытки, адаптивные сессии и фиксированные рекорды сохраняются отдельно.".into(),
                "Сравнимый прогресс: та же партия, профиль и темп. Изменение помощи не становится рекордом.".into()];
            if let Some(t) = &app.practice {
                if let Some(status) = t.history_status { lines.push(status.into()); }
                if !t.reviews.status.is_empty() { lines.push(t.reviews.status.clone()); }
            }
            lines
        }
    };
    let ids = [
        "learning.detail.0",
        "learning.detail.1",
        "learning.detail.2",
        "learning.detail.3",
    ];
    for (index, line) in lines.into_iter().take(ids.len()).enumerate() {
        let y = g.card.y + 52 + index as i32 * if g.short { 25 } else { 40 };
        if y < g.card.y + g.card.height - 60 {
            add(
                ids[index],
                Rect::new(g.card.x + 16, y - 12, g.card.width - 32, 24),
                line,
                if g.short { 13 } else { 15 },
                if index == 0 { WHITE } else { MUTED },
            );
        }
    }
    let desk = app.practice.as_ref().and_then(|t| t.desk.as_ref());
    if app.workspace.learning_tab == Tab::Exercises && app.practice.is_none() {
        out.push(fragment_setup_caption(g));
    }
    if app.workspace.learning_tab == Tab::Exercises
        && let Some((range, _)) = viewport(app)
    {
        out.extend(time_captions(g, range));
    }
    out.extend(side_captions(
        g.side,
        desk.and_then(|d| d.problems.get(d.selected)),
        desk.map_or("", |d| d.ladder.message.as_str()),
    ));
    out
}

impl Layout {
    pub(in crate::canvas) fn learning_actions(&self, app: &App) -> Vec<(Action, Rect, String)> {
        let g = Geometry::new(self.w, self.h);
        let mut items = Vec::new();
        let mut add =
            |control, rect, label: String| items.push((Action::Learning(control), rect, label));
        for (tab, rect) in Tab::ALL.into_iter().zip(g.row(g.tabs, 36, 4)) {
            add(C::Tab(tab), rect, tab.label().into());
        }
        let paused = matches!(app.state, Phase::Paused | Phase::CountPaused);
        for ((control, label), rect) in [
            (
                C::Start,
                if app.state == Phase::Finished {
                    "Повторить упражнение"
                } else {
                    "Начать упражнение"
                },
            ),
            (
                C::Pause,
                if paused {
                    "Продолжить"
                } else {
                    "Пауза"
                },
            ),
            (C::Stop, "Стоп"),
            (C::Back, "Вернуться в студию"),
            (C::Quieter, "−"),
            (C::Louder, "+"),
        ]
        .into_iter()
        .zip(g.transport())
        {
            add(control, rect, label.into());
        }
        match app.workspace.learning_tab {
            Tab::Exercises => {
                let desk = app.practice.as_ref().and_then(|t| t.desk.as_ref());
                for ((control, label), rect) in [
                    (
                        C::Hand,
                        desk.map_or("Партия: не выбрана".into(), |d| {
                            d.part.label().into()
                        }),
                    ),
                    (
                        C::Speed,
                        desk.map_or("Темп: —".into(), |d| format!("Темп: {}%", d.speed)),
                    ),
                    (
                        C::Target,
                        desk.and_then(|d| d.target)
                            .map_or("Цель: выкл.".into(), |v| format!("Цель: {v}%")),
                    ),
                    (
                        C::Count,
                        if desk.is_some_and(|d| d.count) {
                            "Отсчёт: 3 секунды"
                        } else {
                            "Отсчёт: выкл."
                        }
                        .into(),
                    ),
                ]
                .into_iter()
                .zip(g.settings())
                {
                    add(control, rect, label);
                }
                for ((control, label), rect) in [
                    (
                        C::Choose,
                        if g.card.width < 720 {
                            "Фрагмент"
                        } else {
                            "Выбрать фрагмент"
                        },
                    ),
                    (C::Earlier, "←"),
                    (C::Later, "→"),
                    (C::Shorter, "−"),
                    (C::Longer, "+"),
                    (
                        C::Whole,
                        if g.card.width < 720 {
                            "Вся партия"
                        } else {
                            "Вся композиция"
                        },
                    ),
                ]
                .into_iter()
                .zip(g.range())
                {
                    add(control, rect, label.into());
                }
                let note = app
                    .practice
                    .as_ref()
                    .and_then(|t| {
                        let d = t.desk.as_ref()?;
                        let index = d.selected_note(&t.original)?;
                        let from = if *d.right.get(index)? {
                            "правая → левая"
                        } else {
                            "левая → правая"
                        };
                        Some(format!(
                            "{} · {from}",
                            crate::desk::pitch(t.song.notes.get(index)?.pitch)
                        ))
                    })
                    .unwrap_or_else(|| "В фрагменте нет нот".into());
                for ((control, label), rect) in [
                    (C::PreviousNote, "↑".into()),
                    (C::NextNote, "↓".into()),
                    (C::FlipNote, note),
                ]
                .into_iter()
                .zip(g.notes())
                {
                    add(control, rect, label);
                }
            }
            Tab::Review => {
                for ((control, label), index) in [
                    (C::Repeat, "Повторить фрагмент"),
                    (C::Save, "Сохранить разбор"),
                ]
                .into_iter()
                .zip(0..)
                {
                    add(
                        control,
                        Rect::new(
                            g.card.x + 16 + index * 224,
                            g.card.y + g.card.height - 56,
                            212,
                            38,
                        ),
                        label.into(),
                    );
                }
            }
            Tab::History => {
                for ((control, label), index) in [
                    (C::Saved, "Сохранённые разборы"),
                    (C::Export, "Экспорт истории CSV"),
                ]
                .into_iter()
                .zip(0..)
                {
                    add(
                        control,
                        Rect::new(
                            g.card.x + 16 + index * 244,
                            g.card.y + g.card.height - 56,
                            232,
                            38,
                        ),
                        label.into(),
                    );
                }
            }
            Tab::Profile => {}
        }
        // Common actions retain stable IDs across all four tabs.
        items.push((
            Action::Setup,
            Rect::new(
                self.w - 386,
                g.profile + if g.short { 2 } else { 9 },
                170,
                32,
            ),
            "Настроить помощь".into(),
        ));
        items.push((
            Action::Assess,
            Rect::new(
                self.w - 204,
                g.profile + if g.short { 2 } else { 9 },
                180,
                32,
            ),
            "Оценить уровень".into(),
        ));
        for ((action, label), rect) in [
            (Action::Song, "Выбрать композицию"),
            (Action::Keyboard, "Раскладка клавиш"),
            (Action::Input, "MIDI-клавиатура"),
            (Action::Review, "Разбор исполнения"),
        ]
        .into_iter()
        .zip(g.row(g.tools, 30, 4))
        {
            items.push((action, rect, label.into()));
        }
        items
    }

    pub(crate) fn learning_text(
        &self,
        app: &App,
    ) -> Vec<(String, crate::accessibility::Bounds, String)> {
        captions(app, Geometry::new(self.w, self.h))
            .into_iter()
            .map(|row| {
                (
                    row.id.into(),
                    self.accessible_rect(row.rect.x, row.rect.y, row.rect.width, row.rect.height),
                    row.text,
                )
            })
            .collect()
    }
}

impl Canvas<'_> {
    pub(in crate::canvas) fn workspace_learning(&mut self, app: &App) {
        let g = Geometry::new(self.layout.w, self.layout.h);
        self.label(
            (24, if g.short { 84 } else { 96 }, g.width - 48),
            "Обучение",
            if g.short { 24 } else { 30 },
            700,
            WHITE,
            0,
        );
        if !g.short {
            self.label(
                (25, 123, g.width - 50),
                "Оцените навык → сыграйте фрагмент → разберите ошибки → повторите",
                15,
                600,
                MUTED,
                0,
            );
        }
        self.panel(
            24,
            g.profile,
            g.width - 48,
            if g.short { 36 } else { 50 },
            CYAN,
        );
        self.panel(g.card.x, g.card.y, g.card.width, g.card.height, BORDER);
        if let Some(side) = g.side {
            self.panel(side.x, side.y, side.width, side.height, BORDER);
        }
        if app.workspace.learning_tab == Tab::Exercises {
            self.learning_score(app, g);
        }
        for row in captions(app, g) {
            self.label(
                (row.rect.x, row.rect.y + row.rect.height / 2, row.rect.width),
                &row.text,
                row.size,
                row.weight,
                row.ink,
                0,
            );
        }
        for (a, r, name) in self.layout.learning_actions(app) {
            if a != Action::Notifications {
                self.workspace_button(app, a, r, &name);
            }
        }
        self.label(
            (g.width - 126, g.height - 44, 62),
            &format!("{}%", app.player.volume()),
            14,
            700,
            WHITE,
            1,
        );
    }

    fn learning_score(&mut self, app: &App, g: Geometry) {
        let roll = g.roll();
        self.round(roll.x, roll.y, roll.width, roll.height, 4, BG);
        let Some(t) = &app.practice else { return };
        let Some(d) = &t.desk else { return };
        let selected_range = d.range();
        let Some((range, source_frame)) = viewport(app) else {
            return;
        };
        let project = |frame: u64| {
            roll.x
                + (((frame.clamp(range.start, range.end) - range.start) as u128
                    * roll.width as u128
                    / (range.end - range.start).max(1) as u128) as i32)
        };
        let low = app.chart.low.min(36);
        let high = app.chart.high.max(84);
        let py = |pitch: u8| {
            roll.y + roll.height
                - 4
                - (i32::from(pitch) - i32::from(low)) * (roll.height - 8)
                    / i32::from(high - low).max(1)
        };
        for i in 0..=5 {
            self.bar(
                roll.x + roll.width * i / 5,
                roll.y,
                1,
                roll.height,
                0x1b1e34,
            );
        }
        for pitch in low..=high {
            if pitch % 12 == 0 && (roll.height >= 90 || pitch % 24 == 12) {
                let y = py(pitch);
                self.bar(roll.x, y, roll.width, 1, BORDER);
                self.label(
                    (g.card.x + 8, y, 31),
                    &crate::desk::pitch(pitch),
                    10,
                    500,
                    MUTED,
                    0,
                );
            }
        }
        let selected = d.selected_note(&t.original);
        if let Some(preview) = &app.workspace.learning_preview {
            for note in preview
                .chart
                .visible(range.start, range.end)
                .filter(|n| n.start >= selected_range.start)
            {
                let x = project(note.start);
                let width = (project(note.end) - x).max(2).min(roll.x + roll.width - x);
                self.round(
                    x,
                    py(note.pitch) - 2,
                    width,
                    4,
                    2,
                    if note.voice == 0 { CYAN } else { PURPLE },
                );
            }
            if d.page == Page::Setup
                && let Some(note) = selected.and_then(|index| preview.chart.notes.get(index))
                && (range.start..range.end).contains(&note.start)
            {
                let x = project(note.start);
                let width = (project(note.end) - x).max(2).min(roll.x + roll.width - x);
                let y = (py(note.pitch) - 5).max(roll.y);
                self.round(
                    (x - 2).max(roll.x),
                    y,
                    (width + 4).min(roll.x + roll.width - (x - 2).max(roll.x)),
                    10.min(roll.y + roll.height - y),
                    3,
                    WHITE,
                );
                self.round(
                    x,
                    py(note.pitch) - 2,
                    width,
                    4,
                    2,
                    if note.voice == 0 { CYAN } else { PURPLE },
                );
            }
        }
        if d.page == Page::Playing {
            self.bar(project(source_frame), roll.y, 1, roll.height, WHITE);
        }
        let piano = g.piano();
        let keys = Keyboard::new(low, high, piano.x, piano.width);
        let mut lit = [0; 128];
        for pitch in keys.first..=keys.last {
            if t.held.contains(pitch) {
                lit[pitch as usize] = CYAN;
            }
        }
        self.played(app, &mut lit);
        self.keyboard(keys, &lit, piano.y, piano.y + piano.height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn overlaps(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
    }
    #[test]
    fn unprepared_fragment_hint_stays_inside_the_roll_and_clear_of_disabled_controls() {
        for (width, height) in [(880, 520), (1024, 768), (1366, 768), (1920, 1080)] {
            let width = if width >= 1160 && height >= 680 {
                width - 184
            } else {
                width
            };
            let g = Geometry::new(width, height);
            let hint = fragment_setup_caption(g);
            let roll = g.roll();
            assert!(hint.rect.x >= roll.x && hint.rect.y >= roll.y);
            assert!(hint.rect.x + hint.rect.width <= roll.x + roll.width);
            assert!(hint.rect.y + hint.rect.height <= roll.y + roll.height);
            assert!(hint.rect.height >= hint.size);
            let mut controls = g.settings();
            controls.extend(g.range());
            controls.extend(g.transport());
            assert!(controls.into_iter().all(|rect| !overlaps(hint.rect, rect)));
            assert!(!overlaps(hint.rect, g.piano()));
        }
    }
    #[test]
    fn learning_time_axis_uses_exact_source_range_and_stays_clear_of_controls() {
        for (width, height) in [(880, 520), (1096, 720), (1400, 821)] {
            let g = Geometry::new(width, height);
            let rows = time_captions(g, u64::from(RATE) * 20..u64::from(RATE) * 24);
            assert_eq!(rows.first().unwrap().text, "00:20.0");
            assert_eq!(rows.last().unwrap().text, "00:24.0");
            assert_eq!(g.piano().height, if g.short { 38 } else { 76 });
            for (i, row) in rows.iter().enumerate() {
                assert!(row.rect.y + row.rect.height <= g.roll().y);
                assert!(g.range().into_iter().all(|r| !overlaps(row.rect, r)));
                assert!(!overlaps(row.rect, g.piano()));
                assert!(
                    rows.iter()
                        .skip(i + 1)
                        .all(|other| !overlaps(row.rect, other.rect))
                );
            }
        }
    }
    #[test]
    fn learning_controls_fit_and_do_not_overlap_at_the_four_approved_sizes() {
        for (width, height) in [(1920, 1080), (1366, 768), (1024, 768), (880, 520)] {
            let width = if width >= 1160 && height >= 680 {
                width - 184
            } else {
                width
            };
            let g = Geometry::new(width, height);
            let mut controls = g.row(g.tabs, 36, 4);
            controls.extend(g.row(g.tools, 30, 4));
            controls.extend(g.settings());
            controls.extend(g.range());
            controls.extend(g.notes());
            controls.extend(g.transport());
            for (i, rect) in controls.iter().enumerate() {
                assert!(rect.x >= 0 && rect.y >= 64 && rect.width > 0 && rect.height >= 30);
                assert!(
                    rect.x + rect.width <= width && rect.y + rect.height <= height,
                    "control {i} outside {width}x{height}"
                );
                for (j, other) in controls.iter().enumerate().skip(i + 1) {
                    assert!(
                        !overlaps(*rect, *other),
                        "controls {i}/{j} overlap at {width}x{height}"
                    );
                }
            }
            assert!(g.roll().height >= 16 && g.piano().width >= 600);
            assert!(g.roll().y + g.roll().height < g.piano().y);
        }
    }

    #[test]
    fn explanation_captions_are_visible_owned_data_or_absent_with_the_panel() {
        let problem = pianino_preview::practice::Problem {
            bar: Some(2),
            start: 1,
            end: 2,
            results: pianino_preview::practice::Results::new(0, 0, 0, 4, 2),
            events: Vec::new(),
        };
        let progress = "Повтор 2 · без пропусков и лишних нот";
        for (width, height) in [(1096, 720), (880, 520)] {
            let g = Geometry::new(width, height);
            assert!(side_captions(g.side, Some(&problem), progress).is_empty());
        }
        let g = Geometry::new(1920 - 184, 1080);
        let side = g.side.unwrap();
        let rows = side_captions(g.side, Some(&problem), progress);
        let text = |id| {
            rows.iter()
                .find(|row| row.id == id)
                .map(|row| row.text.as_str())
        };
        assert_eq!(text("learning.reason.line.0"), Some("Пропуски: 4"));
        assert_eq!(text("learning.reason.line.1"), Some("Лишние атаки: 2"));
        assert_eq!(text("learning.reason.progress"), Some(progress));
        for (i, row) in rows.iter().enumerate() {
            let r = row.rect;
            assert!(
                r.x >= side.x
                    && r.y >= side.y
                    && r.x + r.width <= side.x + side.width
                    && r.y + r.height <= side.y + side.height
            );
            assert!(!overlaps(r, g.card));
            assert!(rows[i + 1..].iter().all(|next| next.id != row.id));
        }
        assert!(
            side_captions(g.side, None, "")
                .iter()
                .all(|row| !row.text.is_empty() && row.id != "learning.reason.progress")
        );
    }
}
