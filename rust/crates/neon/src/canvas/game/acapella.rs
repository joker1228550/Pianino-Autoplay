//! Compact configuration view with shared Neon drawing primitives.
//! Hit testing and painting use the same geometry at every DPI.
use super::*;
use pianino_neon::acapella::profile::key_label;

impl Layout {
    fn acapella_buttons(&self) -> [Button; 22] {
        let w = self.w;
        let h = self.h;
        let col = (w - 84) / 2;
        let l = 34;
        let r = 50 + col;
        let inner = col - 24;
        let half = (inner - 10) / 2;
        [
            Button(p09::ATTACH, l + 12, 132, inner - 95, 34),
            Button(p09::REMOVE, l + 12 + inner - 85, 132, 85, 34),
            Button(p09::ENABLED, l + 12, 180, inner, 34),
            Button(p09::VOLUME_DOWN, l + 12, 228, 46, 34),
            Button(p09::VOLUME_UP, l + 12 + inner - 46, 228, 46, 34),
            Button(p09::OFFSET_DOWN, l + 12, 276, 46, 34),
            Button(p09::OFFSET_UP, l + 12 + inner - 46, 276, 46, 34),
            Button(p09::NORMALIZE, l + 12, 324, inner, 34),
            Button(p09::MODE, r + 12, 132, inner, 34),
            Button(p09::VOCAL, r + 12, 180, inner - 75, 34),
            Button(p09::REFRESH, r + 12 + inner - 65, 180, 65, 34),
            Button(p09::MONITOR, r + 12, 228, inner, 34),
            Button(p09::VOICE, r + 12, 276, half, 34),
            Button(p09::AUTO_E, r + 12 + half + 10, 276, inner - half - 10, 34),
            Button(p09::ANALYZE, r + 12, 324, 100, 34),
            Button(p09::SAVE_TRACK, l + 12, 372, inner, 34),
            Button(p09::SAVE_PROFILE, r + 12, 372, inner, 34),
            Button(p09::BACK, 34, h - 54, 130, 36),
            Button(p09::PREVIEW, 176, h - 54, 144, 36),
            Button(p09::PREVIEW_STOP, 330, h - 54, 82, 36),
            Button(p09::SEEK_BACK, 422, h - 54, 64, 36),
            Button(p09::SEEK_FORWARD, 496, h - 54, 64, 36),
        ]
    }

    pub(super) fn acapella_hit(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = self.logical_point(x, y);
        self.acapella_buttons()
            .into_iter()
            .find(|b| b.hit(x, y))
            .map(|b| b.0)
    }
}

impl Canvas<'_> {
    pub(super) fn acapella(&mut self, p: &p09::Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        let col = (w - 84) / 2;
        self.label((298, 32, w - 332), "Акапелла · P09", 17, 700, WHITE, 0);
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
        self.label(
            (104, 293, col - 140),
            &format!("Смещение  {:+} мс", settings.map_or(0, |s| s.offset_ms)),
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
                p09::REMOVE => "Убрать".into(),
                p09::ENABLED => if settings.is_some_and(|s| s.enabled) {
                    "✓ Акапелла включена"
                } else {
                    "Акапелла выключена"
                }
                .into(),
                p09::VOLUME_DOWN | p09::OFFSET_DOWN => "−".into(),
                p09::VOLUME_UP | p09::OFFSET_UP => "+".into(),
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
                p09::AUTO_E => if p.profile.config.automatic_interaction {
                    "✓ Авто E"
                } else {
                    "Ручное E"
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
}
