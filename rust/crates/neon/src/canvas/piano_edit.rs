//! One roll geometry supplies rendered notes, pointer deltas/hits and UIA.
use super::*;
use crate::{
    accessibility::Bounds,
    notes::{gesture::Kind, roll_edit::PaintNote},
    win::piano_edit::{Action, Panel},
};

const LIMIT: usize = 128;
// Keep the snap caption and the time ruler on separate lines.
const ROLL_TOP: i32 = 190;
pub struct RollNote {
    pub note: PaintNote,
    pub bounds: Bounds,
    rect: (i32, i32, i32, i32),
}
impl Layout {
    fn edit_roll(&self, panel: &Panel) -> Roll {
        Roll {
            x0: 86,
            x1: self.w - 36,
            y0: ROLL_TOP + 10,
            y1: self.h - 160,
            start: panel.view.start,
            stop: panel.view.stop,
            low: panel.view.low,
            high: panel.view.high,
        }
    }
    fn piano_edit_areas(&self) -> Vec<(Action, reflow::Rect)> {
        let rect = reflow::Rect::new;
        let bottom = self.h - 116;
        vec![
            (Action::Move, rect(36, 110, 152, 36)),
            (Action::Start, rect(198, 110, 145, 36)),
            (Action::End, rect(353, 110, 145, 36)),
            (Action::Strength(0), rect(self.w - 270, 110, 68, 36)),
            (Action::Strength(50), rect(self.w - 194, 110, 72, 36)),
            (Action::Strength(100), rect(self.w - 114, 110, 78, 36)),
            (Action::GridPrevious, rect(154, bottom - 17, 32, 34)),
            (Action::GridNext, rect(196, bottom - 17, 32, 34)),
            (Action::Earlier, rect(242, bottom - 17, 32, 34)),
            (Action::Later, rect(284, bottom - 17, 32, 34)),
            (Action::Lower, rect(330, bottom - 17, 32, 34)),
            (Action::Higher, rect(372, bottom - 17, 32, 34)),
            (Action::ZoomOut, rect(418, bottom - 17, 84, 34)),
            (Action::ZoomIn, rect(512, bottom - 17, 84, 34)),
            (Action::PitchZoomOut, rect(610, bottom - 17, 92, 34)),
            (Action::PitchZoomIn, rect(712, bottom - 17, 92, 34)),
            (Action::Apply, rect(self.w - 232, self.h - 69, 196, 40)),
            (Action::Cancel, rect(36, self.h - 69, 160, 40)),
        ]
    }
    pub fn piano_edit_controls(&self) -> Vec<(Action, Bounds)> {
        self.piano_edit_areas()
            .into_iter()
            .map(|(a, r)| (a, self.accessible_rect(r.x, r.y, r.width, r.height)))
            .collect()
    }
    pub fn piano_edit_surface(&self) -> Bounds {
        self.accessible_rect(86, ROLL_TOP, self.w - 122, self.h - ROLL_TOP - 150)
    }
    pub fn piano_edit_hit(&self, x: i32, y: i32) -> Option<Action> {
        let (x, y) = self.logical_point(x, y);
        self.piano_edit_areas()
            .into_iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|p| p.0)
    }
    pub fn piano_edit_delta(&self, panel: &Panel, dx: i32, dy: i32) -> (i64, i16) {
        let r = self.edit_roll(panel);
        let round = |n: i128, d: i128| {
            let half = d / 2;
            if n < 0 {
                -((-n + half) / d)
            } else {
                (n + half) / d
            }
        };
        (
            round(
                i128::from(dx) * i128::from(r.stop - r.start),
                i128::from(r.x1 - r.x0),
            )
            .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64,
            round(
                -i128::from(dy) * i128::from(r.high - r.low),
                i128::from(r.y1 - r.y0),
            )
            .clamp(i128::from(i16::MIN), i128::from(i16::MAX)) as i16,
        )
    }
    fn piano_edit_notes(&self, panel: &Panel, selected: bool) -> (Vec<RollNote>, bool) {
        let roll = self.edit_roll(panel);
        let operation = selected
            .then(|| panel.preview())
            .flatten()
            .map(|p| p.operation());
        let offset = operation.map_or(0, |o| i128::from(o.offset));
        let length = operation.map_or(0, |o| i128::from(o.length));
        let pitch = operation.map_or(0, |o| o.transpose);
        let tick = |value: i128| value.clamp(0, i128::from(u64::MAX)) as u64;
        let start = tick(i128::from(roll.start) - offset - length);
        let stop = tick(i128::from(roll.stop) - offset);
        let index = if selected {
            &panel.session.selected
        } else {
            &panel.session.notes
        };
        let mut notes = index.visible(start, stop).filter_map(|n| {
            let note = PaintNote {
                start: tick(i128::from(n.start) + offset),
                end: tick(i128::from(n.end) + offset + length),
                pitch: (i16::from(n.pitch) + pitch).clamp(0, 127) as u8,
                ..*n
            };
            if note.end <= roll.start
                || note.start >= roll.stop
                || !(roll.low..=roll.high).contains(&i32::from(note.pitch))
            {
                return None;
            }
            let tone = crate::model::Tone {
                start: note.start,
                end: note.end,
                pitch: note.pitch,
                voice: note.channel,
                velocity: note.velocity,
            };
            let (x, y, w, h) = roll.rect(&tone);
            Some(RollNote {
                note,
                rect: (x, y, w, h),
                bounds: self.accessible_rect(x, y, w, h),
            })
        });
        let out = notes.by_ref().take(LIMIT).collect();
        (out, notes.next().is_some())
    }
    pub fn piano_edit_selected(&self, panel: &Panel) -> Vec<RollNote> {
        self.piano_edit_notes(panel, true).0
    }
    pub fn piano_edit_note_hit(&self, panel: &Panel, x: i32, y: i32) -> bool {
        let (x, y) = self.logical_point(x, y);
        self.piano_edit_notes(panel, true).0.iter().any(|n| {
            let (left, top, w, h) = n.rect;
            (left..left + w).contains(&x) && (top..top + h).contains(&y)
        })
    }
}

impl Canvas<'_> {
    pub(super) fn piano_edit(&mut self, panel: &Panel) {
        let (w, h) = (self.layout.w, self.layout.h);
        self.label((36, 88, w - 300), "Правка на пианоролле", 23, 700, WHITE, 0);
        self.label(
            (w - 238, 88, 202),
            &format!("Отмечено нот: {}", panel.session.ids().len()),
            14,
            600,
            CYAN,
            2,
        );
        self.label(
            (w - 270, 158, 234),
            "Привязка опорной ноты",
            12,
            600,
            MUTED,
            1,
        );
        let roll = self.layout.edit_roll(panel);
        self.round(84, ROLL_TOP - 2, w - 118, h - ROLL_TOP - 146, 8, BORDER);
        self.round(86, ROLL_TOP, w - 122, h - ROLL_TOP - 150, 6, SURFACE);
        let pitch_height = (roll.y1 - roll.y0) / (roll.high - roll.low);
        let label_step = if (roll.y1 - roll.y0) * 12 / (roll.high - roll.low) >= 18 {
            12
        } else {
            24
        };
        for pitch in roll.low..=roll.high {
            let y = roll.y(pitch);
            let black = matches!(pitch % 12, 1 | 3 | 6 | 8 | 10);
            if pitch_height >= 4 || pitch % 12 == 0 {
                self.bar(87, y, w - 124, 1, if black { 0x25243c } else { 0x34334f });
            }
            if pitch % label_step == 0 {
                self.label(
                    (35, y, 43),
                    &crate::desk::pitch(pitch as u8),
                    12,
                    600,
                    MUTED,
                    2,
                );
            }
        }
        let quarter = u64::from(panel.session.project().original().ppq);
        let span = roll.stop - roll.start;
        let step = if span / u64::from(panel.grid.ticks) <= 64 {
            u64::from(panel.grid.ticks)
        } else {
            quarter.max(span.div_ceil(64))
        };
        let first = roll.start.div_ceil(step).saturating_mul(step);
        for i in 0..=64 {
            let tick = first.saturating_add(i * step);
            if tick >= roll.stop {
                break;
            }
            let x = roll.x(tick);
            self.bar(
                x,
                ROLL_TOP + 1,
                1,
                h - ROLL_TOP - 152,
                if tick % quarter == 0 {
                    0x44415d
                } else {
                    0x2d2b45
                },
            );
            if tick % (quarter * 2) == 0 {
                self.label(
                    (x - 29, ROLL_TOP - 14, 58),
                    &tick.to_string(),
                    11,
                    600,
                    MUTED,
                    1,
                );
            }
        }
        let (base, crowded_base) = self.layout.piano_edit_notes(panel, false);
        for n in base {
            let (x, y, width, height) = n.rect;
            self.round(
                x,
                y,
                width,
                height,
                2,
                if panel.session.ids().binary_search(&n.note.id).is_ok() {
                    0x5c547b
                } else {
                    0x435066
                },
            );
        }
        let (selected, crowded_selected) = self.layout.piano_edit_notes(panel, true);
        for n in selected {
            let (x, y, width, height) = n.rect;
            self.round_as(Role::Selection, (x, y, width, height), 2, CYAN);
            if width >= 6 {
                let edge = if panel.kind == Kind::End {
                    x + width - 3
                } else {
                    x
                };
                if panel.kind != Kind::Move {
                    self.bar_as(Role::SelectionText, edge, y, 3, height, BG);
                }
            }
            if n.note.id == panel.session.anchor() {
                self.bar_as(Role::SelectionText, x, y + height / 2, width.min(9), 1, BG);
            }
        }
        if panel.focus == Action::Surface {
            self.bar_as(Role::Text, 84, ROLL_TOP - 2, w - 118, 1, WHITE);
        }
        if crowded_base || crowded_selected {
            self.label(
                (98, h - 163, w - 146),
                "Плотный участок: показаны первые 128 нот. Увеличьте масштаб.",
                12,
                700,
                WHITE,
                0,
            );
        }
        self.label(
            (36, h - 116, 110),
            &format!("Шаг: {}", panel.grid.ticks),
            13,
            600,
            MUTED,
            0,
        );
        for (action, r) in self.layout.piano_edit_areas() {
            let enabled = panel.enabled(action);
            let selected = panel.selected(action);
            let strong = selected || action == Action::Apply && enabled;
            if panel.focus == action {
                self.round(r.x - 2, r.y - 2, r.width + 4, r.height + 4, 10, WHITE);
            }
            self.round_as(
                if strong {
                    Role::Selection
                } else {
                    Role::Button
                },
                (r.x, r.y, r.width, r.height),
                9,
                if strong { CYAN } else { SURFACE },
            );
            self.label_as(
                if !enabled {
                    Role::DisabledText
                } else if strong {
                    Role::SelectionText
                } else {
                    Role::ButtonText
                },
                (r.x + 5, r.y + r.height / 2, r.width - 10),
                action.label(),
                (if r.width < 50 { 19 } else { 14 }, 700),
                if !enabled {
                    MUTED
                } else if strong {
                    BG
                } else {
                    WHITE
                },
                1,
            );
        }
        self.label(
            (36, h - 84, w - 72),
            &panel.status(),
            13,
            600,
            if panel.notice.is_empty() { MUTED } else { CYAN },
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appearance_settings::Navigation;

    #[test]
    fn time_and_pitch_zoom_share_visible_disjoint_pointer_and_uia_controls() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 768),
            (1280, 720),
            (1584, 821),
            (1920, 1080),
            (2560, 1440),
        ] {
            for dpi in [96, 120, 144, 168, 192] {
                for navigation in Navigation::ALL {
                    let mut layout = Layout::new(width, height, dpi);
                    layout.enable_workspace_navigation(navigation);
                    let areas = layout.piano_edit_areas();
                    let controls = layout.piano_edit_controls();
                    assert_eq!(
                        controls
                            .iter()
                            .map(|(action, _)| *action)
                            .collect::<Vec<_>>(),
                        Action::ALL[1..]
                    );
                    for (i, ((action, rect), (_, bounds))) in
                        areas.iter().zip(controls.iter()).enumerate()
                    {
                        assert!(rect.x >= 36 && rect.right() <= layout.w - 36);
                        assert!(rect.y >= 110 && rect.bottom() <= layout.h - 29);
                        assert!(rect.width >= 32 && rect.height >= 34);
                        assert!(bounds.x >= 0.0 && bounds.y >= 0.0);
                        assert!(bounds.x + bounds.width <= f64::from(width));
                        assert!(bounds.y + bounds.height <= f64::from(height));
                        assert_eq!(
                            layout.piano_edit_hit(
                                layout.xpx(rect.x + rect.width / 2),
                                layout.px(rect.center_y()),
                            ),
                            Some(*action)
                        );
                        for (_, other) in areas.iter().skip(i + 1) {
                            assert!(
                                rect.right() + 8 <= other.x
                                    || other.right() + 8 <= rect.x
                                    || rect.bottom() + 8 <= other.y
                                    || other.bottom() + 8 <= rect.y,
                                "Overlapping piano-roll controls: {rect:?} / {other:?}"
                            );
                        }
                    }
                    let surface = layout.piano_edit_surface();
                    assert!(surface.width > 0.0 && surface.height > 0.0);
                    for (_, bounds) in &controls {
                        assert!(
                            surface.x + surface.width <= bounds.x
                                || bounds.x + bounds.width <= surface.x
                                || surface.y + surface.height <= bounds.y
                                || bounds.y + bounds.height <= surface.y
                        );
                    }
                }
            }
        }
    }
}
