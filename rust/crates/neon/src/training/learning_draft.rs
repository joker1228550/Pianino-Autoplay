//! A closed Learning view keeps its local choices with the exact Training
//! take. A hidden Desk must not remain a legacy modal panel in Studio.
use super::*;
use pianino_midi::{Project, ProjectSnapshot};
use pianino_preview::practice::TakeIdentity;

pub(super) struct Draft {
    project: ProjectSnapshot,
    take: TakeIdentity,
    owner: u64,
    preparation: u64,
    desk: Desk,
}

impl Draft {
    fn matches(&self, training: &Training, project: &Project) -> bool {
        self.project.matches(project)
            && self.take == training.session.take_identity()
            && self.owner == training.reviews.owner
            && self.preparation == training.preparation_generation
    }

    pub(super) fn clear_ladder(&mut self) {
        self.desk.ladder = Default::default();
    }
}

impl Training {
    /// The caller first resolves an exercise's existing Return. A running or
    /// nested take cannot be parked as an ordinary navigation draft.
    pub(crate) fn suspend_learning(&mut self, project: &Project) -> bool {
        if self.active
            || self.is_saved_clip_active()
            || self
                .desk
                .as_ref()
                .is_none_or(|desk| desk.backup.is_some() || desk.page == Page::Playing)
        {
            return false;
        }
        self.learning_draft = Some(Box::new(Draft {
            project: project.snapshot(),
            take: self.session.take_identity(),
            owner: self.reviews.owner,
            preparation: self.preparation_generation,
            desk: self.desk.take().expect("idle learning draft"),
        }));
        // UIA visit identity is independent of the draft's take identity.
        // Retained providers from the closed view must stay unavailable.
        self.reviews.advance();
        true
    }

    /// Navigation never reparses, prepares, scores or starts a Session. Full
    /// preparation, source replacement and even equal-byte reopen retire a
    /// draft instead of applying its choices to a different owner.
    pub(crate) fn resume_learning(&mut self, project: &Project) -> bool {
        if self.active || self.is_saved_clip_active() || self.desk.is_some() {
            return false;
        }
        let Some(draft) = self.learning_draft.take() else {
            return false;
        };
        if !draft.matches(self, project) {
            return false;
        }
        self.desk = Some(draft.desk);
        self.reviews.advance();
        true
    }
}

#[cfg(test)]
mod tests;
