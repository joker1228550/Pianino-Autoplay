//! Compact configuration view with shared Neon drawing primitives.
//! Hit testing and painting use the same geometry at every DPI.
use super::*;
use pianino_neon::acapella::profile::key_label;

impl Layout {
    fn acapella_buttons(&self) -> [Button; 28] {
        let w = self.w;
        let h = self.h;
        let col = (w - 84) / 2;
        let l = 34;
        let r = 50 + col;
        let inner = col - 24;
        let third = (inner - 20) / 3;
        [
            Button(p09::ATTACH, l + 12, 132, inner - 190, 34),
            Button(p09::RELOCATE, l + 12 + inner - 180, 132, 85, 34),
            Button(p09::REMOVE, l + 12 + inner - 85, 132, 85, 34),
            Button(p09::ENABLED, l + 12, 180, inner, 34),
            Button(p09::VOLUME_DOWN, l + 12, 228, 46, 34),
            Button(p09::VOLUME_UP, l + 12 + inner - 46, 228, 46, 34),
            Button(p09::OFFSET_DOWN, l + 12, 276, 46, 34),
            Button(p09::OFFSET_STEP, l + 68, 276, inner - 112, 34),
            Button(p09::OFFSET_UP, l + 12 + inner - 46, 276, 46, 34),
            Button(p09::NORMALIZE, l + 12, 324, inner - 126, 34),
            Button(p09::SHOW_TRACKS, l + 12 + inner - 116, 324, 116, 34),
            Button(p09::MODE, r + 12, 132, inner, 34),
            Button(p09::VOCAL, r + 12, 180, inner - 75, 34),
            Button(p09::REFRESH, r + 12 + inner - 65, 180, 65, 34),
            Button(p09::MONITOR, r + 12, 228, inner, 34),
            Button(p09::VOICE, r + 12, 276, third, 34),
            Button(p09::INTERACTION, r + 22 + third, 276, third, 34),
            Button(
                p09::AUTO_E,
                r + 32 + 2 * third,
                276,
                inner - 2 * third - 20,
                34,
            ),
            Button(p09::ANALYZE, r + 12, 324, 100, 34),
            Button(p09::SAVE_TRACK, l + 12, 372, inner, 34),
            Button(p09::SAVE_PROFILE, r + 12, 372, inner, 34),
            Button(p09::BACK, 34, h - 54, 130, 36),
            Button(p09::PREVIEW, 176, h - 54, 144, 36),
            Button(p09::PREVIEW_STOP, 330, h - 54, 82, 36),
            Button(p09::SEEK_BACK, 422, h - 54, 64, 36),
            Button(p09::SEEK_FORWARD, 496, h - 54, 64, 36),
            Button(p09::SHOW_CALIBRATION, w - 374, 15, 150, 34),
            Button(p09::SHOW_LIVE, w - 214, 15, 180, 34),
        ]
    }

    fn p09_track_buttons(&self) -> [Button; 5] {
        let w = self.w;
        let h = self.h;
        [
            Button(p09::TRACK_PREV, 48, 216, 70, 40),
            Button(p09::TRACK_NEXT, w - 118, 216, 70, 40),
            Button(p09::BACK, 34, h - 54, 130, 36),
            Button(p09::TRACK_REFRESH, w - 370, h - 54, 146, 36),
            Button(p09::TRACK_USE, w - 214, h - 54, 180, 36),
        ]
    }

    fn live_buttons(&self) -> [Button; 4] {
        [
            Button(p09::TARGET, 48, 144, self.w - 96, 40),
            Button(p09::BACK, 34, self.h - 54, 130, 36),
            Button(p09::ARM, self.w - 424, self.h - 54, 232, 36),
            Button(p09::LIVE_STOP, self.w - 180, self.h - 54, 146, 36),
        ]
    }

    fn calibration_buttons(&self) -> [Button; 14] {
        let w = self.w;
        let h = self.h;
        let col = (w - 88) / 3;
        [
            Button(p09::CABLE_TEST, w - 212, 70, 178, 34),
            Button(p09::CORRECTION_DOWN, w - 300, 140, 46, 34),
            Button(p09::CORRECTION_STEP, w - 244, 140, 144, 34),
            Button(p09::CORRECTION_UP, w - 90, 140, 42, 34),
            Button(p09::SEATING_DOWN, w - 300, 214, 46, 34),
            Button(p09::SEATING_UP, w - 90, 214, 42, 34),
            Button(p09::LATE_DOWN, w - 300, 288, 46, 34),
            Button(p09::LATE_UP, w - 90, 288, 42, 34),
            Button(p09::COMMAND_START, 34, 377, col, 34),
            Button(p09::COMMAND_PAUSE, 44 + col, 377, col, 34),
            Button(p09::COMMAND_STOP, 54 + 2 * col, 377, col, 34),
            Button(p09::RESET_TIMING, w - 392, h - 54, 170, 36),
            Button(p09::SAVE_PROFILE, w - 212, h - 54, 178, 36),
            Button(p09::BACK, 34, h - 54, 130, 36),
        ]
    }

    pub(super) fn acapella_hit(&self, page: p09::Page, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        match page {
            p09::Page::Live => self.live_buttons().into_iter().find(|b| b.hit(x, y)),
            p09::Page::Tracks => self.p09_track_buttons().into_iter().find(|b| b.hit(x, y)),
            p09::Page::Calibration => self.calibration_buttons().into_iter().find(|b| b.hit(x, y)),
            p09::Page::Settings => self.acapella_buttons().into_iter().find(|b| b.hit(x, y)),
        }
        .map(|b| b.0)
    }
}

impl Canvas<'_> {
    pub(super) fn acapella(&mut self, p: &p09::Panel) {
        match p.page {
            p09::Page::Live => return self.acapella_live(p),
            p09::Page::Calibration => return self.acapella_calibration(p),
            p09::Page::Tracks => return self.acapella_tracks(p),
            p09::Page::Settings => {}
        }
        let (w, h) = (self.layout.w, self.layout.h);
        let col = (w - 84) / 2;
        self.label((298, 32, w - 682), "Акапелла · P09", 17, 700, WHITE, 0);
        self.label((34, 86, w - 68), &p.title, 18, 700, WHITE, 0);
        self.round(34, 104, col, 310, 12, 0x171932);
        self.round(50 + col, 104, col, 310, 12, 0x171932);
        self.label((46, 118, col - 24), "Вокальная дорожка", 13, 700, CYAN, 0);
        self.label(
            (62 + col, 118, col - 24),
            "Маршрут и исполнение",
            13,
            700,
            CYAN,
            0,
        );
        let settings = p.binding.as_ref().map(|b| b.settings);
        let track = p
            .binding
            .as_ref()
            .and_then(|b| b.path().file_name())
            .map_or_else(
                || "Выбрать аудиофайл".into(),
                |name| name.to_string_lossy().into_owned(),
            );
        let vocal = p.endpoint_label(p.profile.vocal.as_deref(), false);
        let monitor = p.endpoint_label(p.profile.monitor.as_deref(), true);
        let voice = key_label(p.profile.config.voice.physical());
        let commands = format!(
            "Старт {}   ·   Пауза {}   ·   Stop {}",
            key_label(p.profile.commands.start),
            key_label(p.profile.commands.pause),
            key_label(p.profile.commands.stop),
        );
        self.label(
            (104, 245, col - 140),
            &format!("Громкость  {}%", settings.map_or(100, |s| s.volume)),
            15,
            600,
            WHITE,
            1,
        );
        self.label((62 + col, 363, col - 24), &commands, 13, 600, MUTED, 0);
        let wx = 174 + col;
        let ww = col - 136;
        self.round(wx, 324, ww, 34, 8, 0x20233e);
        if let Some(report) = &p.report {
            let bins = report.bins();
            let columns = (ww - 12).clamp(1, 512) as usize;
            for i in 0..columns {
                let lo = i * bins.len() / columns;
                let hi = ((i + 1) * bins.len()).div_ceil(columns).min(bins.len());
                let peaks = &bins[lo..hi];
                let min = peaks.iter().map(|b| b.min).min().unwrap_or(0);
                let max = peaks.iter().map(|b| b.max).max().unwrap_or(0);
                let x = wx + 6 + (i as i32 * (ww - 12) / columns as i32);
                let y = |v: i16| 337 - i32::from(v) * 10 / 32768;
                let top = y(max);
                self.bar(x, top, 1, (y(min) - top + 1).max(1), CYAN);
            }
            let seconds = report.analysis().frames / u64::from(RATE);
            self.label(
                (wx + 3, 352, ww - 6),
                &format!("{:02}:{:02}", seconds / 60, seconds % 60),
                11,
                600,
                WHITE,
                2,
            );
        } else {
            self.label((wx, 341, ww), "Нет анализа", 12, 600, MUTED, 1);
        }
        for Button(key, x, y, bw, bh) in self.layout.acapella_buttons() {
            let label = match key {
                p09::ATTACH => track.clone(),
                p09::RELOCATE => "Найти".into(),
                p09::REMOVE => "Убрать".into(),
                p09::ENABLED => if settings.is_some_and(|s| s.enabled) {
                    "✓ Акапелла включена"
                } else {
                    "Акапелла выключена"
                }
                .into(),
                p09::VOLUME_DOWN | p09::OFFSET_DOWN => "−".into(),
                p09::VOLUME_UP | p09::OFFSET_UP => "+".into(),
                p09::OFFSET_STEP => format!(
                    "Сдвиг {:+} · шаг {} мс",
                    settings.map_or(0, |s| s.offset_ms),
                    p.offset_step.milliseconds()
                ),
                p09::SHOW_TRACKS => "Библиотека".into(),
                p09::NORMALIZE => if settings.is_some_and(|s| s.normalize) {
                    "✓ Нормализация"
                } else {
                    "Нормализация выключена"
                }
                .into(),
                p09::ANALYZE => "Анализ".into(),
                p09::MODE => p.profile.mode.label().into(),
                p09::VOCAL => format!("Кабель: {vocal}"),
                p09::MONITOR => format!("Монитор: {monitor}"),
                p09::REFRESH => "Обновить".into(),
                p09::VOICE => voice.clone(),
                p09::INTERACTION => format!("Вход: {}", key_label(p.profile.config.interaction)),
                p09::AUTO_E => if p.profile.config.automatic_interaction {
                    "✓ Авто"
                } else {
                    "Вручную"
                }
                .into(),
                p09::SAVE_TRACK => if p.track_changed() {
                    "Сохранить привязку *"
                } else {
                    "Сохранить привязку"
                }
                .into(),
                p09::SAVE_PROFILE => if p.profile_changed() {
                    "Сохранить профиль *"
                } else {
                    "Сохранить профиль"
                }
                .into(),
                p09::BACK => "Назад · Esc".into(),
                p09::PREVIEW => if !p.preview_active() {
                    "Прослушать"
                } else if p.preview_paused() {
                    "Продолжить"
                } else {
                    "Пауза"
                }
                .into(),
                p09::PREVIEW_STOP => "Стоп".into(),
                p09::SEEK_BACK => "−5 с".into(),
                p09::SEEK_FORWARD => "+5 с".into(),
                p09::SHOW_CALIBRATION => "Калибровка".into(),
                p09::SHOW_LIVE => "Выступление".into(),
                _ => String::new(),
            };
            if key == p.focus {
                self.round(x - 2, y - 2, bw + 4, bh + 4, 12, WHITE);
            }
            self.cta(
                x,
                y,
                bw,
                bh,
                matches!(key, p09::SAVE_PROFILE | p09::SAVE_TRACK),
            );
            self.action_label(
                (x + 3, y + bh / 2, bw - 6),
                &label,
                if matches!(key, p09::SAVE_PROFILE | p09::SAVE_TRACK) {
                    BG
                } else {
                    WHITE
                },
            );
        }
        let status_y = (h - 67).max(429);
        self.label(
            (34, status_y, w - 68),
            &p.status,
            13,
            600,
            if p.error { PINK } else { MUTED },
            0,
        );
        let local = p.preview_status.map_or_else(
            || {
                if p.preview_active() {
                    "Подготовка PCM".into()
                } else {
                    "Только монитор · локально".into()
                }
            },
            |s| {
                format!(
                    "{} / {}",
                    crate::desk::time(s.position),
                    crate::desk::time(s.duration)
                )
            },
        );
        self.label((570, h - 36, w - 604), &local, 13, 600, MUTED, 2);
    }

    fn acapella_calibration(&mut self, p: &p09::Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label(
            (298, 32, w - 332),
            "Акапелла · Калибровка",
            17,
            700,
            WHITE,
            0,
        );
        let route = p.endpoint_label(p.profile.vocal.as_deref(), false);
        self.label(
            (34, 86, w - 260),
            &format!("Основной выход: {route}"),
            15,
            600,
            WHITE,
            0,
        );
        let rows = [
            (
                140,
                "Поправка MIDI",
                "+ сдвигает MIDI позже, − раньше относительно вокала.",
            ),
            (214, "Посадка", "Ожидание после отпускания клавиши входа."),
            (
                288,
                "Допуск опоздания",
                "Автоматическое исполнение: остановка при пропуске срока.",
            ),
        ];
        for (y, name, hint) in rows {
            self.round(34, y - 16, w - 68, 66, 12, 0x171932);
            self.label((48, y + 1, w - 364), name, 15, 700, CYAN, 0);
            self.label((48, y + 24, w - 364), hint, 12, 600, MUTED, 0);
        }
        self.label(
            (w - 244, 231, 144),
            &format!("{} мс", p.profile.config.seating_ms),
            15,
            700,
            WHITE,
            1,
        );
        self.label(
            (w - 244, 305, 144),
            &format!("{} мс", p.profile.max_late_ms),
            15,
            700,
            WHITE,
            1,
        );
        self.label(
            (34, 360, w - 68),
            &format!(
                "Голос → 1000 мс → {}. Поправка задаётся вручную.",
                key_label(p.profile.config.interaction)
            ),
            13,
            600,
            MUTED,
            0,
        );
        self.label(
            (34, h - 71, w - 68),
            &p.status,
            13,
            600,
            if p.error { PINK } else { WHITE },
            0,
        );
        for Button(key, x, y, bw, bh) in self.layout.calibration_buttons() {
            let label = match key {
                p09::CABLE_TEST => if p.cable_test_active() {
                    "Стоп теста"
                } else {
                    "Тест выхода"
                }
                .into(),
                p09::CORRECTION_DOWN | p09::SEATING_DOWN | p09::LATE_DOWN => "−".into(),
                p09::CORRECTION_UP | p09::SEATING_UP | p09::LATE_UP => "+".into(),
                p09::CORRECTION_STEP => format!(
                    "{:+} · шаг {} мс",
                    p.profile.correction_ms,
                    p.correction_step.milliseconds()
                ),
                p09::COMMAND_START => format!("Старт: {}", key_label(p.profile.commands.start)),
                p09::COMMAND_PAUSE => format!("Пауза: {}", key_label(p.profile.commands.pause)),
                p09::COMMAND_STOP => format!("Стоп: {}", key_label(p.profile.commands.stop)),
                p09::RESET_TIMING => "Сбросить задержки".into(),
                p09::SAVE_PROFILE if p.profile_changed() => "Сохранить *".into(),
                p09::SAVE_PROFILE => "Сохранить профиль".into(),
                p09::BACK => "Назад · Esc".into(),
                _ => String::new(),
            };
            if key == p.focus {
                self.round(x - 2, y - 2, bw + 4, bh + 4, 12, WHITE);
            }
            let primary = key == p09::SAVE_PROFILE;
            self.cta(x, y, bw, bh, primary);
            self.action_label(
                (x + 3, y + bh / 2, bw - 6),
                &label,
                if primary { BG } else { WHITE },
            );
        }
    }

    fn acapella_tracks(&mut self, p: &p09::Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label(
            (298, 32, w - 332),
            "Акапелла · Библиотека вокала",
            17,
            700,
            WHITE,
            0,
        );
        self.label((34, 86, w - 68), &p.title, 18, 700, WHITE, 0);
        self.round(34, 104, w - 68, 214, 12, 0x171932);
        self.label(
            (48, 126, w - 96),
            "Сохранённые аудиодорожки",
            15,
            700,
            CYAN,
            0,
        );
        let count = p.catalog.tracks.len();
        let track = p.catalog.tracks.get(p.track_cursor);
        let name = track.and_then(|t| t.path().file_name()).map_or_else(
            || "Нет дорожек".into(),
            |s| s.to_string_lossy().into_owned(),
        );
        self.label(
            (48, 160, w - 96),
            &format!(
                "{} / {}",
                if count == 0 { 0 } else { p.track_cursor + 1 },
                count
            ),
            13,
            600,
            MUTED,
            1,
        );
        self.label((128, 216, w - 256), &name, 17, 700, WHITE, 1);
        if let Some(track) = track {
            let folder = track
                .path()
                .parent()
                .map_or_else(String::new, |path| path.to_string_lossy().into_owned());
            self.label((128, 250, w - 256), &folder, 12, 500, MUTED, 1);
        }
        self.label(
            (48, 292, w - 96),
            "Дорожка будет заново проверена по SHA-256 перед привязкой.",
            13,
            600,
            MUTED,
            1,
        );
        self.label(
            (34, 350, w - 68),
            "Громкость, смещение и включение относятся только к текущей композиции.",
            13,
            600,
            WHITE,
            0,
        );
        self.label(
            (34, h - 71, w - 68),
            &p.status,
            13,
            600,
            if p.error { PINK } else { WHITE },
            0,
        );
        for Button(key, x, y, bw, bh) in self.layout.p09_track_buttons() {
            let label = match key {
                p09::TRACK_PREV => "‹",
                p09::TRACK_NEXT => "›",
                p09::TRACK_REFRESH => "Обновить",
                p09::TRACK_USE => "Выбрать",
                _ => "Назад · Esc",
            };
            if key == p.focus {
                self.round(x - 2, y - 2, bw + 4, bh + 4, 12, WHITE);
            }
            let primary = key == p09::TRACK_USE && track.is_some() && !p.busy();
            self.cta(x, y, bw, bh, primary);
            self.action_label(
                (x + 3, y + bh / 2, bw - 6),
                label,
                if primary { BG } else { WHITE },
            );
        }
    }

    fn acapella_live(&mut self, p: &p09::Panel) {
        use pianino_neon::acapella::{launch::Stage, live::Phase};
        use pianino_output::State;
        let (w, h) = (self.layout.w, self.layout.h);
        let s = p.live_status.as_ref();
        self.label(
            (298, 32, w - 332),
            "Акапелла · Выступление",
            17,
            700,
            WHITE,
            0,
        );
        self.label((34, 86, w - 68), &p.title, 18, 700, WHITE, 0);
        self.round(34, 104, w - 68, 98, 12, 0x171932);
        self.label(
            (48, 124, w - 96),
            "Игровое окно · выберите вручную",
            14,
            700,
            CYAN,
            0,
        );
        self.round(34, 214, w - 68, 138, 12, 0x171932);
        let phase = match s.map(|s| s.phase) {
            None => "Не подготовлено",
            Some(Phase::Preparing) => "Подготовка PCM",
            Some(Phase::AwaitingStart) => "Готово · ожидаем старт",
            Some(Phase::Closed) => "Сеанс закрыт",
            Some(Phase::Running(stage)) => match stage {
                Stage::Idle | Stage::VoicePending => "Активация голоса",
                Stage::VoiceDelay => "Голос · ожидание 1000 мс",
                Stage::Interacting => "Взаимодействие",
                Stage::ManualReady => "Ожидаем ручную посадку",
                Stage::SeatingDelay | Stage::Starting => "Посадка · старт",
                Stage::Playing => {
                    if s.is_some_and(|s| s.waiting) {
                        "Ожидаем аккорд"
                    } else {
                        "Исполнение"
                    }
                }
                Stage::Paused => "Пауза",
                Stage::Stopping | Stage::CleanupFailed => "Очистка",
                Stage::Completed => "Завершено",
                Stage::Stopped => "Остановлено",
                Stage::Error => "Ошибка",
            },
        };
        if let Some(stats) = s.and_then(|s| s.timing) {
            self.label((48, 236, (w - 96) / 2), phase, 18, 700, WHITE, 0);
            let lag = stats.max_due_lag_frames as f64 * 1000.0 / f64::from(RATE);
            self.label(
                (w / 2, 236, w / 2 - 48),
                &format!(
                    "События {}/{} · Δ max {:.1} мс",
                    stats.processed, stats.total, lag
                ),
                13,
                600,
                if stats.deadline_failed { PINK } else { MUTED },
                2,
            );
        } else {
            self.label((48, 236, w - 96), phase, 18, 700, WHITE, 0);
        }
        let cells = [
            (
                "MIC · приложение",
                if s.is_some_and(|s| s.voice_held) {
                    "Удерживается"
                } else {
                    "Отпущен"
                },
            ),
            (
                "MIDI",
                if s.is_some_and(|s| s.midi_done) {
                    "Завершён"
                } else if s.is_some_and(|s| {
                    matches!(s.phase, Phase::Running(Stage::Playing | Stage::Paused))
                }) {
                    "Активен"
                } else {
                    "Ожидание"
                },
            ),
            (
                "VOCAL",
                match s.map(|s| s.audio) {
                    Some(State::Playing) => "Воспроизведение",
                    Some(State::Paused) => "Пауза",
                    Some(State::Finished) => "Завершён",
                    Some(State::Failed) => "Ошибка",
                    _ => "Ожидание",
                },
            ),
            (
                "SYNC",
                if s.is_some_and(|s| s.waiting) {
                    "Аккорд"
                } else if s.is_some_and(|s| s.error.is_some()) {
                    "Ошибка"
                } else {
                    "Общая шкала"
                },
            ),
        ];
        let col = (w - 96) / 4;
        for (i, (label, value)) in cells.into_iter().enumerate() {
            let x = 48 + i as i32 * col;
            self.label((x, 266, col - 10), label, 13, 600, MUTED, 0);
            self.label((x, 286, col - 10), value, 15, 700, CYAN, 0);
        }
        let signal = s.map_or(0, |s| s.signal_peak);
        let meter_width = (w - 96) / 4 - 18;
        let meter_x = 48 + 2 * col;
        self.round(meter_x, 294, meter_width, 3, 1, 0x343855);
        let filled = (i32::from(signal) * meter_width / 32768).min(meter_width);
        if filled > 0 {
            self.round(meter_x, 294, filled, 3, 1, CYAN);
        }
        let progress = s.map_or(0, |s| {
            if s.duration == 0 {
                0
            } else {
                (u128::from(s.frame.min(s.duration)) * (w - 96) as u128 / u128::from(s.duration))
                    as i32
            }
        });
        self.round(48, 302, w - 96, 6, 3, 0x343855);
        if progress > 0 {
            self.round(48, 302, progress, 6, 3, CYAN);
        }
        let time = s.map_or_else(
            || "00:00 / 00:00".into(),
            |s| {
                format!(
                    "{} / {}",
                    crate::desk::time(s.frame),
                    crate::desk::time(s.duration)
                )
            },
        );
        self.label((48, 329, (w - 96) / 2), &time, 14, 600, WHITE, 0);
        let chord = s.and_then(|s| s.chord).map_or_else(
            || p.profile.mode.label().into(),
            |(n, total)| format!("Аккорды {n} / {total}"),
        );
        self.label((w / 2, 329, w / 2 - 48), &chord, 14, 600, MUTED, 2);
        let hints = format!(
            "{} · старт / ручная посадка     {} · пауза     {} · стоп",
            key_label(p.profile.commands.start),
            key_label(p.profile.commands.pause),
            key_label(p.profile.commands.stop)
        );
        self.label((34, 372, w - 68), &hints, 14, 600, CYAN, 0);
        self.label(
            (34, 394, w - 68),
            if s.is_some_and(|s| s.timing.is_some()) {
                "MIC — удержание; шкала VOCAL — отправленный PCM; Δ — сроки, не звук игры."
            } else {
                "MIC — удержание клавиши; шкала VOCAL — отправленный PCM, не звук игры."
            },
            13,
            600,
            MUTED,
            0,
        );
        if let Some(t) = s.map(|s| s.start_timing).filter(|t| t.voice_ms.is_some()) {
            let ms = |at| t.since_voice(at).map_or("—".into(), |v| v.to_string());
            let entry = t.interaction_down_ms.or(t.manual_ready_ms);
            self.label(
                (34, 416, w - 68),
                &format!(
                    "От PTT, мс: вход {} · транспорт {} · MIDI {} · PCM {}",
                    ms(entry),
                    ms(t.transport_ms),
                    ms(t.first_midi_ms),
                    ms(t.vocal_observed_ms)
                ),
                12,
                600,
                MUTED,
                0,
            );
        }
        self.label(
            (34, h - 71, w - 68),
            &p.status,
            13,
            600,
            if p.error { PINK } else { WHITE },
            0,
        );
        for Button(key, x, y, bw, bh) in self.layout.live_buttons() {
            let label = match key {
                p09::TARGET => p.target_label(),
                p09::BACK => if p.live_active() {
                    "Отмена · Esc"
                } else {
                    "Назад · Esc"
                }
                .into(),
                p09::ARM => if p.live_stopping() {
                    "Остановка…"
                } else if p.live_active() {
                    "Сеанс активен"
                } else if p.recovery_state
                    == pianino_neon::acapella::recovery::RecoveryState::Interrupted
                {
                    "Проверить восстановление"
                } else if p.recovery_state
                    == pianino_neon::acapella::recovery::RecoveryState::Unavailable
                {
                    "Проверить доступность"
                } else {
                    "Подготовить выступление"
                }
                .into(),
                p09::LIVE_STOP => "Стоп".into(),
                _ => String::new(),
            };
            if key == p.focus {
                self.round(x - 2, y - 2, bw + 4, bh + 4, 12, WHITE);
            }
            let primary = key == p09::ARM && !p.live_active();
            self.cta(x, y, bw, bh, primary);
            self.action_label(
                (x + 3, y + bh / 2, bw - 6),
                &label,
                if primary { BG } else { WHITE },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_acapella_pages_fit_supported_compact_layouts_without_button_overlap() {
        for (width, height, dpi) in [(850, 500, 96), (960, 600, 144), (1440, 900, 192)] {
            let layout = Layout::new(width, height, dpi);
            for buttons in [
                layout.acapella_buttons().to_vec(),
                layout.live_buttons().to_vec(),
                layout.p09_track_buttons().to_vec(),
                layout.calibration_buttons().to_vec(),
            ] {
                for (i, &Button(_, x, y, w, h)) in buttons.iter().enumerate() {
                    assert!(x >= 0 && y >= 0 && w > 0 && h > 0);
                    assert!(x + w <= layout.w && y + h <= layout.h);
                    for &Button(_, bx, by, bw, bh) in &buttons[..i] {
                        assert!(x + w <= bx || bx + bw <= x || y + h <= by || by + bh <= y);
                    }
                }
            }
        }
    }
}
