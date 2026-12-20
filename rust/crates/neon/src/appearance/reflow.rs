//! Logical geometry shared by paint, hit testing and UI Automation. Font
//! widths are supplied by the actual renderer; character counts are not widths.
use super::TextScale;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}
impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
    pub const fn center_y(self) -> i32 {
        self.y + self.height / 2
    }
    pub const fn right(self) -> i32 {
        self.x + self.width
    }
    pub const fn bottom(self) -> i32 {
        self.y + self.height
    }
    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

pub const HOME_LABELS: [&str; 7] = [
    "Открыть композицию",
    "Новая партия",
    "Моя музыка",
    "Версии",
    "Управление",
    "Распознавание локального WAV",
    "Перенос данных",
];
pub const HOME_HELP: &str = "Выберите MIDI, проект или текст нот. Можно перетащить файл в окно.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Home {
    pub panel: Rect,
    pub title: Rect,
    pub help: Vec<(Rect, String)>,
    pub actions: [Rect; 7],
    pub status: Rect,
}

pub fn font(scale: TextScale, size: i32) -> i32 {
    scale.font_height(size.max(1) as u32).unwrap_or(size as u32) as i32
}

/// Keep complete words and complete action labels. An over-wide indivisible
/// word remains measurable as such instead of being silently changed to dots.
pub fn wrap(text: &str, width: i32, mut measure: impl FnMut(&str) -> i32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_owned()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && measure(&candidate) > width {
            lines.push(std::mem::take(&mut line));
            line.push_str(word);
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

pub fn home(
    w: i32,
    h: i32,
    scale: TextScale,
    mut measure: impl FnMut(&str, i32, i32) -> (i32, i32),
) -> Home {
    let width = (w - 64).min(840);
    let left = (w - width) / 2;
    let text_width = width - 36;
    let title_height = measure("Нет открытой композиции", font(scale, 26), 700)
        .1
        .max(font(scale, 26));
    let help_height = measure(HOME_HELP, font(scale, 15), 500)
        .1
        .max(font(scale, 15))
        + 3;
    let lines = wrap(HOME_HELP, text_width, |s| {
        measure(s, font(scale, 15), 500).0
    });
    let top = (h / 2 - 4).max(80 + title_height + help_height * lines.len() as i32 + 30);
    let title_top = top - 30 - help_height * lines.len() as i32 - title_height;
    let half = (width - 12) / 2;
    let third = (width - 24) / 3;
    let actions = [
        Rect::new(left, top, half, 56),
        Rect::new(left + half + 12, top, width - half - 12, 56),
        Rect::new(left, top + 72, third, 44),
        Rect::new(left + third + 12, top + 72, third, 44),
        Rect::new(
            left + 2 * (third + 12),
            top + 72,
            width - 2 * (third + 12),
            44,
        ),
        Rect::new(left, top + 126, half, 44),
        Rect::new(left + half + 12, top + 126, half, 44),
    ];
    Home {
        panel: Rect::new(
            left - 16,
            title_top - 18,
            width + 32,
            actions[6].bottom() - title_top + 30,
        ),
        title: Rect::new(left + 18, title_top, text_width, title_height),
        help: lines
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                (
                    Rect::new(
                        left + 18,
                        title_top + title_height + 14 + i as i32 * help_height,
                        text_width,
                        help_height,
                    ),
                    s,
                )
            })
            .collect(),
        actions,
        status: Rect::new(left, actions[6].bottom() + 12, width, font(scale, 14) + 8),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caption {
    pub name_width: i32,
    pub key_width: i32,
    pub available: i32,
}

/// A shortcut badge may be omitted as in the existing UI, but a main action's
/// words are never allotted less than their measured natural width.
pub fn caption(width: i32, name: i32, key: Option<i32>, icon: i32) -> Caption {
    let room = (width - icon - 16).max(0);
    let key_width = key.filter(|&k| k > 0 && k + name + 12 <= room).unwrap_or(0);
    Caption {
        name_width: name,
        key_width,
        available: room - if key_width > 0 { key_width + 12 } else { 0 },
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transport {
    pub actions: [Rect; 3],
    pub captions: [Caption; 3],
    pub slider: Rect,
    pub top: i32,
}

pub fn transport(w: i32, h: i32, names: [i32; 3], keys: [Option<i32>; 3]) -> Transport {
    let minimum = [188, 166, 145];
    let mut widths = minimum;
    for i in 0..3 {
        widths[i] = widths[i].max(names[i] + 33 + 16);
        if let Some(key) = keys[i].filter(|&k| k <= if i == 1 { 50 } else { 76 }) {
            widths[i] = widths[i].max(names[i] + key + 33 + 28);
        }
    }
    // Reserve a usable volume range. Optional badges yield before the words
    // of Play/Pause/Stop ever do. Widths come from the same measured captions.
    let room = w - 72 - 24 - 180;
    if widths.iter().sum::<i32>() > room {
        for i in 0..3 {
            widths[i] = minimum[i].max(names[i] + 49);
        }
    }
    let mut x = 36;
    let actions = std::array::from_fn(|i| {
        let rect = Rect::new(x, h - 80, widths[i], 46);
        x += widths[i] + 12;
        rect
    });
    let captions = std::array::from_fn(|i| caption(widths[i], names[i], keys[i], 33));
    let slider_left = x.max(w - 225);
    Transport {
        actions,
        captions,
        slider: Rect::new(slider_left, h - 80, (w - 93 - slider_left).max(40), 46),
        top: h - 80,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub column: i32,
    pub top: i32,
    pub height: i32,
    pub heading: i32,
    pub rows: usize,
    pub stride: i32,
}

pub fn source(w: i32, h: i32, scale: TextScale, row_text_height: i32) -> Source {
    let top = if h < 600 { 129 } else { 155 };
    let height = h - 150 - top;
    let heading = font(scale, 41);
    let minimum = font(scale, 42).max(row_text_height + 16);
    let rows = ((height - heading) / minimum).clamp(1, 8) as usize;
    Source {
        column: (w * 29 / 100).clamp(font(scale, 267), 395),
        top,
        height,
        heading,
        rows,
        stride: ((height - heading) / rows as i32).min(font(scale, 64)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflow_uses_measured_words_and_keeps_supported_rectangles_inside_small_client() {
        // Deliberately unequal widths: this proves layout follows the supplied
        // measured advances. It does not stand in for a Windows glyph capture.
        let measure = |s: &str, size: i32, _: i32| {
            (
                s.chars()
                    .map(|c| if c == 'W' { size } else { size / 2 })
                    .sum(),
                size + 3,
            )
        };
        for scale in [TextScale::Large, TextScale::Larger] {
            let home = home(880, 520, scale, measure);
            for rect in home
                .actions
                .into_iter()
                .chain([home.panel, home.title, home.status])
            {
                assert!(rect.x >= 0 && rect.y >= 64 && rect.right() <= 880 && rect.bottom() <= 520);
            }
            let source = source(880, 520, scale, 24);
            assert!(source.rows <= 4 && source.rows > 0);
            assert!(source.heading + source.rows as i32 * source.stride <= source.height);
        }
        assert_eq!(
            wrap("WWW i WWW", 40, |s| measure(s, 10, 700).0),
            ["WWW i", "WWW"]
        );
    }

    #[test]
    fn transport_reclaims_shortcut_space_before_clipping_action_names() {
        let value = transport(880, 520, [100, 114, 57], [Some(124), Some(146), Some(112)]);
        for (rect, caption) in value.actions.iter().zip(&value.captions) {
            assert!(rect.right() <= value.slider.x && caption.available >= caption.name_width);
        }
        assert!(value.slider.width >= 40 && value.slider.right() <= 880 - 40);
        assert_eq!(caption(112, 85, Some(60), 0).key_width, 0);
        assert!(value.actions[0].contains(36, 440));
        assert!(!value.actions[0].contains(value.actions[0].right(), 440));
    }
}
