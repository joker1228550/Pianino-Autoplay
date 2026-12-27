//! Bounded text-scale reflow. Main header and unrelated panels keep their own
//! existing geometry; the three eligible bodies use the same object for paint,
//! pointer routing and UI Automation.
use super::*;
use std::{cell::RefCell, fmt::Write as _, io::Write as _};

thread_local! { static METRICS: RefCell<Letters> = RefCell::new(Letters::default()); }

impl Layout {
    pub fn with_app(mut self, app: &App) -> Self {
        self.r2_studio = crate::win::studio_mode::visible(app);
        if self.r2_studio {
            self.prepare_studio_transport(app);
        }
        if app.studio.learning
            || app.catalog.is_some()
            || app.music.is_some()
            || app.data.is_some()
            || app.history.panel.is_some()
            || app.preferences.is_some()
            || app.manual.is_some()
            || app.appearance.panel.is_some()
            || app.piano_edit.is_some()
            || app.game.open
            || app.sound.open
            || app.midi.step != 0
            || app.calibration.active()
            || app.placement.editing()
            || app.import.is_some()
            || app.practice.is_some()
        {
            return self;
        }
        self.text_scope = if app.book.is_home() && !app.book.open {
            1
        } else if !app.book.open {
            2
        } else if app.book.text.is_none()
            && app.book.rack.is_none()
            && !app.book.selecting()
            && !app.book.streams
            && app.book.draft.is_none()
        {
            3
        } else {
            0
        };
        if self.text_scope == 0 {
            return self;
        }
        self.text_scale = app.appearance.applied.text_scale;
        if self.r2_studio {
            self.prepare_studio_workflow(app);
        }
        if self.text_scale == TextScale::Normal {
            return self;
        }
        METRICS.with(|cache| {
            let mut letters = cache.borrow_mut();
            let mut valid = true;
            let dpi = self.scale;
            let mut measure = |text: &str, size: i32, weight: i32| {
                if let Some((w, h)) = letters.measure(text, size, weight, dpi) {
                    (
                        (w as f32 / dpi).ceil() as i32,
                        (h as f32 / dpi).ceil() as i32,
                    )
                } else {
                    valid = false;
                    (0, size)
                }
            };
            match self.text_scope {
                1 => {
                    self.home_reflow = Some(reflow::home(
                        self.w - 192,
                        self.h,
                        self.text_scale,
                        &mut measure,
                    ));
                    if let Some(home) = self.home_reflow.as_mut() {
                        for r in home.actions.iter_mut().chain([
                            &mut home.panel,
                            &mut home.title,
                            &mut home.status,
                        ]) {
                            r.x += 192;
                        }
                        for (r, _) in &mut home.help {
                            r.x += 192;
                        }
                    }
                }
                2 => {
                    let paused = matches!(app.state, Phase::Paused | Phase::CountPaused);
                    let names = [
                        if self.r2_studio
                            && app.studio.place == crate::win::studio_mode::Place::Game
                        {
                            "Подготовка"
                        } else if app.state == Phase::Finished {
                            "Повторить"
                        } else {
                            "Слушать"
                        },
                        if paused {
                            "Продолжить"
                        } else {
                            "Пауза"
                        },
                        "Стоп",
                    ];
                    let widths = std::array::from_fn(|i| {
                        measure(
                            names[i],
                            self.font_at(self.h - 57, if i == 1 && paused { 13 } else { 15 }),
                            700,
                        )
                        .0
                    });
                    let keys = std::array::from_fn(|i| {
                        let text = sc::name(app.keys.0[i]);
                        (!text.is_empty())
                            .then(|| measure(&text, self.font_at(self.h - 57, 12), 700).0 + 10)
                    });
                    self.transport_reflow = Some(if self.r2_studio {
                        pianino_neon::studio_navigation::transport(self.w, self.h, widths, keys)
                    } else {
                        reflow::transport(self.w, self.h, widths, keys)
                    });
                }
                3 => {
                    let height = measure("C4 Тр. 12 0:00.000", self.font_at(160, 15), 700).1;
                    self.source_reflow =
                        Some(reflow::source(self.w, self.h, self.text_scale, height));
                }
                _ => {}
            }
            if !valid {
                // A failed font measurement cannot certify or drive a guessed
                // enlarged layout. The CI state query exposes this fallback.
                self.text_scale = TextScale::Normal;
                self.home_reflow = None;
                self.transport_reflow = None;
                self.source_reflow = None;
                self.studio_workflow = None;
            }
        });
        if self.r2_studio && self.transport_reflow.is_none() {
            self.prepare_studio_transport(app);
        }
        self
    }

    fn prepare_studio_workflow(&mut self, app: &App) {
        let names = [
            "Majestic / MP3",
            "Адаптация",
            "Assist (ПК)",
            "Плейлист",
            "+ Новая",
            "Ноты",
            if app.history.warning.is_some() {
                "Версии !"
            } else {
                "Версии"
            },
        ];
        let widths = METRICS.with(|cache| {
            let mut letters = cache.borrow_mut();
            std::array::from_fn(|i| {
                letters
                    .measure(
                        names[i],
                        self.font_at(170, if i == 6 { 14 } else { 13 }),
                        700,
                        self.scale,
                    )
                    .map_or(0, |(w, _)| (w as f32 / self.scale).ceil() as i32)
            })
        });
        if widths.iter().all(|&width| width > 0) {
            self.studio_workflow = Some(pianino_neon::studio_navigation::workflow_measured(
                self.w, self.h, widths,
            ));
        } else {
            // A missing GDI measurement cannot certify an enlarged action.
            self.text_scale = TextScale::Normal;
            self.studio_workflow = None;
        }
    }

    fn prepare_studio_transport(&mut self, app: &App) {
        let paused = matches!(app.state, Phase::Paused | Phase::CountPaused);
        let names = [
            if app.studio.place == crate::win::studio_mode::Place::Game {
                "Подготовка"
            } else if app.state == Phase::Finished {
                "Повторить"
            } else if app.practice.is_some() {
                "Начать"
            } else {
                "Слушать"
            },
            if paused {
                "Продолжить"
            } else {
                "Пауза"
            },
            "Стоп",
        ];
        let (widths, keys) = METRICS.with(|cache| {
            let mut letters = cache.borrow_mut();
            let widths = std::array::from_fn(|i| {
                let size = if i == 1 && paused { 13 } else { 15 };
                letters
                    .measure(names[i], size, 700, self.scale)
                    .map_or([115, 116, 52][i], |(w, _)| {
                        (w as f32 / self.scale).ceil() as i32
                    })
            });
            let keys = std::array::from_fn(|i| {
                let text = sc::name(app.keys.0[i]);
                if text.is_empty() {
                    None
                } else {
                    letters
                        .measure(&text, 12, 700, self.scale)
                        .map(|(w, _)| (w as f32 / self.scale).ceil() as i32 + 10)
                }
            });
            (widths, keys)
        });
        self.transport_reflow = Some(pianino_neon::studio_navigation::transport(
            self.w, self.h, widths, keys,
        ));
    }

    pub fn text_percent(&self) -> u8 {
        self.text_scale.percent()
    }
    pub fn text_scope(&self) -> u8 {
        self.text_scope
    }
    pub(super) fn font_at(&self, y: i32, size: i32) -> i32 {
        if y > 64 {
            reflow::font(self.text_scale, size)
        } else {
            size
        }
    }
    pub(super) fn transport_buttons(&self) -> [(i32, i32); 3] {
        self.transport_reflow
            .as_ref()
            .map_or(BUTTONS, |g| g.actions.map(|r| (r.x, r.width)))
    }
}

impl Canvas<'_> {
    pub(super) fn measured(&mut self, text: &str, size: i32, weight: i32, y: i32) -> i32 {
        self.letters
            .measure(
                text,
                self.layout.font_at(y, size),
                weight,
                self.layout.scale,
            )
            .map_or(i32::MAX / 16, |v| {
                (v.0 as f32 / self.layout.scale).ceil() as i32
            })
    }
}

fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl Cache {
    /// The immutable record of the last submitted paint. This never redraws a
    /// different layout in response to a proof request.
    pub fn write_text_layout(&self, layout: &Layout) -> Option<()> {
        let cache = self.0.try_borrow().ok()?;
        let surface = cache.as_ref().filter(|s| {
            s.size == (layout.width, layout.height)
                && s.text_scale == layout.text_scale
                && s.text_scope == layout.text_scope
                && s.palette == pianino_neon::appearance::system::current()
        })?;
        let measurements = surface.letters.audit();
        if measurements.is_empty() {
            return None;
        }
        let mut json = format!(
            "{{\"format\":\"pianino-text-layout-1\",\"client\":[{},{}],\"text_scale\":{},\"scope\":{},\"dpi_scale\":{},\"labels\":[",
            layout.width,
            layout.height,
            layout.text_percent(),
            layout.text_scope,
            layout.scale
        );
        for (i, record) in measurements.iter().enumerate() {
            if i != 0 {
                json.push(',');
            }
            let natural = record
                .natural
                .map_or("null".into(), |(w, h)| format!("[{w},{h}]"));
            let _ = write!(
                json,
                "{{\"text\":{},\"position\":{:?},\"font\":{:?},\"natural\":{natural}}}",
                quoted(&record.text),
                record.position,
                record.font
            );
        }
        json.push_str("]}\n");
        let path = std::env::var_os("PIANINO_TEXT_LAYOUT")?;
        std::fs::File::create_new(path)
            .ok()?
            .write_all(json.as_bytes())
            .ok()
    }
}
