//! The existing skill-test surface, shared by paint, pointer and UI Automation.
//! This describes visible controls only; the assessment engine owns all actions.
use pianino_neon::appearance::reflow::Rect;

pub const TITLE: &str = "Тест навыков";
pub const READY_COUNT: &str = "72 ГРУППЫ    /    ОКОЛО 28 СЕКУНД";
pub const READY_TITLE: &str = "Играйте в момент подсветки";
pub const READY_KEYS: &str =
    "Используйте физические клавиши латинской раскладки. Отпускайте их после удара.";
pub const READY_CHORDS: &str =
    "Для чёрных клавиш удерживайте Shift. В аккорде нажимайте все клавиши вместе.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Ready,
    Choice,
    Playing,
    Review,
    Rejected,
}
impl Stage {
    pub fn id(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::Choice => "choice",
            Self::Playing => "playing",
            Self::Review => "review",
            Self::Rejected => "rejected",
        }
    }
    pub fn actions(self, assist: bool, profile: bool) -> Vec<Action> {
        let mut actions = vec![Action::Cancel];
        if self == Self::Ready {
            if assist {
                actions.push(Action::OpenProfile);
            }
            if profile {
                actions.push(Action::BasicProfile);
            }
        } else if matches!(self, Self::Review | Self::Rejected) {
            actions.push(Action::Retry);
        }
        if let Some(primary) = match self {
            Self::Ready => Some(Action::Start),
            Self::Choice => Some(Action::ApplyProfile),
            Self::Review => Some(Action::SaveResult),
            Self::Playing | Self::Rejected => None,
        } {
            actions.push(primary);
        }
        actions
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Cancel,
    OpenProfile,
    BasicProfile,
    Retry,
    Start,
    ApplyProfile,
    SaveResult,
}
impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Self::Cancel => "learning.assessment.cancel",
            Self::OpenProfile => "learning.assessment.open-profile",
            Self::BasicProfile => "learning.assessment.basic-profile",
            Self::Retry => "learning.assessment.retry",
            Self::Start => "learning.assessment.start",
            Self::ApplyProfile => "learning.assessment.apply-profile",
            Self::SaveResult => "learning.assessment.save-result",
        }
    }
    pub fn key(self) -> usize {
        match self {
            Self::Cancel => 27,
            Self::OpenProfile => 0x25,
            Self::BasicProfile => 0x27,
            Self::Retry => 0x52,
            Self::Start | Self::ApplyProfile | Self::SaveResult => 13,
        }
    }
    pub fn primary(self) -> bool {
        matches!(self, Self::Start | Self::ApplyProfile | Self::SaveResult)
    }
    pub fn label(self, assist: bool) -> &'static str {
        match self {
            Self::Cancel => "Отмена   Esc",
            Self::OpenProfile => "←  Открыть…",
            Self::BasicProfile => "Базовые  →",
            Self::Retry => "Повторить",
            Self::Start => "Начать   Enter",
            Self::ApplyProfile => "Применить   Enter",
            Self::SaveResult if assist => "Применить   Enter",
            Self::SaveResult => "Сохранить   Enter",
        }
    }
    pub fn focus(self) -> usize {
        0x3000 + self as usize
    }
}

pub struct View {
    pub width: i32,
    pub height: i32,
    pub stage: Stage,
    pub assist: bool,
    pub profile: bool,
}
impl View {
    pub fn title(&self) -> Rect {
        Rect::new(36, 94, self.width - 340, 28)
    }
    pub fn panel(&self) -> Rect {
        Rect::new(36, 150, self.width - 72, self.height - 302)
    }
    pub fn body(&self) -> Rect {
        Rect::new(66, 150, self.width - 132, self.height - 302)
    }
    pub fn status(&self) -> Rect {
        Rect::new(36, self.height - 130, self.width - 72, 24)
    }
    pub fn controls(&self) -> Vec<(Action, Rect)> {
        let y = self.height - 78;
        self.stage
            .actions(self.assist, self.profile)
            .into_iter()
            .map(|action| {
                let rect = match action {
                    Action::Cancel => Rect::new(36, y, 158, 44),
                    Action::OpenProfile | Action::Retry => Rect::new(208, y, 170, 44),
                    Action::BasicProfile => Rect::new(392, y, 170, 44),
                    _ => Rect::new(self.width - 258, y, 222, 44),
                };
                (action, rect)
            })
            .collect()
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<Action> {
        self.controls()
            .into_iter()
            .find_map(|(action, rect)| rect.contains(x, y).then_some(action))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_ready_owns_start_and_cancel_without_assist_profile_controls() {
        let view = View {
            width: 880,
            height: 520,
            stage: Stage::Ready,
            assist: false,
            profile: false,
        };
        assert_eq!(
            view.controls().iter().map(|(a, _)| *a).collect::<Vec<_>>(),
            [Action::Cancel, Action::Start]
        );
        assert_eq!(view.hit(37, 443).map(Action::key), Some(27));
        assert_eq!(view.hit(623, 443).map(Action::key), Some(13));
        assert_eq!(view.hit(209, 443), None);
        assert_eq!(view.hit(393, 443), None);
        assert_eq!(view.hit(623, 485), Some(Action::Start));
        assert_eq!(view.hit(623, 486), None);
        assert_eq!(view.hit(844, 443), None);
    }

    #[test]
    fn every_assessment_stage_uses_disjoint_visible_controls_at_supported_sizes() {
        for (width, height) in [(850, 500), (880, 520), (1366, 768), (1920, 1080)] {
            for stage in [
                Stage::Ready,
                Stage::Choice,
                Stage::Playing,
                Stage::Review,
                Stage::Rejected,
            ] {
                for (assist, profile) in [(false, false), (true, false), (true, true)] {
                    let view = View {
                        width,
                        height,
                        stage,
                        assist,
                        profile,
                    };
                    let controls = view.controls();
                    for (index, (action, rect)) in controls.iter().enumerate() {
                        assert!(rect.x >= 36 && rect.right() <= width - 36);
                        assert!(rect.y > view.status().bottom() && rect.bottom() < height);
                        assert_eq!(view.hit(rect.x, rect.y), Some(*action));
                        assert_eq!(view.hit(rect.right() - 1, rect.bottom() - 1), Some(*action));
                        for (other, next) in &controls[index + 1..] {
                            assert_ne!(action.id(), other.id());
                            assert!(rect.right() <= next.x || next.right() <= rect.x);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn playing_and_rejected_views_offer_no_primary_action() {
        let mut view = View {
            width: 880,
            height: 520,
            stage: Stage::Ready,
            assist: true,
            profile: true,
        };
        for stage in [Stage::Playing, Stage::Rejected] {
            view.stage = stage;
            assert_eq!(view.hit(623, 443), None);
            assert!(!view.controls().iter().any(|(action, _)| action.primary()));
            assert_eq!(view.hit(37, 443), Some(Action::Cancel));
        }
        view.stage = Stage::Review;
        assert_eq!(view.hit(623, 443), Some(Action::SaveResult));
        assert_ne!(Action::Start.id(), Action::SaveResult.id());
        view.stage = Stage::Choice;
        assert_eq!(view.hit(623, 443), Some(Action::ApplyProfile));
        assert_ne!(Action::ApplyProfile.id(), Action::SaveResult.id());
    }
}
