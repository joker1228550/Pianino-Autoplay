//! Approved R2 navigation. Pure geometry is shared by painting, pointer
//! targets and UI Automation; selecting an action never implies playback.
use crate::appearance::reflow::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Studio,
    Learning,
    MidiCatalog,
    NotesCatalog,
    Import,
    Recognition,
    Settings,
    Help,
}
impl Section {
    pub const ALL: [Self; 8] = [
        Self::Studio,
        Self::Learning,
        Self::MidiCatalog,
        Self::NotesCatalog,
        Self::Import,
        Self::Recognition,
        Self::Settings,
        Self::Help,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Studio => "Студия",
            Self::Learning => "Обучение",
            Self::MidiCatalog => "Каталог MIDI",
            Self::NotesCatalog => "Каталог нот",
            Self::Import => "Импорт",
            Self::Recognition => "Аудио → MIDI",
            Self::Settings => "Настройки",
            Self::Help => "Помощь",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Learning => "learning",
            Self::MidiCatalog => "midi-catalog",
            Self::NotesCatalog => "notes-catalog",
            Self::Import => "import",
            Self::Recognition => "recognition",
            Self::Settings => "settings",
            Self::Help => "help",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Automatic,
    Assist,
    Manual,
}
impl Mode {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::Assist, Self::Manual];
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Автоматически",
            Self::Assist => "Полуавтоматически",
            Self::Manual => "Вручную",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Section(Section),
    Mode(Mode),
    Computer,
    Game,
    Assess,
    Review,
    Fragment,
    Calibration,
}
impl Action {
    pub fn id(self) -> String {
        match self {
            Self::Section(s) => format!("navigation.{}", s.id()),
            Self::Mode(Mode::Automatic) => "studio.mode.automatic".into(),
            Self::Mode(Mode::Assist) => "studio.mode.assist".into(),
            Self::Mode(Mode::Manual) => "studio.mode.manual".into(),
            Self::Computer => "studio.destination.computer".into(),
            Self::Game => "studio.destination.game".into(),
            Self::Assess => "learning.assess".into(),
            Self::Review => "learning.review".into(),
            Self::Fragment => "learning.fragment".into(),
            Self::Calibration => "learning.calibration".into(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Section(s) => s.label(),
            Self::Mode(m) => m.label(),
            Self::Computer => "На ПК",
            Self::Game => "В игре…",
            Self::Assess => "Оценить уровень",
            Self::Review => "Разбор игры",
            Self::Fragment => "Учить фрагмент",
            Self::Calibration => "Калибровка ритма",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub width: i32,
    pub height: i32,
    pub rail: i32,
}
impl Geometry {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            rail: if width < 1100 { 138 } else { 170 },
        }
    }
    pub fn left(self) -> i32 {
        self.rail + 18
    }
    pub fn sections(self) -> [(Action, Rect); 8] {
        let gap = if self.height < 600 { 40 } else { 46 };
        std::array::from_fn(|i| {
            let y = match i {
                6 => self.height - 104,
                7 => self.height - 57,
                _ => 78 + i as i32 * gap + if i >= 2 { 16 } else { 0 },
            };
            (
                Action::Section(Section::ALL[i]),
                Rect::new(10, y, self.rail - 18, 34),
            )
        })
    }
    pub fn modes(self) -> [(Action, Rect); 5] {
        let left = self.left() + 16;
        let top = if self.height < 680 { 132 } else { 153 };
        let available = self.width - left - 36 - 158;
        let widths = [
            available * 34 / 100,
            available * 42 / 100,
            available - available * 34 / 100 - available * 42 / 100 - 12,
        ];
        let x1 = left + widths[0] + 6;
        let x2 = x1 + widths[1] + 6;
        [
            (
                Action::Mode(Mode::Automatic),
                Rect::new(left, top, widths[0], 32),
            ),
            (
                Action::Mode(Mode::Assist),
                Rect::new(x1, top, widths[1], 32),
            ),
            (
                Action::Mode(Mode::Manual),
                Rect::new(x2, top, widths[2], 32),
            ),
            (Action::Computer, Rect::new(self.width - 184, top, 62, 32)),
            (Action::Game, Rect::new(self.width - 116, top, 80, 32)),
        ]
    }
    pub fn learning(self) -> [(Action, Rect); 4] {
        let left = self.left() + 26;
        let width = self.width - left - 38;
        let compact = self.height < 600;
        let gap = if compact { 54 } else { 80 };
        let actions = [
            Action::Assess,
            Action::Fragment,
            Action::Review,
            Action::Calibration,
        ];
        std::array::from_fn(|i| {
            (
                actions[i],
                Rect::new(
                    left,
                    if compact { 252 } else { 285 } + i as i32 * gap,
                    width,
                    if compact { 44 } else { 52 },
                ),
            )
        })
    }
    pub fn learning_profile(self) -> Rect {
        Rect::new(
            self.left() + 26,
            151,
            self.width - self.left() - 64,
            if self.height < 600 { 90 } else { 116 },
        )
    }
    /// Direct learning entries share the second line of the existing title
    /// area. They do not consume another row of the compact piano roll.
    pub fn main_learning(self) -> [(Action, Rect); 3] {
        let compact = self.width < 1050;
        let widths = if compact {
            [124, 96, 114]
        } else {
            [164, 154, 162]
        };
        let mut x = self.width - 36 - widths.iter().sum::<i32>() - 16;
        let y = if self.height < 680 { 107 } else { 123 };
        let actions = [Action::Assess, Action::Review, Action::Fragment];
        std::array::from_fn(|i| {
            let r = Rect::new(x, y, widths[i], 24);
            x += widths[i] + 8;
            (actions[i], r)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.y + b.height && b.y < a.y + a.height
    }
    #[test]
    fn approved_sizes_keep_all_navigation_and_mode_targets_visible_and_disjoint() {
        for (width, height) in [
            (850, 500),
            (880, 520),
            (1024, 768),
            (1366, 768),
            (1920, 1080),
        ] {
            let g = Geometry::new(width, height);
            let controls: Vec<_> = g
                .sections()
                .into_iter()
                .chain(g.modes())
                .chain(g.main_learning())
                .collect();
            for (i, (_, r)) in controls.iter().enumerate() {
                assert!(r.x >= 0 && r.y >= 64 && r.right() <= width && r.y + r.height <= height);
                assert!(r.width >= 55 && r.height >= 24);
                for (_, next) in &controls[i + 1..] {
                    assert!(!overlap(*r, *next));
                }
            }
            for (_, rect) in g.learning() {
                assert!(rect.x > g.rail && rect.right() < width && rect.y + rect.height < height);
                assert!(rect.y > g.learning_profile().bottom());
            }
        }
    }
    #[test]
    fn every_visible_address_has_a_distinct_stable_action() {
        let g = Geometry::new(880, 520);
        let items: Vec<_> = g
            .sections()
            .into_iter()
            .chain(g.modes())
            .chain(g.learning())
            .collect();
        let ids: std::collections::BTreeSet<_> = items.iter().map(|(a, _)| a.id()).collect();
        assert_eq!(ids.len(), items.len());
        assert_eq!(Section::ALL[1], Section::Learning);
        assert_eq!(g.modes()[1].0, Action::Mode(Mode::Assist));
    }
}
