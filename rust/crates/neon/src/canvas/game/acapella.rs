//! Compact configuration view with shared Neon drawing primitives.
//! Hit testing and painting use the same geometry at every DPI.
use super::*;
use pianino_neon::acapella::continuous_cue::CuePosition;
use pianino_neon::acapella::profile::{command_label, key_label};

// Shared logical regions are also projected into exact pixel hit boxes.
// Text slots reserve vertical space independently of the glyph rasterizer.
#[derive(Clone, Copy, Debug)]
struct Region(i32, i32, i32, i32);

impl Region {
    fn pixels(self, l: &Layout) -> Self {
        let Self(x, y, w, h) = self;
        Self(
            l.xpx(x),
            l.px(y),
            l.px(x + w) - l.px(x),
            l.px(y + h) - l.px(y),
        )
    }

    fn contains(self, x: i32, y: i32) -> bool {
        (self.0..self.0 + self.2).contains(&x) && (self.1..self.1 + self.3).contains(&y)
    }

    fn button(Button(_, x, y, w, h): Button, pad: i32) -> Self {
        Self(x - pad, y - pad, w + 2 * pad, h + 2 * pad)
    }

    #[cfg(test)]
    fn intersects(self, other: Self) -> bool {
        self.0 < other.0 + other.2
            && other.0 < self.0 + self.2
            && self.1 < other.1 + other.3
            && other.1 < self.1 + self.3
    }
}

#[derive(Clone, Copy, Debug)]
enum Slot {
    SettingsTitle,
    SettingsSong,
    Title,
    Song,
    PickerTitle,
    PickerCount,
    TrackHeading,
    RouteHeading,
    Volume,
    ModeHint,
    WaveDuration,
    WaveEmpty,
    SettingsStatus,
    LocalStatus,
    Route,
    CalName(i32),
    CalHint(i32),
    Seating,
    Lateness,
    CalSummary,
    Status,
    TracksHeading,
    TracksCount,
    TracksName,
    TracksFolder,
    TracksAvailability,
    TracksDuration,
    TracksRelated,
    TracksLink(i32),
    TracksHint,
    TargetHeading,
    TargetHint,
    Phase,
    Stats,
    CellLabel(i32),
    CellValue(i32),
    Time,
    Chord,
    LiveKeys,
    LiveHint,
    LiveTiming,
}

impl Layout {
    fn p09_slot(&self, slot: Slot) -> ((i32, i32, i32), i32, Region) {
        use Slot::*;
        let (w, h) = (self.w, self.h);
        let col = (w - 84) / 2;
        let cell = (w - 96) / 5;
        let (x, y, width, size) = match slot {
            SettingsTitle if self.workspace => (34, 77, 142, 16),
            SettingsTitle => (298, 32, w - 682, 17),
            SettingsSong if self.workspace => (184, 77, w - 570, 15),
            Title if self.workspace => (34, 86, 310, 17),
            Title => (298, 32, w - 332, 17),
            Song if self.workspace => (354, 86, w - 388, 16),
            SettingsSong | Song => (34, 86, w - 68, 18),
            PickerTitle if self.workspace => (48, 86, w - 352, 18),
            PickerTitle => (298, 32, w - 332, 18),
            PickerCount if self.workspace => (w - 280, 86, 232, 16),
            PickerCount => (48, 86, w - 96, 16),
            TrackHeading => (46, 118, col - 24, 13),
            RouteHeading => (62 + col, 118, col - 24, 13),
            Volume => (104, 245, col - 140, 15),
            ModeHint if self.workspace => (34, 95, w - 420, 12),
            ModeHint => (34, 62, w - 68, 12),
            WaveDuration => (2 * col - 26, 341, 58, 11),
            WaveEmpty => (174 + col + 3, 341, col - 142, 12),
            SettingsStatus => (34, h - 67, w - 68, 13),
            LocalStatus => (570, h - 36, w - 604, 13),
            Route if self.workspace => (354, 86, w - 580, 13),
            Route => (34, 86, w - 260, 15),
            CalName(y) => (48, y + 1, w - 364, 15),
            CalHint(y) => (48, y + 24, w - 364, 12),
            Seating => (w - 244, 231, 144, 15),
            Lateness => (w - 244, 305, 144, 15),
            CalSummary => (34, 360, w - 68, 13),
            Status => (34, h - 71, w - 68, 13),
            TracksHeading => (48, 126, w - 96, 15),
            TracksCount => (48, 198, w - 96, 13),
            TracksName => (128, 232, w - 256, 17),
            TracksFolder => (128, 260, w - 256, 12),
            TracksAvailability => (48, 284, (w - 112) / 2, 12),
            TracksDuration => ((w + 16) / 2, 284, (w - 112) / 2, 12),
            TracksRelated => (48, 306, w - 96, 13),
            TracksLink(row) => (48, 330 + row * 22, w - 330, 12),
            TracksHint => (34, 398, w - 68, 12),
            TargetHeading => (48, 124, w - 96, 14),
            TargetHint => (48, 195, w - 96, 12),
            Phase => (48, 236, (w - 96) / 2 - 8, 18),
            Stats => (w / 2, 236, w / 2 - 48, 13),
            CellLabel(i) => (48 + i * cell, 262, cell - 10, 13),
            CellValue(i) => (48 + i * cell, 282, cell - 10, 15),
            Time => (48, 332, (w - 96) / 2 - 8, 14),
            Chord => (w / 2, 332, w / 2 - 48, 14),
            LiveKeys => (34, 368, w - 68, 14),
            LiveHint => (34, 388, w - 68, 13),
            LiveTiming => (34, 408, w - 68, 12),
        };
        let height = size + 4;
        (
            (x, y, width),
            size,
            Region(x, y - height / 2, width, height),
        )
    }

    pub fn accessible_acapella_status(&self, page: p09::Page) -> crate::accessibility::Bounds {
        let slot = if page == p09::Page::Settings {
            Slot::SettingsStatus
        } else {
            Slot::Status
        };
        let Region(x, y, width, height) = self.p09_slot(slot).2;
        self.accessible_rect(x, y, width, height)
    }

    pub(crate) fn accessible_live_cell(&self, index: i32) -> crate::accessibility::Bounds {
        let Region(x, y, w, h) = self.p09_slot(Slot::CellValue(index)).2;
        self.accessible_rect(x, y, w, h)
    }

    pub(crate) fn accessible_live_preflight(&self, index: usize) -> crate::accessibility::Bounds {
        let slot = [Slot::LiveKeys, Slot::LiveHint, Slot::LiveTiming][index];
        let Region(x, y, w, h) = self.p09_slot(slot).2;
        self.accessible_rect(x, y, w, h)
    }

    fn p09_wave_plot(&self) -> Region {
        let col = (self.w - 84) / 2;
        Region(180 + col, 330, col - 216, 22)
    }

    fn p09_wave_frame(&self, x: i32, y: i32, duration: u64) -> Option<u64> {
        let plot = self.p09_wave_plot().pixels(self);
        if !plot.contains(x, y) || plot.2 < 2 || duration == 0 {
            return None;
        }
        let offset = (x - plot.0) as u128;
        let width = (plot.2 - 1) as u128;
        Some(((offset * u128::from(duration) + width / 2) / width) as u64)
    }

    pub(crate) fn game_wave_seek(&self, app: &App, x: i32, y: i32) -> Option<u64> {
        let panel = app.game.acapella.as_ref()?;
        if panel.page != p09::Page::Settings || panel.report.is_none() || panel.picker.is_some() {
            return None;
        }
        self.p09_wave_frame(x, y, panel.preview_position()?.1)
    }

    fn p09_meter(&self) -> Region {
        let cell = (self.w - 96) / 5;
        Region(48 + 2 * cell, 295, cell - 18, 3)
    }

    fn p09_progress(&self) -> Region {
        Region(48, 306, self.w - 96, 6)
    }
}

impl Layout {
    fn p09_exit_buttons(&self) -> [Button; 4] {
        let col = (self.w - 108) / 2;
        [
            Button(p09::SAVE_TRACK, 48, 300, col, 38),
            Button(p09::SAVE_PROFILE, 60 + col, 300, col, 38),
            Button(p09::EXIT_DISCARD, 48, 350, col, 38),
            Button(p09::EXIT_KEEP, 60 + col, 350, col, 38),
        ]
    }

    fn p09_removal_buttons(&self) -> [Button; 2] {
        let [_, _, confirm, cancel] = self.p09_exit_buttons();
        [
            Button(
                p09::REMOVE_CONFIRM,
                confirm.1,
                confirm.2,
                confirm.3,
                confirm.4,
            ),
            Button(p09::REMOVE_CANCEL, cancel.1, cancel.2, cancel.3, cancel.4),
        ]
    }

    pub(crate) fn accessible_p09_exit_text(&self) -> [crate::accessibility::Bounds; 6] {
        [126, 166, 204, 240, 276, self.h - 83]
            .map(|y| self.accessible_rect(48, y - 12, self.w - 96, 24))
    }

    fn acapella_buttons(&self) -> [Button; 33] {
        let w = self.w;
        let h = self.h;
        let col = (w - 84) / 2;
        let l = 34;
        let r = 50 + col;
        let inner = col - 24;
        let third = (inner - 20) / 3;
        let nav_top = if self.workspace { 70 } else { 15 };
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
            Button(p09::MODE, r + 12, 132, third, 34),
            Button(p09::MODE_MANUAL, r + 22 + third, 132, third, 34),
            Button(
                p09::MODE_CHORDS,
                r + 32 + 2 * third,
                132,
                inner - 2 * third - 20,
                34,
            ),
            Button(p09::VOCAL, r + 12, 180, inner - 110, 34),
            Button(p09::REFRESH, r + 12 + inner - 100, 180, 100, 34),
            Button(p09::MONITOR, r + 12, 228, inner - 124, 34),
            Button(p09::CABLE_TEST, r + 12 + inner - 114, 228, 114, 34),
            Button(p09::VOICE, r + 12, 276, third, 34),
            Button(p09::INTERACTION, r + 22 + third, 276, third, 34),
            Button(
                p09::AUTO_E,
                r + 32 + 2 * third,
                276,
                inner - 2 * third - 20,
                34,
            ),
            Button(p09::ANALYZE, r + 12, 322, 100, 30),
            Button(p09::SAVE_TRACK, l + 12, 382, inner, 34),
            Button(p09::COMMAND_START, r + 12, 358, (inner - 12) / 2, 28),
            Button(
                p09::TARGET,
                r + 24 + (inner - 12) / 2,
                358,
                inner - 12 - (inner - 12) / 2,
                28,
            ),
            Button(p09::SAVE_PROFILE, r + 12, 392, inner, 28),
            Button(p09::BACK, 34, h - 54, 130, 36),
            Button(p09::PREVIEW, 176, h - 54, 144, 36),
            Button(p09::PREVIEW_STOP, 330, h - 54, 82, 36),
            Button(p09::SEEK_BACK, 422, h - 54, 64, 36),
            Button(p09::SEEK_FORWARD, 496, h - 54, 64, 36),
            Button(p09::SHOW_CALIBRATION, w - 374, nav_top, 150, 34),
            Button(p09::SHOW_LIVE, w - 214, nav_top, 180, 34),
        ]
    }

    fn p09_track_buttons(&self) -> [Button; 10] {
        let w = self.w;
        let h = self.h;
        [
            Button(p09::TRACK_SEARCH, 48, 146, w - 300, 32),
            Button(p09::TRACK_PREV, 48, 220, 70, 40),
            Button(p09::TRACK_NEXT, w - 118, 220, 70, 40),
            Button(p09::TRACK_CHOOSE, 174, h - 54, 168, 36),
            // UIA uses this order for Tab after SetFocus. Keep the linked
            // composition pages in the same position as Page::Tracks so
            // changing the input route cannot skip the next enabled page.
            Button(p09::TRACK_LINKS_PREV, w - 232, 318, 88, 28),
            Button(p09::TRACK_LINKS_NEXT, w - 136, 318, 88, 28),
            Button(p09::TRACK_USE, w - 214, h - 54, 180, 36),
            Button(p09::TRACK_REFRESH, w - 370, h - 54, 146, 36),
            Button(p09::TRACK_ADD, w - 240, 146, 192, 32),
            Button(p09::BACK, 34, h - 54, 130, 36),
        ]
    }

    pub(crate) fn accessible_p09_track_details(&self) -> [crate::accessibility::Bounds; 6] {
        [
            Slot::TracksCount,
            Slot::TracksName,
            Slot::TracksFolder,
            Slot::TracksAvailability,
            Slot::TracksDuration,
            Slot::TracksRelated,
        ]
        .map(|slot| {
            let Region(x, y, w, h) = self.p09_slot(slot).2;
            self.accessible_rect(x, y, w, h)
        })
    }

    pub(crate) fn accessible_p09_track_link(&self, index: usize) -> crate::accessibility::Bounds {
        let Region(x, y, w, h) = self.p09_slot(Slot::TracksLink(index as i32)).2;
        self.accessible_rect(x, y, w, h)
    }

    fn live_buttons(&self) -> [Button; 7] {
        [
            Button(p09::TARGET, 48, 144, self.w - 96, 40),
            Button(p09::BACK, 34, self.h - 54, 120, 36),
            Button(p09::EXPORT_REPORT, 164, self.h - 54, 110, 36),
            Button(p09::ARM, self.w - 554, self.h - 54, 130, 36),
            Button(p09::ARM_MIDI, self.w - 414, self.h - 54, 126, 36),
            Button(p09::ARM_MANUAL, self.w - 278, self.h - 54, 146, 36),
            Button(p09::LIVE_STOP, self.w - 122, self.h - 54, 88, 36),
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

    fn p09_picker_buttons(&self, picker: &p09::picker::Picker) -> Vec<Button> {
        use p09::picker::{CANCEL, NEXT, PREVIOUS, ROW};
        let mut rows: Vec<_> = picker
            .visible()
            .enumerate()
            .map(|(i, index)| Button(ROW + index, 48, 126 + i as i32 * 44, self.w - 96, 36))
            .collect();
        rows.extend([
            Button(CANCEL, 34, self.h - 54, 140, 36),
            Button(PREVIOUS, self.w - 350, self.h - 54, 150, 36),
            Button(NEXT, self.w - 190, self.h - 54, 156, 36),
        ]);
        rows
    }

    pub(crate) fn accessible_picker_heading(&self) -> crate::accessibility::Bounds {
        let Region(x, y, w, h) = self.p09_slot(Slot::PickerTitle).2;
        self.accessible_rect(x, y, w, h)
    }

    pub(crate) fn accessible_picker_count(&self) -> crate::accessibility::Bounds {
        let Region(x, y, w, h) = self.p09_slot(Slot::PickerCount).2;
        self.accessible_rect(x, y, w, h)
    }

    pub(crate) fn accessible_p09_current_buttons(
        &self,
        panel: &p09::Panel,
    ) -> Vec<(usize, crate::accessibility::Bounds)> {
        if panel.removal_pending() {
            self.p09_removal_buttons()
                .into_iter()
                .map(|Button(key, x, y, w, h)| (key, self.accessible_rect(x, y, w, h)))
                .collect()
        } else if panel.exit_pending() {
            self.p09_exit_buttons()
                .into_iter()
                .map(|Button(key, x, y, w, h)| (key, self.accessible_rect(x, y, w, h)))
                .collect()
        } else if let Some(picker) = &panel.picker {
            self.p09_picker_buttons(picker)
                .into_iter()
                .map(|Button(key, x, y, w, h)| (key, self.accessible_rect(x, y, w, h)))
                .collect()
        } else {
            self.accessible_p09_buttons(panel.page)
        }
    }

    pub(super) fn p09_current_hit(&self, panel: &p09::Panel, x: i32, y: i32) -> Option<usize> {
        if panel.removal_pending() {
            self.p09_removal_buttons()
                .into_iter()
                .find(|b| Region::button(*b, 0).pixels(self).contains(x, y))
                .map(|b| b.0)
        } else if panel.exit_pending() {
            self.p09_exit_buttons()
                .into_iter()
                .find(|b| Region::button(*b, 0).pixels(self).contains(x, y))
                .map(|b| b.0)
        } else if let Some(picker) = &panel.picker {
            self.p09_picker_buttons(picker)
                .into_iter()
                .find(|b| Region::button(*b, 0).pixels(self).contains(x, y))
                .map(|b| b.0)
        } else {
            self.acapella_hit(panel.page, x, y)
        }
    }

    pub(crate) fn accessible_p09_buttons(
        &self,
        page: p09::Page,
    ) -> Vec<(usize, crate::accessibility::Bounds)> {
        let buttons = match page {
            p09::Page::Settings => self.acapella_buttons().to_vec(),
            p09::Page::Calibration => self.calibration_buttons().to_vec(),
            p09::Page::Tracks => self.p09_track_buttons().to_vec(),
            p09::Page::Live => self.live_buttons().to_vec(),
        };
        buttons
            .into_iter()
            .map(|Button(key, x, y, w, h)| (key, self.accessible_rect(x, y, w, h)))
            .collect()
    }

    pub(super) fn acapella_hit(&self, page: p09::Page, x: i32, y: i32) -> Option<usize> {
        let hit = |b: &Button| Region::button(*b, 0).pixels(self).contains(x, y);
        match page {
            p09::Page::Live => self.live_buttons().into_iter().find(hit),
            p09::Page::Tracks => self.p09_track_buttons().into_iter().find(hit),
            p09::Page::Calibration => self.calibration_buttons().into_iter().find(hit),
            p09::Page::Settings => self.acapella_buttons().into_iter().find(hit),
        }
        .map(|b| b.0)
    }
}

fn compact_key_label(key: pianino_neon::acapella::voice_key::PhysicalKey) -> String {
    match key.0 {
        0x38 => "LAlt".into(),
        0xe049 => "PgUp".into(),
        0xe051 => "PgDn".into(),
        _ => key_label(key),
    }
}

fn p09_clock(frame: u64) -> String {
    let ms = u128::from(frame) * 1000 / u128::from(RATE);
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

impl Canvas<'_> {
    fn p09_button(&mut self, p: &p09::Panel, button: Button, label: &str, primary: bool) {
        let Button(key, x, y, w, h) = button;
        let enabled = p.button_enabled(key);
        if enabled && p.focused() == Some(key) {
            self.round(x - 2, y - 2, w + 4, h + 4, 12, WHITE);
        }
        let primary = primary && enabled;
        let color = if !enabled {
            self.round(x, y, w, h, 11, 0x24283f);
            0x929ab5
        } else {
            self.cta(x, y, w, h, primary);
            if primary { BG } else { WHITE }
        };
        self.action_label_as(
            if enabled {
                Role::Text
            } else {
                Role::DisabledText
            },
            (x + 3, y + h / 2, w - 6),
            label,
            color,
        );
    }

    fn p09_label(&mut self, slot: Slot, text: &str, weight: i32, color: u32, align: i32) {
        let (pos, size, region) = self.layout.p09_slot(slot);
        let Region(_, top, _, height) = region;
        HudFace {
            pixels: self.bitmap.pixels_mut(),
            width: self.layout.width,
            height: self.layout.height,
            scale: self.layout.scale,
            scale_y: self.layout.scale,
            letters: self.letters,
            palette: self.palette,
            text_role: Role::Text,
        }
        .bounded_text(
            (pos.0 + self.layout.offset, pos.1, pos.2),
            text,
            (size, weight),
            color,
            align,
            (top, top + height),
        );
    }

    fn acapella_picker(&mut self, p: &p09::Panel, picker: &p09::picker::Picker) {
        let w = self.layout.w;
        let h = self.layout.h;
        self.p09_label(Slot::PickerTitle, picker.kind.title(), 700, WHITE, 0);
        self.p09_label(
            Slot::PickerCount,
            &picker.count_label(),
            700,
            CYAN,
            if self.layout.workspace { 2 } else { 0 },
        );
        self.round(34, 110, w - 68, h - 190, 12, 0x171932);
        for button in self.layout.p09_picker_buttons(picker) {
            if let Some(label) = picker.label(button.0) {
                self.p09_button(p, button, &label, label.starts_with('✓'));
            }
        }
        self.label(
            (48, h - 73, w - 96),
            match picker.kind {
                p09::picker::Kind::Target => "Выберите точное окно. Это не запускает исполнение.",
                p09::picker::Kind::Track => {
                    "Выберите дорожку. Для привязки подтвердите выбор отдельно."
                }
                _ => "Выберите вариант или отмените. Изменения сохраняются отдельно.",
            },
            13,
            600,
            MUTED,
            0,
        );
    }

    pub(super) fn acapella(&mut self, p: &p09::Panel) {
        if p.removal_pending() {
            return self.acapella_removal(p);
        }
        if p.exit_pending() {
            return self.acapella_exit(p);
        }
        if let Some(picker) = &p.picker {
            return self.acapella_picker(p, picker);
        }
        match p.page {
            p09::Page::Live => return self.acapella_live(p),
            p09::Page::Calibration => return self.acapella_calibration(p),
            p09::Page::Tracks => return self.acapella_tracks(p),
            p09::Page::Settings => {}
        }
        let w = self.layout.w;
        let col = (w - 84) / 2;
        self.p09_label(Slot::SettingsTitle, "Игра / MP3", 700, WHITE, 0);
        let mode_hint = if self.layout.workspace
            && p.profile.mode == pianino_neon::acapella::profile::Mode::Automatic
        {
            "Авто: Pianino играет MIDI; вокал выбирается перед запуском."
        } else {
            p.mode_hint()
        };
        self.p09_label(Slot::ModeHint, mode_hint, 600, MUTED, 0);
        self.p09_label(Slot::SettingsSong, &p.title, 700, WHITE, 0);
        self.round(34, 104, col, 318, 12, 0x171932);
        self.round(50 + col, 104, col, 318, 12, 0x171932);
        self.p09_label(Slot::TrackHeading, "1. Вокальная дорожка", 700, CYAN, 0);
        self.p09_label(
            Slot::RouteHeading,
            "2. Режим, звук и окно игры",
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
                || "+ Добавить MP3 / WAV".into(),
                |name| format!("Заменить · {}", name.to_string_lossy()),
            );
        let vocal = p.endpoint_label(p.profile.vocal.as_deref(), false);
        let monitor = p.endpoint_label(p.profile.monitor.as_deref(), true);
        let voice = compact_key_label(p.profile.config.voice.physical());
        self.p09_label(
            Slot::Volume,
            &format!("Громкость  {}%", settings.map_or(100, |s| s.volume)),
            600,
            WHITE,
            1,
        );
        let wx = 174 + col;
        let ww = col - 136;
        self.round(wx, 324, ww, 34, 8, 0x20233e);
        if let Some(report) = &p.report {
            let bins = report.bins();
            let Region(plot_x, plot_y, plot_width, plot_height) = self.layout.p09_wave_plot();
            let columns = plot_width.clamp(1, 512) as usize;
            for i in 0..columns {
                let lo = i * bins.len() / columns;
                let hi = ((i + 1) * bins.len()).div_ceil(columns).min(bins.len());
                let peaks = &bins[lo..hi];
                let min = peaks.iter().map(|b| b.min).min().unwrap_or(0);
                let max = peaks.iter().map(|b| b.max).max().unwrap_or(0);
                let x = plot_x + i as i32 * plot_width / columns as i32;
                let y = |v: i16| plot_y + plot_height / 2 - i32::from(v) * 10 / 32768;
                let top = y(max);
                self.bar(x, top, 1, (y(min) - top + 1).max(1), CYAN);
            }
            if let Some((at, duration)) = p.preview_position()
                && duration != 0
            {
                let cursor = (u128::from(at.min(duration)) * (plot_width - 1) as u128
                    / u128::from(duration)) as i32;
                // Intentional overlay: a single playhead inside the plot.
                self.bar(plot_x + cursor, plot_y, 1, plot_height, WHITE);
            }
            let seconds = report.analysis().frames / u64::from(RATE);
            self.p09_label(
                Slot::WaveDuration,
                &format!("{:02}:{:02}", seconds / 60, seconds % 60),
                600,
                WHITE,
                2,
            );
        } else {
            self.p09_label(Slot::WaveEmpty, "Нет анализа", 600, MUTED, 1);
        }
        for Button(key, x, y, bw, bh) in self.layout.acapella_buttons() {
            let label = match key {
                p09::ATTACH => track.clone(),
                p09::RELOCATE => "Найти".into(),
                p09::REMOVE => "Убрать".into(),
                p09::ENABLED => match settings {
                    Some(s) if s.enabled => "✓ Акапелла включена",
                    Some(_) => "Включить акапеллу",
                    None => "Сначала добавьте аудиофайл",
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
                p09::MODE | p09::MODE_MANUAL | p09::MODE_CHORDS => {
                    p09::mode_button_label(key, p.profile.mode)
                }
                p09::VOCAL => format!("Выход MP3: {vocal}"),
                p09::MONITOR => format!("Наушники: {monitor}"),
                p09::CABLE_TEST => if p.cable_test_active() {
                    "Стоп теста"
                } else {
                    "Тест выхода"
                }
                .into(),
                p09::REFRESH => "Обновить".into(),
                p09::VOICE => format!("Микр.: {voice} ▾"),
                p09::INTERACTION => format!("Вход: {} ▾", key_label(p.profile.config.interaction)),
                p09::AUTO_E => if p.profile.config.automatic_interaction {
                    "Автопосадка ✓"
                } else {
                    "Посадка вручную"
                }
                .into(),
                p09::COMMAND_START => {
                    format!("Старт: {} ▾", command_label(p.profile.commands.start))
                }
                p09::TARGET => if p.has_target() {
                    "Окно выбрано ✓"
                } else {
                    "Выбрать окно…"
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
                p09::BACK => if p.checking() || p.preview_active() {
                    "Отмена · Esc"
                } else {
                    "Назад · Esc"
                }
                .into(),
                p09::PREVIEW => if p.preview_stopping() {
                    "Остановка…"
                } else if !p.preview_active() {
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
                p09::SHOW_LIVE => "3. Запуск в игре →".into(),
                _ => String::new(),
            };
            self.p09_button(
                p,
                Button(key, x, y, bw, bh),
                &label,
                matches!(key, p09::SAVE_PROFILE | p09::SAVE_TRACK | p09::SHOW_LIVE)
                    || p09::mode_for_button(key) == Some(p.profile.mode),
            );
        }
        self.p09_label(
            Slot::SettingsStatus,
            &p.status,
            600,
            if p.error { PINK } else { MUTED },
            0,
        );
        let local = if p.preview_active() && p.preview_status.is_none() {
            "Проверка файла".into()
        } else if let Some((at, duration)) = p.preview_position() {
            format!("{} / {}", p09_clock(at), p09_clock(duration))
        } else {
            "Только монитор · локально".into()
        };
        self.p09_label(Slot::LocalStatus, &local, 600, MUTED, 2);
    }

    fn acapella_removal(&mut self, p: &p09::Panel) {
        let w = self.layout.w;
        self.round(34, 104, w - 68, self.layout.h - 160, 12, 0x171932);
        self.label(
            (48, 126, w - 96),
            "Отвязать вокал от композиции?",
            18,
            700,
            WHITE,
            0,
        );
        for (line, y) in p.removal_lines().into_iter().zip([166, 204, 240, 276]) {
            self.label((48, y, w - 96), &line, 13, 600, MUTED, 0);
        }
        for button in self.layout.p09_removal_buttons() {
            self.p09_button(
                p,
                button,
                if button.0 == p09::REMOVE_CONFIRM {
                    "Отвязать в черновике"
                } else {
                    "Оставить привязку"
                },
                button.0 == p09::REMOVE_CANCEL,
            );
        }
        self.label(
            (48, self.layout.h - 83, w - 96),
            &p.status,
            13,
            600,
            CYAN,
            0,
        );
    }

    fn acapella_exit(&mut self, p: &p09::Panel) {
        let w = self.layout.w;
        self.round(34, 104, w - 68, self.layout.h - 160, 12, 0x171932);
        self.label(
            (48, 126, w - 96),
            "Сохранить изменения перед выходом?",
            18,
            700,
            WHITE,
            0,
        );
        for (line, y) in p.exit_lines().into_iter().zip([166, 204, 240, 276]) {
            self.label((48, y, w - 96), &line, 13, 600, MUTED, 0);
        }
        for button in self.layout.p09_exit_buttons() {
            let label = match button.0 {
                p09::SAVE_TRACK => "Сохранить привязку",
                p09::SAVE_PROFILE => "Сохранить профиль",
                p09::EXIT_DISCARD => "Отбросить несохранённое",
                p09::EXIT_KEEP => "Продолжить настройку",
                _ => unreachable!(),
            };
            self.p09_button(p, button, label, button.0 == p09::EXIT_KEEP);
        }
        self.label(
            (48, self.layout.h - 83, w - 96),
            &p.status,
            13,
            600,
            if p.error { PINK } else { CYAN },
            0,
        );
    }

    fn acapella_calibration(&mut self, p: &p09::Panel) {
        let w = self.layout.w;
        self.p09_label(Slot::Title, "Акапелла · Калибровка", 700, WHITE, 0);
        let route = p.endpoint_label(p.profile.vocal.as_deref(), false);
        self.p09_label(
            Slot::Route,
            &format!("Основной выход: {route}"),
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
            self.p09_label(Slot::CalName(y), name, 700, CYAN, 0);
            self.p09_label(Slot::CalHint(y), hint, 600, MUTED, 0);
        }
        self.p09_label(
            Slot::Seating,
            &format!("{} мс", p.profile.config.seating_ms),
            700,
            WHITE,
            1,
        );
        self.p09_label(
            Slot::Lateness,
            &format!("{} мс", p.profile.max_late_ms),
            700,
            WHITE,
            1,
        );
        self.p09_label(
            Slot::CalSummary,
            &format!(
                "Голос → 1000 мс → {}. Поправка задаётся вручную.",
                key_label(p.profile.config.interaction)
            ),
            600,
            MUTED,
            0,
        );
        self.p09_label(
            Slot::Status,
            &p.status,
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
                p09::COMMAND_START => format!("Старт: {}", command_label(p.profile.commands.start)),
                p09::COMMAND_PAUSE => format!("Пауза: {}", command_label(p.profile.commands.pause)),
                p09::COMMAND_STOP => format!("Стоп: {}", command_label(p.profile.commands.stop)),
                p09::RESET_TIMING => "Сбросить задержки".into(),
                p09::SAVE_PROFILE if p.profile_changed() => "Сохранить *".into(),
                p09::SAVE_PROFILE => "Сохранить профиль".into(),
                p09::BACK => "Назад · Esc".into(),
                _ => String::new(),
            };
            self.p09_button(
                p,
                Button(key, x, y, bw, bh),
                &label,
                key == p09::SAVE_PROFILE,
            );
        }
    }

    fn acapella_tracks(&mut self, p: &p09::Panel) {
        let w = self.layout.w;
        self.p09_label(Slot::Title, "Акапелла · Библиотека вокала", 700, WHITE, 0);
        self.p09_label(Slot::Song, &p.title, 700, WHITE, 0);
        self.round(34, 104, w - 68, 308, 12, 0x171932);
        self.p09_label(
            Slot::TracksHeading,
            "Сохранённые аудиодорожки",
            700,
            CYAN,
            0,
        );
        let track = p.track_view.selected(&p.catalog.tracks);
        self.p09_label(Slot::TracksCount, &p.track_count_label(), 600, MUTED, 1);
        self.p09_label(Slot::TracksName, &p.track_label(), 700, WHITE, 1);
        if let Some(track) = track {
            let folder = track
                .path()
                .parent()
                .map_or_else(String::new, |path| path.to_string_lossy().into_owned());
            self.p09_label(Slot::TracksFolder, &folder, 500, MUTED, 1);
        }
        self.p09_label(
            Slot::TracksAvailability,
            p.track_availability_label(),
            600,
            MUTED,
            1,
        );
        self.p09_label(
            Slot::TracksDuration,
            &p.track_duration_label(),
            600,
            WHITE,
            0,
        );
        self.p09_label(Slot::TracksRelated, &p.track_related_label(), 600, CYAN, 0);
        for (index, (_, link)) in p.track_related_rows().enumerate() {
            self.p09_label(Slot::TracksLink(index as i32), &link.label, 500, WHITE, 0);
        }
        self.p09_label(
            Slot::TracksHint,
            "Обновить проверяет выбранный файл. Привязка сохраняется отдельно.",
            600,
            WHITE,
            0,
        );
        self.p09_label(
            Slot::Status,
            &p.status,
            600,
            if p.error { PINK } else { WHITE },
            0,
        );
        for Button(key, x, y, bw, bh) in self.layout.p09_track_buttons() {
            if key == p09::TRACK_SEARCH {
                self.p09_track_search(p, Button(key, x, y, bw, bh));
                continue;
            }
            let label = match key {
                p09::TRACK_ADD => "Добавить файл",
                p09::TRACK_PREV => "‹",
                p09::TRACK_NEXT => "›",
                p09::TRACK_CHOOSE => "Список дорожек",
                p09::TRACK_REFRESH => "Обновить",
                p09::TRACK_USE => "Привязать",
                p09::TRACK_LINKS_PREV => "Связи ‹",
                p09::TRACK_LINKS_NEXT => "Связи ›",
                _ => "Назад · Esc",
            };
            self.p09_button(p, Button(key, x, y, bw, bh), label, key == p09::TRACK_USE);
        }
    }

    fn p09_track_search(&mut self, p: &p09::Panel, Button(key, x, y, w, h): Button) {
        let enabled = p.button_enabled(key);
        let focused = p.focused() == Some(key);
        self.round(x, y, w, h, 7, if focused { CYAN } else { 0x414660 });
        self.round(x + 1, y + 1, w - 2, h - 2, 6, SURFACE);
        let query = p.track_view.query();
        if query.is_empty() {
            self.label(
                (x + 10, y + h / 2, w - 20),
                "Поиск по названию файла…",
                13,
                500,
                MUTED,
                0,
            );
        } else {
            // Keep the caret in view even for a bounded long filename.
            let mut first = 0;
            while first < p.track_view.caret()
                && self.measured(&query[first..p.track_view.caret()], 13, 500, y + h / 2) > w - 28
            {
                first += query[first..].chars().next().unwrap().len_utf8();
            }
            if focused {
                let range = p.track_view.selection();
                let start = range.start.max(first);
                let end = range.end.max(first);
                let a = self
                    .measured(&query[first..start], 13, 500, y + h / 2)
                    .min(w - 20);
                let b = self
                    .measured(&query[first..end], 13, 500, y + h / 2)
                    .min(w - 20);
                if b > a {
                    self.round(x + 10 + a, y + 5, b - a, h - 10, 2, 0x295578);
                }
            }
            self.label(
                (x + 10, y + h / 2, w - 20),
                &query[first..],
                13,
                500,
                if enabled { WHITE } else { MUTED },
                0,
            );
            if focused {
                let caret = self
                    .measured(&query[first..p.track_view.caret()], 13, 500, y + h / 2)
                    .min(w - 20);
                self.round(x + 10 + caret, y + 6, 1, h - 12, 0, CYAN);
            }
        }
    }

    fn acapella_live(&mut self, p: &p09::Panel) {
        use pianino_neon::acapella::{launch::Stage, live::Phase};
        let w = self.layout.w;
        if p.manual_status.is_some() {
            return self.acapella_manual(p);
        }
        if p.midi_status.is_some() {
            return self.acapella_midi(p);
        }
        let s = p.live_status.as_ref();
        self.p09_label(Slot::Title, "Игра · Выступление", 700, WHITE, 0);
        self.p09_label(Slot::Song, &p.title, 700, WHITE, 0);
        self.round(34, 104, w - 68, 98, 12, 0x171932);
        self.p09_label(Slot::TargetHeading, "Окно игрового процесса", 700, CYAN, 0);
        let preflight = p.preflight_lines();
        let target_hint = if preflight.is_some() {
            if p.has_target() {
                "Окно выбрано. Оно будет повторно проверено при подготовке."
            } else {
                "Выберите игровое окно и способ исполнения."
            }
        } else {
            p.readiness_hint()
        };
        self.p09_label(Slot::TargetHint, target_hint, 600, MUTED, 0);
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
                Stage::Paused => {
                    if s.is_some_and(|s| s.seeking) {
                        "Перемотка…"
                    } else {
                        "Пауза"
                    }
                }
                Stage::Stopping | Stage::CleanupFailed => "Очистка",
                Stage::Completed => "Завершено",
                Stage::Stopped => "Остановлено",
                Stage::Error => "Ошибка",
            },
        };
        if let Some(stats) = s.and_then(|s| s.timing) {
            self.p09_label(Slot::Phase, phase, 700, WHITE, 0);
            let lag = stats.max_due_lag_frames as f64 * 1000.0 / f64::from(RATE);
            self.p09_label(
                Slot::Stats,
                &format!(
                    "События {}/{} · Δ max {:.1} мс",
                    stats.processed, stats.total, lag
                ),
                600,
                if stats.deadline_failed { PINK } else { MUTED },
                2,
            );
        } else {
            self.p09_label(Slot::Phase, phase, 700, WHITE, 0);
            if let Some(chord) = s.and_then(|s| s.chord_keys) {
                self.p09_label(
                    Slot::Stats,
                    &format!(
                        "Осталось {}/{} · Shift: верхний знак",
                        chord.remaining(),
                        chord.total()
                    ),
                    600,
                    CYAN,
                    2,
                );
            } else if let Some(cue) = s.and_then(|s| s.continuous_cue) {
                self.p09_label(
                    Slot::Stats,
                    &format!(
                        "Ориентир {} / {} · без ожидания",
                        cue.ordinal.saturating_add(1).min(cue.total),
                        cue.total
                    ),
                    600,
                    CYAN,
                    2,
                );
            }
        }
        use p09::indicators::Tone;
        for (i, cell) in p.live_indicators().into_iter().enumerate() {
            self.p09_label(Slot::CellLabel(i as i32), cell.label, 600, MUTED, 0);
            let color = match cell.tone {
                Tone::Neutral => MUTED,
                Tone::Active => CYAN,
                Tone::Error => PINK,
            };
            self.p09_label(Slot::CellValue(i as i32), cell.value, 700, color, 0);
        }
        let signal = s.map_or(0, |s| s.signal_peak);
        let Region(meter_x, meter_y, meter_width, meter_height) = self.layout.p09_meter();
        self.round(meter_x, meter_y, meter_width, meter_height, 1, 0x343855);
        let filled = (i32::from(signal) * meter_width / 32768).min(meter_width);
        if filled > 0 {
            self.round(meter_x, meter_y, filled, meter_height, 1, CYAN);
        }
        let progress = s.map_or(0, |s| {
            if s.duration == 0 {
                0
            } else {
                (u128::from(s.frame.min(s.duration)) * (w - 96) as u128 / u128::from(s.duration))
                    as i32
            }
        });
        let Region(px, py, pw, ph) = self.layout.p09_progress();
        self.round(px, py, pw, ph, 3, 0x343855);
        if progress > 0 {
            self.round(px, py, progress, ph, 3, CYAN);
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
        self.p09_label(Slot::Time, &time, 600, WHITE, 0);
        let chord = s.and_then(|s| s.chord).map_or_else(
            || p.profile.mode.label().into(),
            |(n, total)| format!("Аккорды {n} / {total}"),
        );
        self.p09_label(Slot::Chord, &chord, 600, MUTED, 2);
        let hints = if p.live_active() {
            format!(
                "Панель мышью · клавиши: старт {} · пауза {} · стоп {}",
                command_label(p.profile.commands.start),
                command_label(p.profile.commands.pause),
                command_label(p.profile.commands.stop)
            )
        } else {
            format!(
                "Только MIDI: старт {} · пауза {} · стоп {}",
                p.midi_commands.label(0),
                p.midi_commands.label(1),
                p.midi_commands.label(2)
            )
        };
        if let Some(lines) = &preflight {
            for (slot, line) in [Slot::LiveKeys, Slot::LiveHint, Slot::LiveTiming]
                .into_iter()
                .zip(lines)
            {
                let color = match line.tone {
                    Tone::Error => PINK,
                    Tone::Active => CYAN,
                    Tone::Neutral => MUTED,
                };
                self.p09_label(slot, &line.text, 600, color, 0);
            }
        } else {
            self.p09_label(Slot::LiveKeys, &hints, 600, CYAN, 0);
        }
        if preflight.is_some() {
            // The shared preflight projection already occupies these slots.
        } else if !p.live_active() {
            self.p09_label(Slot::LiveHint, p.midi_readiness_hint(), 600, MUTED, 0);
        } else if s.is_some_and(|s| s.seeking) {
            self.p09_label(Slot::LiveHint, "Готовим новую позицию MIDI и вокала. Стоп доступен; продолжение — после перемотки.", 600, CYAN, 0);
        } else if let Some((state, chord)) = s.and_then(|s| s.chord_keys.map(|keys| (s, keys))) {
            let prefix = if state.waiting {
                "Нажмите"
            } else if state.phase == Phase::Running(Stage::Paused) {
                "После паузы"
            } else {
                "Следом"
            };
            self.p09_label(
                Slot::LiveHint,
                &format!("{prefix}: {}", p.chord_labels(chord)),
                600,
                if state.waiting { CYAN } else { MUTED },
                0,
            );
        } else if let Some(cue) = s.and_then(|s| s.continuous_cue) {
            let hint = match cue.position {
                CuePosition::BeforeMidi => {
                    "Вступление вокала · следующий аккорд показан на игровой панели."
                }
                CuePosition::Upcoming => {
                    "Следующий аккорд показан на игровой панели. Общая шкала идёт непрерывно."
                }
                CuePosition::Current => {
                    "Текущая группа нот показана на игровой панели. Нажатия не останавливают шкалу."
                }
                CuePosition::Rest => "Группы нот закончились; продолжается оставшаяся часть MIDI.",
                CuePosition::Completed => {
                    "MIDI завершён; выступление ждёт завершения вокальной дорожки."
                }
            };
            self.p09_label(Slot::LiveHint, hint, 600, MUTED, 0);
        } else {
            self.p09_label(
                Slot::LiveHint,
                if s.is_some_and(|s| s.timing.is_some()) {
                    "MIC — клавиша; AUDIO — выход; VOCAL — PCM; Δ — сроки, не звук игры."
                } else {
                    "MIC — клавиша; AUDIO — выход; VOCAL — PCM, не звук игры."
                },
                600,
                MUTED,
                0,
            );
        }
        if preflight.is_none()
            && let Some(t) = s.map(|s| s.start_timing).filter(|t| t.voice_ms.is_some())
        {
            let ms = |at| t.since_voice(at).map_or("—".into(), |v| v.to_string());
            let entry = t.interaction_down_ms.or(t.manual_ready_ms);
            self.p09_label(
                Slot::LiveTiming,
                &format!(
                    "От PTT, мс: вход {} · транспорт {} · MIDI {} · PCM {}",
                    ms(entry),
                    ms(t.transport_ms),
                    ms(t.first_midi_ms),
                    ms(t.vocal_observed_ms)
                ),
                600,
                MUTED,
                0,
            );
        }
        self.p09_label(
            Slot::Status,
            &p.status,
            600,
            if p.error { PINK } else { WHITE },
            0,
        );
        self.live_actions(p);
    }

    fn acapella_midi(&mut self, p: &p09::Panel) {
        use pianino_neon::acapella::midi_only_live::Phase;
        let w = self.layout.w;
        let s = p.midi_status.as_ref().expect("MIDI snapshot");
        self.p09_label(Slot::Title, "Игра · Только MIDI", 700, WHITE, 0);
        self.p09_label(Slot::Song, &p.title, 700, WHITE, 0);
        self.round(34, 104, w - 68, 98, 12, 0x171932);
        self.p09_label(Slot::TargetHeading, "Окно игрового процесса", 700, CYAN, 0);
        self.p09_label(Slot::TargetHint, p.midi_readiness_hint(), 600, MUTED, 0);
        self.round(34, 214, w - 68, 138, 12, 0x171932);
        let phase = match s.phase {
            Phase::Preparing => "Подготовка нот",
            Phase::AwaitingStart => "Ожидание старта",
            Phase::Playing => "MIDI играет",
            Phase::Paused => "Пауза",
            Phase::Seeking => "Перемотка",
            Phase::Cleaning => "Освобождение клавиш",
            Phase::Closed if s.completed => "Завершено",
            Phase::Closed if s.error.is_some() => "Ошибка",
            Phase::Closed => "Остановлено",
        };
        self.p09_label(Slot::Phase, phase, 700, WHITE, 0);
        if let Some(stats) = s.timing {
            let lag = stats.max_due_lag_frames as f64 * 1000.0 / f64::from(RATE);
            self.p09_label(
                Slot::Stats,
                &format!(
                    "События {}/{} · Δ max {:.1} мс",
                    stats.processed, stats.total, lag
                ),
                600,
                if stats.deadline_failed { PINK } else { MUTED },
                2,
            );
        }
        for (i, (label, value)) in [
            ("MIC", "Не используется"),
            ("MIDI", phase),
            ("VOCAL", "Без MP3"),
            ("AUDIO", "Не открыт"),
            (
                "INPUT",
                if s.cleanup_confirmed {
                    "Очищен"
                } else {
                    "Проверка"
                },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.p09_label(Slot::CellLabel(i as i32), label, 600, MUTED, 0);
            self.p09_label(Slot::CellValue(i as i32), value, 700, CYAN, 0);
        }
        let Region(px, py, pw, ph) = self.layout.p09_progress();
        self.round(px, py, pw, ph, 3, 0x343855);
        if s.duration > 0 {
            let filled =
                (u128::from(s.frame.min(s.duration)) * pw as u128 / u128::from(s.duration)) as i32;
            if filled > 0 {
                self.round(px, py, filled, ph, 3, CYAN);
            }
        }
        self.p09_label(
            Slot::Time,
            &format!(
                "{} / {}",
                crate::desk::time(s.frame),
                crate::desk::time(s.duration)
            ),
            600,
            WHITE,
            0,
        );
        self.p09_label(Slot::Chord, "Сольное автоматическое MIDI", 600, MUTED, 2);
        let hints = format!(
            "Клавиши в игре: старт {} · пауза {} · стоп {}",
            p.midi_commands.label(0),
            p.midi_commands.label(1),
            p.midi_commands.label(2)
        );
        self.p09_label(Slot::LiveKeys, &hints, 600, CYAN, 0);
        self.p09_label(
            Slot::LiveHint,
            "Ручная посадка. Панель в игре: Старт, пауза, ±5 с, Стоп. Без микрофона.",
            600,
            MUTED,
            0,
        );
        self.p09_label(
            Slot::Status,
            &p.status,
            600,
            if p.error { PINK } else { WHITE },
            0,
        );
        self.live_actions(p);
    }

    fn acapella_manual(&mut self, p: &p09::Panel) {
        use pianino_neon::acapella::manual_only_live::Phase;
        let s = p.manual_status.as_ref().expect("manual snapshot");
        let w = self.layout.w;
        self.p09_label(Slot::Title, "Игра · Вручную без MP3", 700, WHITE, 0);
        self.p09_label(Slot::Song, &p.title, 700, WHITE, 0);
        self.round(34, 104, w - 68, 98, 12, 0x171932);
        self.p09_label(Slot::TargetHeading, "Окно игрового процесса", 700, CYAN, 0);
        self.p09_label(Slot::TargetHint, p.manual_readiness_hint(), 600, MUTED, 0);
        self.round(34, 214, w - 68, 138, 12, 0x171932);
        let phase = match s.phase {
            Phase::Preparing => "Подготовка подсказки",
            Phase::AwaitingStart => "Ожидание старта",
            Phase::Playing => "Ждём ваши ноты",
            Phase::Paused => "Пауза",
            Phase::Seeking => "Выбор аккорда",
            Phase::Cleaning => "Завершение",
            Phase::Closed if s.completed => "Партия сыграна",
            Phase::Closed if s.error.is_some() => "Ошибка",
            Phase::Closed => "Остановлено",
        };
        self.p09_label(Slot::Phase, phase, 700, WHITE, 0);
        for (i, (label, value)) in [
            ("MIC", "Не используется"),
            ("ИГРА", "Ваши клавиши"),
            ("VOCAL", "Без MP3"),
            ("AUDIO", "Не открыт"),
            ("АВТОВВОД", "Отключён"),
        ]
        .into_iter()
        .enumerate()
        {
            self.p09_label(Slot::CellLabel(i as i32), label, 600, MUTED, 0);
            self.p09_label(Slot::CellValue(i as i32), value, 700, CYAN, 0);
        }
        if let Some(progress) = s.progress {
            self.p09_label(
                Slot::Stats,
                &format!(
                    "Ноты {}/{} · лишние {}",
                    progress.hits, progress.total_notes, progress.extras
                ),
                600,
                MUTED,
                2,
            );
            self.p09_label(
                Slot::Time,
                &format!(
                    "{} / {}",
                    crate::desk::time(progress.frame),
                    crate::desk::time(progress.duration)
                ),
                600,
                WHITE,
                0,
            );
            self.p09_label(
                Slot::Chord,
                &format!("Аккорды {} / {}", progress.chord.0, progress.chord.1),
                600,
                CYAN,
                2,
            );
            let hint = progress.chord_keys.map_or_else(
                || "Все аккорды сыграны".into(),
                |keys| format!("Ожидаемые клавиши: {}", p.chord_labels(keys)),
            );
            self.p09_label(Slot::LiveKeys, &hint, 600, CYAN, 0);
        }
        self.p09_label(
            Slot::LiveHint,
            &format!(
                "Старт {} · пауза {} · стоп {}. Подсказка видна над выбранным окном.",
                p.midi_commands.label(0),
                p.midi_commands.label(1),
                p.midi_commands.label(2)
            ),
            600,
            MUTED,
            0,
        );
        self.p09_label(
            Slot::LiveTiming,
            "Без автоматических нажатий, голоса и посадки. Потеря фокуса останавливает сеанс.",
            600,
            MUTED,
            0,
        );
        self.p09_label(
            Slot::Status,
            &p.status,
            600,
            if p.error { PINK } else { WHITE },
            0,
        );
        self.live_actions(p);
    }

    fn live_actions(&mut self, p: &p09::Panel) {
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
                    "Восстановление"
                } else if p.recovery_state
                    == pianino_neon::acapella::recovery::RecoveryState::Unavailable
                {
                    "Проверить доступ"
                } else {
                    "С вокалом"
                }
                .into(),
                p09::ARM_MIDI => "Только MIDI".into(),
                p09::ARM_MANUAL => "Вручную без MP3".into(),
                p09::LIVE_STOP => "Стоп".into(),
                p09::EXPORT_REPORT => "Отчёт".into(),
                _ => String::new(),
            };
            self.p09_button(
                p,
                Button(key, x, y, bw, bh),
                &label,
                matches!(key, p09::ARM | p09::ARM_MIDI | p09::ARM_MANUAL),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check_regions(layout: &Layout, regions: &[Region]) {
        for (i, region) in regions.iter().map(|r| r.pixels(layout)).enumerate() {
            assert!(region.0 >= 0 && region.1 >= 0 && region.2 > 0 && region.3 > 0);
            assert!(region.0 + region.2 <= layout.width);
            assert!(region.1 + region.3 <= layout.height);
            for other in &regions[..i] {
                assert!(
                    !region.intersects(other.pixels(layout)),
                    "{region:?} intersects {other:?} at {}x{} / {}",
                    layout.width,
                    layout.height,
                    layout.scale
                );
            }
        }
    }

    #[test]
    fn waveform_seek_matches_drawn_pixels_at_every_scale() {
        for (w, h, dpi) in [(850, 500, 96), (864, 515, 120), (1440, 900, 192)] {
            let l = Layout::new(w, h, dpi);
            let Region(x, y, width, height) = l.p09_wave_plot().pixels(&l);
            let duration = 13_280_256;
            assert_eq!(l.p09_wave_frame(x, y, duration), Some(0));
            assert_eq!(
                l.p09_wave_frame(x + width - 1, y + height - 1, duration),
                Some(duration)
            );
            assert_eq!(l.p09_wave_frame(x - 1, y, duration), None);
            assert_eq!(l.p09_wave_frame(x + width, y, duration), None);
            assert_eq!(l.p09_wave_frame(x, y + height, duration), None);
            let midpoint = l.p09_wave_frame(x + width / 2, y, duration).unwrap();
            assert!(midpoint.abs_diff(duration / 2) <= duration / (width - 1) as u64);
            for px in x..x + width {
                assert_eq!(l.acapella_hit(p09::Page::Settings, px, y), None);
            }
        }
        assert_eq!(p09_clock(4410), "00:00.100");
    }

    #[test]
    fn all_p09_pages_fit_text_graphics_and_focus_at_fractional_dpi() {
        use Slot::*;
        use p09::Page;
        for (width, height) in [
            (850, 500),
            (864, 515),
            (880, 520),
            (931, 561),
            (1024, 640),
            (1237, 720),
            (1366, 768),
            (1440, 900),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192, 240] {
                for workspace in [false, true] {
                    let mut layout = Layout::new(width, height, dpi);
                    layout.workspace = workspace;
                    if workspace && layout.w >= 1160 && layout.h >= 680 {
                        layout.offset = 184;
                        layout.w -= layout.offset;
                    }
                    let mut exit_regions = layout
                        .p09_exit_buttons()
                        .into_iter()
                        .map(|button| Region::button(button, 3))
                        .collect::<Vec<_>>();
                    exit_regions.extend(
                        [126, 166, 204, 240, 276, layout.h - 83]
                            .into_iter()
                            .map(|y| Region(48, y - 12, layout.w - 96, 24)),
                    );
                    check_regions(&layout, &exit_regions);
                    for (page, buttons, slots, graphics) in [
                        (
                            Page::Settings,
                            layout.acapella_buttons().to_vec(),
                            vec![
                                SettingsTitle,
                                SettingsSong,
                                TrackHeading,
                                RouteHeading,
                                Volume,
                                ModeHint,
                                WaveDuration,
                                SettingsStatus,
                                LocalStatus,
                            ],
                            vec![layout.p09_wave_plot()],
                        ),
                        (
                            Page::Settings,
                            layout.acapella_buttons().to_vec(),
                            vec![
                                SettingsTitle,
                                SettingsSong,
                                TrackHeading,
                                RouteHeading,
                                Volume,
                                ModeHint,
                                WaveEmpty,
                                SettingsStatus,
                                LocalStatus,
                            ],
                            vec![],
                        ),
                        (
                            Page::Calibration,
                            layout.calibration_buttons().to_vec(),
                            vec![
                                Title,
                                Route,
                                CalName(140),
                                CalHint(140),
                                CalName(214),
                                CalHint(214),
                                CalName(288),
                                CalHint(288),
                                Seating,
                                Lateness,
                                CalSummary,
                                Status,
                            ],
                            vec![],
                        ),
                        (
                            Page::Tracks,
                            layout.p09_track_buttons().to_vec(),
                            vec![
                                Title,
                                Song,
                                TracksHeading,
                                TracksCount,
                                TracksName,
                                TracksFolder,
                                TracksAvailability,
                                TracksDuration,
                                TracksRelated,
                                TracksLink(0),
                                TracksLink(1),
                                TracksLink(2),
                                TracksHint,
                                Status,
                            ],
                            vec![],
                        ),
                        (
                            Page::Live,
                            layout.live_buttons().to_vec(),
                            vec![
                                Title,
                                Song,
                                TargetHeading,
                                TargetHint,
                                Phase,
                                Stats,
                                CellLabel(0),
                                CellLabel(1),
                                CellLabel(2),
                                CellLabel(3),
                                CellLabel(4),
                                CellValue(0),
                                CellValue(1),
                                CellValue(2),
                                CellValue(3),
                                CellValue(4),
                                Time,
                                Chord,
                                LiveKeys,
                                LiveHint,
                                LiveTiming,
                                Status,
                            ],
                            vec![layout.p09_meter(), layout.p09_progress()],
                        ),
                    ] {
                        let mut regions: Vec<_> =
                            buttons.iter().map(|&b| Region::button(b, 3)).collect();
                        regions.extend(slots.iter().map(|&slot| layout.p09_slot(slot).2));
                        regions.extend(graphics);
                        check_regions(&layout, &regions);
                        if workspace {
                            assert!(regions.iter().all(|region| region.1 >= 64));
                        }
                        let mut painted: Vec<_> = buttons.iter().map(|b| b.0).collect();
                        let mut focus = page.focus_order().to_vec();
                        painted.sort_unstable();
                        focus.sort_unstable();
                        assert_eq!(painted, focus);
                        for &b in &buttons {
                            let Region(x, y, w, h) = Region::button(b, 0).pixels(&layout);
                            for (px, py) in [(x, y), (x + w - 1, y + h - 1), (x + w / 2, y + h / 2)]
                            {
                                assert_eq!(layout.acapella_hit(page, px, py), Some(b.0));
                            }
                            for (px, py) in [(x - 1, y), (x + w, y), (x, y - 1), (x, y + h)] {
                                assert_ne!(layout.acapella_hit(page, px, py), Some(b.0));
                            }
                        }
                    }
                    let picker_slots = [
                        layout.p09_slot(PickerTitle).2,
                        layout.p09_slot(PickerCount).2,
                    ];
                    check_regions(&layout, &picker_slots);
                    if workspace {
                        assert!(picker_slots.iter().all(|region| region.1 >= 64));
                        assert!(picker_slots.iter().all(|region| region.1 + region.3 < 110));
                    }
                    let Region(x, y, w, h) = picker_slots[0];
                    assert_eq!(
                        layout.accessible_picker_heading(),
                        layout.accessible_rect(x, y, w, h)
                    );
                    let Region(x, y, w, h) = picker_slots[1];
                    assert_eq!(
                        layout.accessible_picker_count(),
                        layout.accessible_rect(x, y, w, h)
                    );
                }
            }
        }
    }
}
