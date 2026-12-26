//! Main-score visibility belongs to an exact document and take. It never
//! copies or modifies the assignment: each drawn note reads today's mask.
use pianino_midi::{Project, ProjectSnapshot};
use pianino_preview::practice::{Session, TakeIdentity};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Human,
    Program,
}
impl Part {
    pub const ALL: [Self; 2] = [Self::Human, Self::Program];
    pub fn id(self) -> &'static str {
        match self {
            Self::Human => "studio.score.show-human",
            Self::Program => "studio.score.show-program",
        }
    }
    pub fn count(self, assigned: &[bool]) -> usize {
        assigned
            .iter()
            .filter(|&&human| human == (self == Self::Human))
            .count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Visibility {
    human: bool,
    program: bool,
}
impl Default for Visibility {
    fn default() -> Self {
        Self {
            human: true,
            program: true,
        }
    }
}
impl Visibility {
    pub fn shown(self, part: Part) -> bool {
        match part {
            Part::Human => self.human,
            Part::Program => self.program,
        }
    }
    pub fn toggle(&mut self, part: Part) {
        match part {
            Part::Human => self.human = !self.human,
            Part::Program => self.program = !self.program,
        }
    }
    pub fn empty(self) -> bool {
        !self.human && !self.program
    }
    pub fn allows(self, assigned: Option<bool>) -> bool {
        // Missing ownership is never interpreted as accompaniment. Keep such
        // a note visible; the real controls require the complete aligned mask.
        assigned.is_none_or(|human| self.shown(if human { Part::Human } else { Part::Program }))
    }
}

pub struct Bound {
    project: ProjectSnapshot,
    take: TakeIdentity,
    pub visibility: Visibility,
}
impl Bound {
    pub fn new(project: &Project, session: &Session) -> Self {
        Self {
            project: project.snapshot(),
            take: session.take_identity(),
            visibility: Visibility::default(),
        }
    }
    pub fn matches(&self, project: &Project, session: &Session) -> bool {
        self.project.matches(project) && self.take == session.take_identity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        Project::new(include_bytes!("../../../fixtures/neon-etude.mid")).unwrap()
    }

    #[test]
    fn each_category_can_be_hidden_and_restored_without_changing_ownership() {
        let assigned = [false, true, true, false, true];
        let original = assigned;
        let mut view = Visibility::default();
        assert!(assigned.into_iter().all(|human| view.allows(Some(human))));
        view.toggle(Part::Program);
        assert_eq!(
            assigned.map(|human| view.allows(Some(human))),
            [false, true, true, false, true]
        );
        view.toggle(Part::Human);
        assert!(view.empty());
        assert!(assigned.into_iter().all(|human| !view.allows(Some(human))));
        assert!(view.allows(None));
        view.toggle(Part::Program);
        assert_eq!(
            assigned.map(|human| view.allows(Some(human))),
            [true, false, false, true, false]
        );
        view.toggle(Part::Human);
        assert_eq!(view, Visibility::default());
        assert_eq!(assigned, original);
        assert_eq!(Part::Human.count(&assigned), 3);
        assert_eq!(Part::Program.count(&assigned), 2);
    }

    #[test]
    fn visibility_does_not_cache_an_assignment_or_change_the_scored_take() {
        let project = project();
        let mut session = Session::new(project.song(), "easy", 100).unwrap();
        let index = session.assigned().iter().position(|&human| human).unwrap();
        let note = &project.song().notes[index];
        let at = project
            .song()
            .tempo_map
            .tick_to_frame(note.start_tick, pianino_preview::RATE)
            .unwrap();
        session.advance(at, at + 2048).unwrap();
        session.press(note.pitch, at).unwrap();
        let before = (
            session.take_identity(),
            session.assigned().to_vec(),
            session.score(),
            session.events().to_vec(),
        );
        let mut filter = Bound::new(&project, &session);
        for part in [Part::Program, Part::Human, Part::Program, Part::Human] {
            filter.visibility.toggle(part);
            assert!(filter.matches(&project, &session));
        }
        assert_eq!(
            (
                session.take_identity(),
                session.assigned().to_vec(),
                session.score(),
                session.events().to_vec()
            ),
            before
        );
        filter.visibility.toggle(Part::Program);
        assert!(filter.visibility.allows(Some(true)));
        assert!(!filter.visibility.allows(Some(false)));
        assert_eq!(Part::Human.count(&[true, false]), 1);
        assert_eq!(Part::Human.count(&[true, true]), 2);
    }

    #[test]
    fn identical_reopened_document_and_restarted_take_do_not_inherit_hidden_notes() {
        let project = project();
        let mut session = Session::new(project.song(), "easy", 100).unwrap();
        let mut filter = Bound::new(&project, &session);
        filter.visibility.toggle(Part::Program);
        assert!(filter.matches(&project.clone(), &session));
        assert!(!filter.matches(&self::project(), &session));
        session.restart(100).unwrap();
        assert!(!filter.matches(&project, &session));
        let replacement = Bound::new(&project, &session);
        assert_eq!(replacement.visibility, Visibility::default());
    }
}
