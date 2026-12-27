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
}
