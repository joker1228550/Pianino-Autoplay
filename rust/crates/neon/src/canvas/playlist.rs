//! Queue and library are two views of the same set of song identities.
use super::*;
use crate::{
    queue::Repeat,
    win::{
        music::Panel,
        playlist::{
            Action::{self, *},
            Deck,
        },
    },
};
use pianino_preview::scaled_frame;
use reflow::Rect;
const TOP: i32 = 198;
const STEP: i32 = 40;
impl Layout {
    pub fn queue_count(&self) -> usize {
        ((self.h - TOP - 133) / STEP).max(1) as usize
    }
    fn queue_areas(&self) -> [(Action, Rect); 13] {
        let y = self.h - 48;
        let w = self.w;
        [
            (Cycle, Rect::new(36, 76, 146, 36)),
            (Shuffle, Rect::new(192, 76, 169, 36)),
            (Slower, Rect::new(386, 76, 52, 36)),
            (Faster, Rect::new(522, 76, 52, 36)),
            (Remove, Rect::new(w - 235, 76, 199, 36)),
            (Insert, Rect::new(36, 120, 248, 36)),
            (Append, Rect::new(294, 120, 220, 36)),
            (Back, Rect::new(36, y - 18, 126, 36)),
            (Previous, Rect::new(172, y - 18, 120, 36)),
            (Next, Rect::new(302, y - 18, 105, 36)),
            (Stop, Rect::new(417, y - 18, 110, 36)),
            (Pause, Rect::new(537, y - 18, 134, 36)),
            (Play, Rect::new(681, y - 18, w - 717, 36)),
        ]
    }
    pub fn accessible_queue_controls(
        &self,
        d: &Deck,
    ) -> Vec<(Action, crate::accessibility::Bounds, String)> {
        self.queue_areas()
            .into_iter()
            .map(|(action, rect)| {
                (
                    action,
                    self.accessible_rect(rect.x, rect.y, rect.width, rect.height),
                    action.label(d).into(),
                )
            })
            .collect()
    }
    pub fn accessible_queue_list(&self) -> crate::accessibility::Bounds {
        self.accessible_rect(36, TOP, self.w - 72, self.queue_count() as i32 * STEP - 3)
    }
    fn queue_row(&self, first: usize, index: usize) -> Rect {
        Rect::new(36, TOP + (index - first) as i32 * STEP, self.w - 72, 37)
    }
    pub fn accessible_queue_row(&self, deck: &Deck, index: usize) -> crate::accessibility::Bounds {
        let first = deck.first(self.queue_count());
        if !(first..first + self.queue_count()).contains(&index) {
            return crate::accessibility::Bounds::default();
        }
        let row = self.queue_row(first, index);
        self.accessible_rect(row.x, row.y, row.width, row.height)
    }
    fn queue_text_areas(&self) -> [Rect; 4] {
        [
            Rect::new(36, 170, self.w - 72, 20),
            Rect::new(36, self.h - 132, self.w - 279, 26),
            Rect::new(self.w - 240, self.h - 132, 204, 26),
            Rect::new(36, self.h - 104, self.w - 72, 26),
        ]
    }
    pub fn accessible_queue_text(&self) -> [crate::accessibility::Bounds; 4] {
        self.queue_text_areas()
            .map(|rect| self.accessible_rect(rect.x, rect.y, rect.width, rect.height))
    }
    fn queue_selection_area(&self) -> Rect {
        Rect::new(528, 120, self.w - 564, 36)
    }
    pub fn accessible_queue_selection(&self) -> crate::accessibility::Bounds {
        let rect = self.queue_selection_area();
        self.accessible_rect(rect.x, rect.y, rect.width, rect.height)
    }
    pub fn queue_hit(&self, d: &Deck, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        if let Some((action, _)) = self
            .queue_areas()
            .iter()
            .find(|(_, rect)| rect.contains(x, y))
        {
            return Some(*action);
        }
        if y < TOP || !(36..self.w - 36).contains(&x) {
            return None;
        }
        let row = ((y - TOP) / STEP) as usize;
        let n = self.queue_count();
        let i = d.first(n) + row;
        (row < n && i < d.queue.items.len()).then_some(Row(i))
    }
}
fn clock(frame: u64) -> String {
    let secs = frame / u64::from(RATE);
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}
impl Canvas<'_> {
    pub(super) fn playlist(&mut self, p: &Panel) {
        let d = &p.deck;
        let (w, h) = (self.layout.w, self.layout.h);
        let count = d.queue.items.len();
        let heading_y = if self.layout.workspace { 178 } else { 32 };
        if !self.layout.workspace || count == 0 {
            self.label(
                (if self.layout.workspace { 36 } else { 298 }, heading_y, 170),
                "Очередь",
                18,
                700,
                WHITE,
                0,
            );
        }
        let available = d.times.as_ref().map_or(0, |ts| ts.len());
        let mut summary = if d.measuring() {
            "Считаем длительность…".to_owned()
        } else {
            format!(
                "Доступно  {available} из {count}     ·     {}",
                clock(d.total)
            )
        };
        if d.times.is_none() && !d.measuring() {
            summary = "Длительность неизвестна".into()
        }
        if !self.layout.workspace || count == 0 {
            self.label(
                (
                    if self.layout.workspace { 216 } else { 460 },
                    heading_y,
                    if self.layout.workspace {
                        w - 252
                    } else {
                        w - 496
                    },
                ),
                &summary,
                14,
                600,
                CYAN,
                2,
            );
        }
        self.label(
            (438, 94, 84),
            &format!("{} %", d.speed()),
            15,
            700,
            WHITE,
            1,
        );
        let selection = self.layout.queue_selection_area();
        self.label(
            (selection.x, selection.center_y(), selection.width),
            &format!("Выбор библиотеки: {}", d.library_selection_count()),
            13,
            600,
            MUTED,
            0,
        );
        for (a, rect) in self.layout.queue_areas() {
            let (x, y, width) = (rect.x, rect.center_y(), rect.width);
            let label = a.label(d);
            let enabled = d.enabled_in_library(&p.lib, a);
            let on = match a {
                Cycle => d.queue.repeat != Repeat::Off,
                Shuffle => d.queue.shuffle,
                _ => false,
            };
            let primary = a == Play && enabled && d.phase != Phase::Opening;
            if d.focus == a || on {
                self.round(
                    x - 2,
                    y - 20,
                    width + 4,
                    40,
                    12,
                    if d.focus == a { PURPLE } else { CYAN },
                );
            }
            self.cta(x, y - 18, width, 36, primary);
            let color = if primary {
                BG
            } else if on {
                CYAN
            } else if !enabled {
                MUTED
            } else {
                WHITE
            };
            self.label(
                (x + 3, y, width - 6),
                label,
                if matches!(a, Slower | Faster) { 20 } else { 14 },
                700,
                color,
                1,
            )
        }
        let n = self.layout.queue_count();
        let first = d.first(n);
        if count == 0 {
            self.panel(36, TOP, w - 72, 145, PURPLE);
            self.label((56, TOP + 46, w - 112), "Очередь пуста", 20, 700, WHITE, 1);
            self.label(
                (56, TOP + 93, w - 112),
                "Выберите композиции в «Моей музыке», затем добавьте их кнопками выше.",
                14,
                600,
                MUTED,
                1,
            );
        } else {
            if self.layout.workspace {
                // Keep the aggregate visible for a populated queue, too.
                // Its range uses the existing number column; no row, control
                // or per-item time column moves at the minimum window size.
                self.label(
                    (36, 179, 80),
                    &format!("{}–{}", first + 1, (first + n).min(count)),
                    12,
                    600,
                    MUTED,
                    0,
                );
                self.label(
                    (124, 179, w - 488),
                    &format!("Очередь · {summary}"),
                    13,
                    600,
                    MUTED,
                    0,
                );
            } else {
                self.label((49, 179, 74), "№", 13, 600, MUTED, 0);
                self.label(
                    (115, 179, w - 479),
                    &format!(
                        "Композиции    {}–{} из {count}",
                        first + 1,
                        (first + n).min(count)
                    ),
                    13,
                    600,
                    MUTED,
                    0,
                );
            }
            self.label((w - 349, 179, 161), "Темп", 13, 600, MUTED, 2);
            self.label((w - 183, 179, 125), "Время", 13, 600, MUTED, 2);
            for i in first..(first + n).min(count) {
                let item = &d.queue.items[i];
                let current = Some(item.id) == d.queue.current;
                let song = d.song(&p.lib, item);
                let y = self.layout.queue_row(first, i).y;
                let time = d.times.as_ref().and_then(|t| t.get(&item.id));
                let missing = song.is_none() || d.times.is_some() && time.is_none();
                if d.focus == Row(i) {
                    self.round(35, y - 1, w - 70, 39, 11, PURPLE)
                }
                self.round(
                    36,
                    y,
                    w - 72,
                    37,
                    10,
                    if d.cursor == i { 0x29274d } else { SURFACE },
                );
                if current {
                    self.round(39, y + 6, 4, 25, 2, CYAN)
                }
                self.label((51, y + 19, 59), &(i + 1).to_string(), 14, 600, MUTED, 0);
                let name = song.map_or("Запись недоступна", |s| s.title.as_str());
                self.label(
                    (115, y + 19, w - 412),
                    name,
                    15,
                    600,
                    if current { CYAN } else { WHITE },
                    0,
                );
                self.label(
                    (w - 287, y + 19, 99),
                    &format!("{} %", item.speed),
                    14,
                    600,
                    MUTED,
                    2,
                );
                let duration = if missing {
                    "Недоступно".into()
                } else {
                    time.map_or_else(|| "…".into(), |t| clock(*t))
                };
                self.label(
                    (w - 183, y + 19, 125),
                    &duration,
                    14,
                    600,
                    if missing { 0xff98a9 } else { MUTED },
                    2,
                );
            }
        }
        let state = d.state_label();
        let name = d
            .queue
            .current
            .and_then(|id| d.queue.items.get(d.at(id)))
            .and_then(|i| d.song(&p.lib, i))
            .map_or("Выберите композицию", |s| {
                s.title.as_str()
            });
        let frame = scaled_frame(d.position, d.playing_speed);
        self.label(
            (36, h - 119, w - 279),
            &format!("{state}    ·    {name}"),
            14,
            600,
            WHITE,
            0,
        );
        self.label(
            (w - 240, h - 119, 204),
            &format!(
                "{}  /  {}",
                clock(frame),
                if d.duration_known() {
                    clock(d.duration)
                } else {
                    "…".into()
                }
            ),
            14,
            600,
            CYAN,
            2,
        );
        let note = if d.message.is_empty() {
            "↑ ↓   Выбор     Enter   Играть     Esc   К музыке  ·  Исходная партия останется в студии."
        } else {
            &d.message
        };
        self.label(
            (36, h - 91, w - 72),
            note,
            14,
            600,
            if d.error { 0xff92a5 } else { MUTED },
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance_settings::Navigation;

    #[test]
    fn queue_controls_rows_and_readable_status_share_disjoint_scaled_geometry() {
        for (width, height) in [
            (880, 520),
            (1024, 640),
            (1366, 768),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192] {
                for navigation in Navigation::ALL {
                    let mut layout = Layout::new(width, height, dpi);
                    layout.enable_workspace_navigation(navigation);
                    let controls = layout.queue_areas();
                    let texts = layout.queue_text_areas();
                    let count = layout.queue_count();
                    let rows = (0..count)
                        .map(|index| layout.queue_row(0, index))
                        .collect::<Vec<_>>();
                    assert_eq!(controls.len(), 13);
                    for (i, (action, rect)) in controls.iter().enumerate() {
                        assert!(rect.x >= 36 && rect.right() <= layout.w - 36);
                        assert!(rect.y >= 76 && rect.bottom() <= layout.h - 30);
                        assert!(rect.width >= 52 && rect.height == 36);
                        let bounds =
                            layout.accessible_rect(rect.x, rect.y, rect.width, rect.height);
                        assert!(bounds.x > 0.0 && bounds.x + bounds.width < f64::from(width));
                        assert!(bounds.y > 0.0 && bounds.y + bounds.height < f64::from(height));
                        let physical = (
                            layout.xpx(rect.x + rect.width / 2),
                            layout.px(rect.center_y()),
                        );
                        let logical = layout.logical_point(physical.0, physical.1);
                        assert_eq!(
                            controls
                                .iter()
                                .find(|(_, candidate)| candidate.contains(logical.0, logical.1))
                                .map(|(candidate, _)| candidate),
                            Some(action)
                        );
                        for other in controls
                            .iter()
                            .skip(i + 1)
                            .map(|(_, rect)| rect)
                            .chain(texts.iter())
                            .chain(std::iter::once(&layout.queue_selection_area()))
                            .chain(rows.iter())
                        {
                            assert!(
                                rect.right() <= other.x
                                    || other.right() <= rect.x
                                    || rect.bottom() <= other.y
                                    || other.bottom() <= rect.y
                            );
                        }
                    }
                    assert!(texts[0].bottom() + 8 <= rows[0].y);
                    assert!(rows.last().unwrap().bottom() < texts[1].y);
                    assert!(texts[1].right() < texts[2].x);
                    assert!(texts[1].bottom() <= texts[3].y);
                    assert!(texts[3].bottom() < controls[7].1.y);
                }
            }
        }
    }
}
