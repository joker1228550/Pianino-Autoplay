//! One child-owned adaptive scorer. Actual validated capture attacks feed
//! Session; callers cannot supply phrase totals, grades or suggested levels.
use super::*;
use pianino_preview::practice::PreparedGameAdaptive;

pub(crate) struct Admission {
    pub context: Context,
    pub session: Session,
    pub song: Arc<Song>,
    pub prepared: PreparedGameAdaptive,
    pub timeline: Timeline,
    pub effective_timing: (f64, u64),
    pub ready: Watermark,
    pub initial_edges: Vec<CapturedEdge>,
    pub start_at_ns: u64,
}

pub(crate) struct AdaptiveScoreOwner {
    owner: GameScoreOwner,
    prepared: PreparedGameAdaptive,
    frozen_through: u64,
}

impl AdaptiveScoreOwner {
    pub fn admit(mut request: Admission) -> Result<Self, Box<Rejected>> {
        let admission = (|| {
            if request.context.generation != request.ready.token().session() {
                return Err(Error::ContextChanged);
            }
            if !request
                .prepared
                .matches(&request.session, &request.song, request.effective_timing)
            {
                return Err(Error::PlanChanged);
            }
            GameClock::new_adaptive(
                &request.prepared,
                request.timeline,
                request.ready,
                &request.initial_edges,
                request.start_at_ns,
            )
            .map_err(Error::Clock)
        })();
        let clock = match admission {
            Ok(clock) => clock,
            Err(error) => {
                return Err(Box::new(Rejected {
                    error,
                    session: request.session,
                    song: request.song,
                }));
            }
        };
        if let Err(error) = request.session.stage_prepared_game_adaptive_timing(
            &request.prepared,
            &request.song,
            request.effective_timing,
        ) {
            return Err(Box::new(Rejected {
                error: Error::Scoring(error),
                session: request.session,
                song: request.song,
            }));
        }
        Ok(Self {
            owner: GameScoreOwner {
                context: request.context,
                session: request.session,
                song: request.song,
                clock,
                phase: Phase::Running,
                first_error: None,
            },
            prepared: request.prepared,
            frozen_through: 0,
        })
    }
    pub fn context(&self) -> Context {
        self.owner.context()
    }
    pub fn token(&self) -> Token {
        self.owner.token()
    }
    pub fn phase(&self) -> Phase {
        self.owner.phase()
    }
    pub fn session(&self) -> &Session {
        self.owner.session()
    }
    pub fn prepared(&self) -> &PreparedGameAdaptive {
        &self.prepared
    }
    pub fn frozen_through(&self) -> u64 {
        self.frozen_through
    }
    pub fn interrupt(&mut self, error: Error) {
        self.owner.interrupt(error);
    }

    fn advance(&mut self, frame: u64) -> Result<bool, Error> {
        let horizon = (u64::from(self.prepared.plan().commit_ahead_ms())
            * u64::from(pianino_preview::RATE))
        .div_ceil(1000);
        self.frozen_through = self
            .frozen_through
            .max(frame.checked_add(horizon).ok_or(Error::InputUnavailable)?);
        // Reserve Shift's eight millisecond lead as well. Driver protects the
        // displayed horizon; a newly chosen phrase starts beyond this extra
        // lead so none of its physical edges can enter that frozen prefix.
        let physical_margin = (8 * u64::from(pianino_preview::RATE)).div_ceil(1000);
        let frozen = self
            .frozen_through
            .checked_add(physical_margin)
            .ok_or(Error::InputUnavailable)?;
        self.owner
            .session
            .advance(frame, frozen)
            .map_err(Error::Scoring)
    }

    pub fn observe(
        &mut self,
        current: Context,
        edges: &[CapturedEdge],
        watermark: Watermark,
    ) -> Result<bool, Error> {
        if self.owner.phase == Phase::Interrupted {
            return Err(Error::Closed);
        }
        let result = self.observe_inner(current, edges, watermark);
        if let Err(error) = &result {
            self.owner.interrupt(error.clone());
        }
        result
    }
    fn observe_inner(
        &mut self,
        current: Context,
        edges: &[CapturedEdge],
        watermark: Watermark,
    ) -> Result<bool, Error> {
        if current != self.owner.context {
            return Err(Error::ContextChanged);
        }
        // All identities/sequences/timestamps are admitted before the first
        // attack. Synthetic program output never enters this capture batch.
        let batch = self
            .owner
            .clock
            .admit(edges, watermark)
            .map_err(Error::Clock)?;
        let mut changed = false;
        for attack in batch.attacks() {
            match attack.position() {
                Position::BeforeSource(frame) => {
                    self.owner
                        .session
                        .advance_game_adaptive_pre_roll(&self.prepared, frame)
                        .map_err(Error::Scoring)?;
                    self.owner
                        .session
                        .press_game_adaptive_pre_roll(&self.prepared, attack.pitch(), frame)
                        .map_err(Error::Scoring)?;
                }
                Position::InSource(frame) => {
                    changed |= self.advance(frame)?;
                    self.owner
                        .session
                        .press(attack.pitch(), frame)
                        .map_err(Error::Scoring)?;
                }
                Position::AfterTerminal(_) => {}
            }
        }
        match batch.frontier() {
            Position::BeforeSource(frame) => self
                .owner
                .session
                .advance_game_adaptive_pre_roll(&self.prepared, frame)
                .map_err(Error::Scoring)?,
            Position::InSource(_) | Position::AfterTerminal(_) => {
                changed |= self.advance(
                    batch
                        .advance_source_frame()
                        .ok_or(Error::InputUnavailable)?,
                )?;
            }
        }
        if batch.finish_time_ready() {
            self.owner.phase = Phase::AwaitingOutputClosure;
        }
        Ok(changed)
    }
    pub fn close(self, current: Context, output: &FinalReceipt) -> Closed {
        self.owner.close(current, output)
    }
}
