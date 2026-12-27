//! The main Studio choices have stable identities shared by every input route.
//! Choosing a mode or a destination never represents a transport command.
use crate::appearance::reflow::Rect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Automatic,
    Assisted,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Computer,
    Game,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Mode(Mode),
    Place(Place),
    Learning,
    Sound,
    Mapping,
}

pub const ACTIONS: [Action; 8] = [
    Action::Mode(Mode::Automatic),
    Action::Mode(Mode::Assisted),
    Action::Mode(Mode::Manual),
    Action::Place(Place::Computer),
    Action::Place(Place::Game),
    Action::Learning,
    Action::Sound,
    Action::Mapping,
];

pub const SECTIONS: [&str; 8] = [
    "Студия",
    "Обучение",
    "Каталог MIDI",
    "Каталог нот",
    "Импорт",
    "Аудио → MIDI",
    "Настройки",
    "Помощь",
];

/// Keep the same labelled rail on Home and on an opened Studio. Main score,
/// keyboard and transport reserve this strip; panels opened from it retain
/// their own full-width workspace and explicit return action.
pub const STUDIO_INSET: i32 = 176;

pub struct PracticeToolbar {
    pub exit: Rect,
    pub notes: Rect,
    pub human: Rect,
    pub program: Rect,
    pub compact: bool,
}

/// A short practice toolbar keeps both note ownership labels visible beside
/// the explicit exit and note editor. The compact captions use the same
/// rectangles for painting, pointer input and accessibility.
pub fn practice_toolbar(width: i32, height: i32, inset: i32) -> PracticeToolbar {
    let top = if height < 680 { 149 } else { 170 };
    let compact = inset != 0 && width < 960;
    let exit = Rect::new(48 + inset, top + 9, 164, 34);
    PracticeToolbar {
        exit,
        notes: if compact {
            Rect::new(exit.right() + 12, top + 9, 68, 34)
        } else {
            Rect::new(width - 547, top + 9, 106, 34)
        },
        human: if compact {
            Rect::new(width - 344, top + 9, 120, 34)
        } else {
            Rect::new(width - 427, top + 9, 176, 34)
        },
        program: if compact {
            Rect::new(width - 210, top + 9, 162, 34)
        } else {
            Rect::new(width - 245, top + 9, 196, 34)
        },
        compact,
    }
}

pub fn workflow(width: i32, height: i32) -> [Rect; 7] {
    let minimum = [120, 88, 82, 78, 66, 54, 62];
    let extra = ((width - 850).max(0) / 7).min(96);
    let top = if height < 680 { 149 } else { 170 };
    let mut x = 48 + STUDIO_INSET;
    minimum.map(|w| {
        let rect = Rect::new(x, top + 9, w + extra, 34);
        x += w + extra + 6;
        rect
    })
}

/// The seven captions keep their real GDI advances at the applied text scale.
/// Insets, gaps and spare button space yield before any complete label does.
/// This is still one row, so neither the piano roll nor the keyboard loses height.
pub fn workflow_measured(width: i32, height: i32, names: [i32; 7]) -> [Rect; 7] {
    // Match the painted caption rectangles: CTA labels and Notes have a
    // two-pixel inset; Playlist and Versions use their complete button width.
    let padding = [4, 4, 4, 0, 4, 4, 0];
    let floor = std::array::from_fn::<_, 7, _>(|i| names[i] + padding[i]);
    let total = floor.iter().sum::<i32>();
    let normal_left = 48 + STUDIO_INSET;
    let left = if total + 36 <= width - 32 - normal_left {
        normal_left
    } else {
        32 + STUDIO_INSET
    };
    let room = width - 32 - left;
    let gap = ((room - total) / 6).clamp(1, 6);
    let extra = ((room - total - 6 * gap).max(0) / 7).min(96);
    let top = if height < 680 { 149 } else { 170 };
    let mut x = left;
    floor.map(|minimum| {
        let rect = Rect::new(x, top + 9, minimum + extra, 34);
        x += rect.width + gap;
        rect
    })
}

/// Main transport keeps the full measured words. Optional key badges yield
/// before the labels; the volume slider retains at least 64 logical pixels.
pub fn transport(
    width: i32,
    height: i32,
    names: [i32; 3],
    keys: [Option<i32>; 3],
) -> crate::appearance::reflow::Transport {
    use crate::appearance::reflow::{Transport, caption};
    let left = 36 + STUDIO_INSET;
    let room = width - 93 - left - 36 - 64;
    let floor = names.map(|name| name + 49);
    let ideal = std::array::from_fn::<_, 3, _>(|i| {
        [188, 166, 145][i].max(floor[i] + keys[i].map_or(0, |key| key + 12))
    });
    let spare = (room - floor.iter().sum::<i32>()).max(0);
    let wanted = ideal.iter().zip(floor).map(|(a, b)| a - b).sum::<i32>();
    let widths = std::array::from_fn::<_, 3, _>(|i| {
        floor[i] + (ideal[i] - floor[i]) * spare.min(wanted) / wanted.max(1)
    });
    let mut x = left;
    let actions = std::array::from_fn(|i| {
        let rect = Rect::new(x, height - 80, widths[i], 46);
        x += widths[i] + 12;
        rect
    });
    let slider_left = x.max(width - 225);
    Transport {
        actions,
        captions: std::array::from_fn(|i| caption(widths[i], names[i], keys[i], 33)),
        slider: Rect::new(slider_left, height - 80, width - 93 - slider_left, 46),
        top: height - 80,
    }
}

impl Action {
    pub const fn id(self) -> &'static str {
        match self {
            Self::Mode(Mode::Automatic) => "studio.mode.automatic",
            Self::Mode(Mode::Assisted) => "studio.mode.assisted",
            Self::Mode(Mode::Manual) => "studio.mode.manual",
            Self::Place(Place::Computer) => "studio.place.computer",
            Self::Place(Place::Game) => "studio.place.game",
            Self::Learning => "studio.learning",
            Self::Sound => "studio.sound",
            Self::Mapping => "studio.mapping",
        }
    }
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mode(Mode::Automatic) => "Автоматически",
            Self::Mode(Mode::Assisted) => "Полуавтоматически",
            Self::Mode(Mode::Manual) => "Вручную",
            Self::Place(Place::Computer) => "На ПК",
            Self::Place(Place::Game) => "В игре",
            Self::Learning => "Обучение",
            Self::Sound => "Звук",
            Self::Mapping => "Раскладка",
        }
    }
}

/// A narrow client keeps all complete mode names, the independent destination
/// and learning visible. The score and transport retain their full height.
pub fn header(width: i32) -> [(Action, Rect); 8] {
    let left = 286;
    let room = (width - left - 32).max(532);
    let mut result = ACTIONS.map(|action| (action, Rect::default()));
    if room >= 994 {
        let widths = [144, 176, 104, 88, 96, 116, 96, 132];
        let mut x = left;
        for (i, size) in widths.into_iter().enumerate() {
            result[i].1 = Rect::new(x, 15, size, 34);
            x += size + 6;
        }
    } else {
        let mode_width = (room - 12) / 3;
        for (i, item) in result.iter_mut().take(3).enumerate() {
            item.1 = Rect::new(left + i as i32 * (mode_width + 6), 4, mode_width, 26);
        }
        let widths = [70, 78, 112, 84, room - 368];
        let mut x = left;
        for (i, size) in widths.into_iter().enumerate() {
            result[i + 3].1 = Rect::new(x, 34, size, 25);
            x += size + 6;
        }
    }
    result
}

pub fn section_rect(height: i32, index: usize) -> Rect {
    let stride = ((height - 132) / 8).clamp(38, 48);
    Rect::new(20, 90 + index as i32 * stride, 164, stride - 6)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    #[test]
    fn every_mode_and_place_remains_visible_without_overlap_at_supported_widths() {
        for width in [850, 880, 932, 1024, 1366, 1920] {
            let controls = header(width);
            for (index, (action, rect)) in controls.iter().enumerate() {
                assert_eq!(*action, ACTIONS[index]);
                assert!(rect.x >= 280 && rect.right() <= width - 30);
                assert!(rect.y >= 0 && rect.bottom() <= 63);
                assert!(rect.width >= 70 && rect.height >= 25);
                for (_, other) in &controls[index + 1..] {
                    assert!(!overlap(*rect, *other));
                }
            }
        }
    }

    #[test]
    fn learning_is_second_and_sections_fit_the_smallest_client() {
        assert_eq!(SECTIONS[1], "Обучение");
        for height in [500, 520, 768, 1080] {
            for i in 0..SECTIONS.len() {
                let rect = section_rect(height, i);
                assert!(rect.bottom() <= height - 20);
                for j in i + 1..SECTIONS.len() {
                    assert!(!overlap(rect, section_rect(height, j)));
                }
            }
        }
    }

    #[test]
    fn mode_and_destination_have_distinct_stable_commands() {
        let ids: std::collections::BTreeSet<_> = ACTIONS.map(Action::id).into_iter().collect();
        assert_eq!(ids.len(), ACTIONS.len());
        assert_eq!(Mode::default(), Mode::Automatic);
        assert_eq!(Place::default(), Place::Computer);
    }

    #[test]
    fn opened_studio_reserves_the_navigation_rail_at_compact_and_wide_sizes() {
        for width in [850, 880, 1024, 1366, 1920] {
            for height in [500, 520, 768, 1080] {
                let buttons = workflow(width, height);
                for (index, rect) in buttons.iter().enumerate() {
                    assert!(rect.x >= 208 && rect.right() <= width - 32);
                    for section in 0..SECTIONS.len() {
                        assert!(!overlap(*rect, section_rect(height, section)));
                    }
                    for other in &buttons[index + 1..] {
                        assert!(!overlap(*rect, *other));
                    }
                }
            }
        }
    }

    #[test]
    fn measured_workflow_keeps_actual_125_percent_words_inside_each_action() {
        // The enlarged row uses retained 0ffb8eab Windows GDI advances. Also
        // reserve a wider warning caption. The fixed row clipped five labels.
        let normal = [92, 73, 73, 65, 52, 34, 53];
        let enlarged = [120, 92, 94, 83, 66, 44, 66];
        let warning = [120, 92, 94, 83, 66, 44, 82];
        for width in [850, 880, 932, 1024, 1366, 1920] {
            for height in [500, 520, 768, 1080] {
                for names in [normal, enlarged, warning] {
                    let row = workflow_measured(width, height, names);
                    let padding = [4, 4, 4, 0, 4, 4, 0];
                    for (i, rect) in row.iter().enumerate() {
                        assert!(rect.x >= 208 && rect.right() <= width - 32);
                        assert!(rect.width - padding[i] >= names[i]);
                        assert_eq!(rect.height, 34);
                        assert_eq!(rect.y, row[0].y);
                        assert!(rect.contains(rect.x + rect.width / 2, rect.center_y()));
                        for other in &row[i + 1..] {
                            assert!(!overlap(*rect, *other));
                        }
                        for section in 0..SECTIONS.len() {
                            assert!(!overlap(*rect, section_rect(height, section)));
                        }
                    }
                }
            }
        }
        assert!(workflow(880, 520)[3].width < enlarged[3]);
    }

    #[test]
    fn practice_exit_notes_and_ownership_labels_keep_distinct_slots() {
        for width in 850..=1920 {
            for height in [500, 520, 768, 1080] {
                for inset in [0, STUDIO_INSET] {
                    let row = practice_toolbar(width, height, inset);
                    let slots = [row.exit, row.notes, row.human, row.program];
                    for (i, rect) in slots.iter().enumerate() {
                        assert!(rect.x >= 48 + inset && rect.right() <= width - 32);
                        for other in &slots[i + 1..] {
                            assert!(!overlap(*rect, *other), "width={width}, inset={inset}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn sidebar_transport_preserves_words_slider_and_keyboard_badges_when_they_fit() {
        for width in 850..=1920 {
            // Worst ordinary labels at normal and enlarged text, including
            // game preparation, Resume and longer remapped F-key captions.
            for names in [[65, 41, 35], [93, 94, 45], [115, 116, 52]] {
                for keys in [[None; 3], [Some(30); 3], [Some(46); 3]] {
                    let geometry = transport(width, 520, names, keys);
                    for (i, rect) in geometry.actions.iter().enumerate() {
                        assert!(rect.x >= 208 && rect.right() <= width - 32);
                        assert!(geometry.captions[i].available >= names[i]);
                        assert!(!overlap(*rect, geometry.slider));
                        for other in &geometry.actions[i + 1..] {
                            assert!(!overlap(*rect, *other));
                        }
                    }
                    assert!(geometry.slider.width >= 64);
                    assert!(geometry.slider.right() + 59 <= width - 32);
                }
            }
        }
    }
}
