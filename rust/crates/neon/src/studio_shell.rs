//! Approved R2 root navigation and geometry. Selecting a mode or destination
//! is preparation only: execution remains an explicit transport command.
use pianino_neon::appearance::reflow::Rect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Studio,
    Learning,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Automatic,
    Assisted,
    Manual,
}
impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Автоматически",
            Self::Assisted => "Полуавтоматически",
            Self::Manual => "Вручную",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    #[default]
    Computer,
    Game,
}
impl Destination {
    pub fn label(self) -> &'static str {
        match self {
            Self::Computer => "На компьютере",
            Self::Game => "В игре",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Studio,
    Learning,
    MidiCatalog,
    NotesCatalog,
    Import,
    Recognition,
    Settings,
    Help,
    Mode(Mode),
    Destination(Destination),
    GameSetup,
    Overlay,
    AssistSetup,
    Assess,
    Review,
    Fragment,
    Source,
    Tracks,
    Adapt,
    Editor,
    Open,
    New,
    Library,
    Sound,
    Commands,
    Notifications,
}
impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Self::Studio => "r2.nav.studio",
            Self::Learning => "r2.nav.learning",
            Self::MidiCatalog => "r2.nav.midi-catalog",
            Self::NotesCatalog => "r2.nav.notes-catalog",
            Self::Import => "r2.nav.import",
            Self::Recognition => "r2.nav.recognition",
            Self::Settings => "r2.nav.settings",
            Self::Help => "r2.nav.help",
            Self::Mode(Mode::Automatic) => "r2.mode.automatic",
            Self::Mode(Mode::Assisted) => "r2.mode.assisted",
            Self::Mode(Mode::Manual) => "r2.mode.manual",
            Self::Destination(Destination::Computer) => "r2.destination.computer",
            Self::Destination(Destination::Game) => "r2.destination.game",
            Self::GameSetup => "r2.game.setup",
            Self::Overlay => "r2.overlay",
            Self::AssistSetup => "r2.assist.setup",
            Self::Assess => "r2.learning.assess",
            Self::Review => "r2.learning.review",
            Self::Fragment => "r2.learning.fragment",
            Self::Source => "r2.source",
            Self::Tracks => "r2.tracks",
            Self::Adapt => "r2.adapt",
            Self::Editor => "r2.editor",
            Self::Open => "r2.open",
            Self::New => "r2.new",
            Self::Library => "r2.library",
            Self::Sound => "r2.sound",
            Self::Commands => "r2.commands",
            Self::Notifications => "r2.notifications",
        }
    }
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
            Self::Mode(mode) => mode.label(),
            Self::Destination(destination) => destination.label(),
            Self::GameSetup => "Подготовка к игре",
            Self::Overlay => "Оверлей",
            Self::AssistSetup => "Профиль и помощь",
            Self::Assess => "Оценить уровень",
            Self::Review => "Разбор игры",
            Self::Fragment => "Учить фрагмент",
            Self::Source => "Партитура",
            Self::Tracks => "Дорожки",
            Self::Adapt => "Адаптация",
            Self::Editor => "Редактор",
            Self::Open => "Открыть композицию",
            Self::New => "Новая партия",
            Self::Library => "Вся библиотека",
            Self::Sound => "Звук",
            Self::Commands => "Поиск команд",
            Self::Notifications => "Уведомления",
        }
    }
}

pub const NAVIGATION: [Action; 8] = [
    Action::Studio,
    Action::Learning,
    Action::MidiCatalog,
    Action::NotesCatalog,
    Action::Import,
    Action::Recognition,
    Action::Settings,
    Action::Help,
];

#[derive(Default)]
pub struct State {
    pub page: Page,
    pub mode: Mode,
    pub destination: Destination,
    pub focus: Option<Action>,
    pub hover: Option<Action>,
    pub revision: u64,
}
impl State {
    pub fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.focus = None;
        self.hover = None;
    }
}

#[derive(Clone, Debug)]
pub struct Geometry {
    pub rail: Rect,
    pub title: Rect,
    pub context: Rect,
    pub score: Rect,
    pub keyboard: Rect,
    pub library: Rect,
    pub controls: Vec<(Action, Rect)>,
}
impl Geometry {
    pub fn new(width: i32, height: i32, page: Page, empty: bool) -> Self {
        let compact = height < 680;
        let rail_width = if width < 1100 { 148 } else { 176 };
        let left = rail_width + 16;
        let body_width = width - left - 24;
        let library_width = if width < 1100 { 210 } else { 256 };
        let library_x = width - 24 - library_width;
        let score_width = library_x - left - 14;
        let modes_y = if compact { 123 } else { 143 };
        let tools_y = modes_y + 48;
        let score_y = tools_y + if compact { 66 } else { 74 };
        let bottom = height - 153;
        let keyboard_height = if compact { 48 } else { 72 };
        let mut controls = Vec::new();
        for (i, action) in NAVIGATION.into_iter().enumerate() {
            let y = if i < 6 {
                78 + i as i32 * 43
            } else {
                height - 94 + (i - 6) as i32 * 43
            };
            controls.push((action, Rect::new(8, y, rail_width - 16, 36)));
        }
        controls.push((Action::Sound, Rect::new(width - 252, 16, 78, 32)));
        controls.push((Action::Commands, Rect::new(width - 166, 16, 142, 32)));
        controls.push((Action::Notifications, Rect::new(239, 13, 34, 38)));
        let title = Rect::new(left, 78, (body_width - 308).max(160), 32);
        let context = Rect::new(left, tools_y + 36, body_width, 18);
        let score = Rect::new(
            left,
            score_y + 24,
            score_width,
            (bottom - score_y - keyboard_height - 36).max(36),
        );
        let keyboard = Rect::new(left, bottom - keyboard_height, score_width, keyboard_height);
        let library = Rect::new(
            library_x,
            score_y - 12,
            library_width,
            bottom - score_y + 12,
        );
        if page == Page::Studio && !empty {
            controls.push((Action::GameSetup, Rect::new(width - 310, 78, 182, 34)));
            controls.push((Action::Overlay, Rect::new(width - 120, 78, 96, 34)));
            let third = (body_width - 16) / 3;
            for (i, mode) in [Mode::Automatic, Mode::Assisted, Mode::Manual]
                .into_iter()
                .enumerate()
            {
                controls.push((
                    Action::Mode(mode),
                    Rect::new(left + i as i32 * (third + 8), modes_y, third, 38),
                ));
            }
            let labels = [
                Action::Destination(Destination::Computer),
                Action::Destination(Destination::Game),
                Action::AssistSetup,
                Action::Assess,
                Action::Review,
            ];
            let widths = [144, 86, 157, 144, 114];
            let extra = ((body_width - widths.iter().sum::<i32>() - 24) / 5).max(0);
            let mut x = left;
            for (action, base) in labels.into_iter().zip(widths) {
                let w = base + extra;
                controls.push((action, Rect::new(x, tools_y, w, 32)));
                x += w + 6;
            }
            let tabs = [
                Action::Source,
                Action::Tracks,
                Action::Adapt,
                Action::Editor,
            ];
            let tab_width = (score_width - 136) / 4;
            for (i, action) in tabs.into_iter().enumerate() {
                controls.push((
                    action,
                    Rect::new(
                        left + i as i32 * (tab_width + 6),
                        score_y - 12,
                        tab_width,
                        29,
                    ),
                ));
            }
            controls.push((
                Action::Fragment,
                Rect::new(left + 4 * (tab_width + 6), score_y - 12, 112, 29),
            ));
        } else {
            let actions = if page == Page::Learning {
                [
                    Action::Assess,
                    Action::AssistSetup,
                    Action::Fragment,
                    Action::Review,
                ]
            } else {
                [Action::Open, Action::New, Action::Library, Action::Import]
            };
            let card_width = (body_width - 16) / 2;
            let count = if page == Page::Learning { 4 } else { 3 };
            for (i, action) in actions.into_iter().take(count).enumerate() {
                controls.push((
                    action,
                    Rect::new(
                        left + i as i32 % 2 * (card_width + 16),
                        modes_y + i as i32 / 2 * 86,
                        card_width,
                        64,
                    ),
                ));
            }
        }
        Self {
            rail: Rect::new(0, 64, rail_width, height - 64),
            title,
            context,
            score,
            keyboard,
            library,
            controls,
        }
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.controls
            .iter()
            .find_map(|(action, r)| r.contains(x, y).then_some(*action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approved_navigation_and_mode_identity_are_distinct() {
        assert_eq!(NAVIGATION[1], Action::Learning);
        let g = Geometry::new(1920, 1080, Page::Studio, false);
        let ids = g
            .controls
            .iter()
            .map(|(a, _)| a.id())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(ids.len(), g.controls.len());
        for (action, r) in &g.controls {
            assert_eq!(g.hit(r.x + r.width / 2, r.y + r.height / 2), Some(*action));
        }
    }
    #[test]
    fn root_targets_stay_inside_each_supported_window_without_overlap() {
        for (w, h) in [(880, 520), (1024, 768), (1366, 768), (1920, 1080)] {
            for (page, empty) in [
                (Page::Studio, false),
                (Page::Studio, true),
                (Page::Learning, false),
            ] {
                let g = Geometry::new(w, h, page, empty);
                for (i, (action, a)) in g.controls.iter().enumerate() {
                    assert!(
                        a.x >= 0 && a.y >= 0 && a.right() <= w && a.bottom() <= h,
                        "{w}×{h}: {action:?} {a:?}"
                    );
                    for (other, b) in &g.controls[i + 1..] {
                        assert!(
                            a.right() <= b.x
                                || b.right() <= a.x
                                || a.bottom() <= b.y
                                || b.bottom() <= a.y,
                            "{w}×{h}: {action:?} overlaps {other:?}"
                        );
                    }
                }
                if page == Page::Studio && !empty {
                    assert!(g.score.bottom() < g.keyboard.y);
                    assert!(g.keyboard.right() < g.library.x);
                    assert!(g.score.height >= 36);
                }
            }
        }
    }
}
