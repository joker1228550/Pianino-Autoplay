//! Parent-side admission for observations. No received packet becomes an
//! output authority; a child exit is never substituted for a final receipt.
use super::{
    Error,
    protocol::{Binding, Finished, Message, Progress, Rejected},
};
use crate::acapella::{
    game_performance::payload::ReviewContract, game_performance_live::guide::Guide,
};

pub(super) struct Channel {
    pub binding: Binding,
    pub prepared: bool,
    arm_sent: bool,
    pub armed: bool,
    pub progress: Option<Progress>,
    pub finished: Option<Finished>,
    pub rejected: Option<Rejected>,
    pub failure: Option<Error>,
    pub exit: Option<i32>,
    sequence: u64,
    review_contract: Option<ReviewContract>,
    guide: Option<Guide>,
}
impl Channel {
    pub fn new(binding: Binding) -> Self {
        Self {
            binding,
            prepared: false,
            arm_sent: false,
            armed: false,
            progress: None,
            finished: None,
            rejected: None,
            failure: None,
            exit: None,
            sequence: 0,
            review_contract: None,
            guide: None,
        }
    }
    pub fn with_contract(
        binding: Binding,
        review_contract: ReviewContract,
        guide: Guide,
    ) -> Result<Self, Error> {
        if review_contract.summary() != binding.summary {
            return Err(Error::Identity);
        }
        let mut channel = Self::new(binding);
        channel.review_contract = Some(review_contract);
        channel.guide = Some(guide);
        Ok(channel)
    }
    pub fn arm(&mut self) -> Result<Message, Error> {
        if !self.prepared
            || self.arm_sent
            || self.failure.is_some()
            || self.exit.is_some()
            || (self.binding.summary.adaptive && self.review_contract.is_none())
        {
            return Err(Error::Phase);
        }
        self.arm_sent = true;
        Ok(Message::Arm(self.binding.clone()))
    }
    pub fn fail(&mut self, error: Error) {
        if self.finished.is_none() {
            self.failure.get_or_insert(error);
        }
    }
    fn progress(&self, value: &Progress) -> Result<(), Error> {
        value.check(&self.binding)?;
        if let Some(guide) = &self.guide {
            guide
                .from_progress(Some(*value))
                .map_err(|_| Error::Identity)?;
        }
        if value.sequence() != self.sequence.checked_add(1).ok_or(Error::Sequence)? {
            return Err(Error::Sequence);
        }
        if let Some(prior) = self.progress {
            if prior
                .musical_frame()
                .is_some_and(|frame| value.musical_frame().is_none_or(|next| next < frame))
            {
                return Err(Error::Clock);
            }
            if value.admitted_horizon() < prior.admitted_horizon() {
                return Err(Error::Clock);
            }
            let old = prior.score();
            let next = value.score();
            let a = old.results;
            let b = next.results;
            if next.points < old.points
                || next.best_combo < old.best_combo
                || [
                    b.perfect < a.perfect,
                    b.great < a.great,
                    b.good < a.good,
                    b.miss < a.miss,
                    b.wrong < a.wrong,
                ]
                .contains(&true)
            {
                return Err(Error::Sequence);
            }
        }
        Ok(())
    }
    pub fn accept(&mut self, message: Message) -> Result<(), Error> {
        if self.finished.is_some() || self.rejected.is_some() {
            return Err(Error::Phase);
        }
        match message {
            Message::Prepared(binding)
                if binding == self.binding && !self.prepared && !self.arm_sent =>
            {
                self.prepared = true;
            }
            Message::Armed(binding) if binding == self.binding && self.arm_sent && !self.armed => {
                self.armed = true;
            }
            Message::Progress(progress) if self.armed => {
                self.progress(&progress)?;
                self.sequence = progress.sequence();
                self.progress = Some(progress);
            }
            Message::Finished(finished)
                if self.armed
                    || (self.arm_sent
                        && finished.outcome()
                            == pianino_preview::practice::ReviewOutcome::Interrupted) =>
            {
                finished.check(&self.binding)?;
                if let Some(contract) = &self.review_contract {
                    if let Some(detail) = finished.review().map_err(|_| Error::Identity)? {
                        let plan = &detail.snapshot.plan;
                        contract
                            .validate_review_plan(plan)
                            .map_err(|_| Error::Identity)?;
                        if contract
                            .expected_attacks(plan)
                            .map_err(|_| Error::Identity)?
                            != finished.progress().expected_attacks()
                            || contract.program_edges(plan).map_err(|_| Error::Identity)?
                                != finished.scheduler().total
                        {
                            return Err(Error::Identity);
                        }
                    }
                }
                self.progress(&finished.progress())?;
                self.sequence = finished.progress().sequence();
                self.finished = Some(finished);
            }
            Message::Rejected(rejected) if rejected.binding == self.binding && !self.armed => {
                self.rejected = Some(rejected);
            }
            _ => return Err(Error::Phase),
        }
        Ok(())
    }
}
