use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerPhase {
    Attached,
    Showing(RequestId),
    Armed(ReturnTicket),
    AwaitingExit(ReturnTicket),
    Finalized,
    Disconnected,
}

/// An instruction to show this owner's actual window. It is not a claim that
/// the window has been shown. The owner must call complete_show afterwards.
#[derive(Debug, PartialEq, Eq)]
pub struct ShowPermit {
    identity: LaunchIdentity,
    request: RequestId,
}

impl ShowPermit {
    pub const fn identity(&self) -> LaunchIdentity {
        self.identity
    }

    pub const fn request(&self) -> RequestId {
        self.request
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Dispatch {
    Show(ShowPermit),
    Reply(ReplyFrame),
}

/// Produced once after consent AND independent native completion observations.
/// The receiving store method must consume it, match the retained Plan, and
/// perform its normal lease, signature and fresh-snapshot checks. This token
/// neither installs anything nor represents a successful installation.
#[derive(Debug, PartialEq, Eq)]
pub struct ApplyPermit {
    ticket: ReturnTicket,
}

impl ApplyPermit {
    pub const fn identity(&self) -> LaunchIdentity {
        self.ticket.identity
    }

    pub const fn offer(&self) -> PreparedOffer {
        self.ticket.offer
    }

    pub const fn ticket(&self) -> ReturnTicket {
        self.ticket
    }
}

/// One live owner connection and one immutable, already verified plan.
/// Deliberately not Clone: copying an owner must not duplicate an ApplyPermit.
#[derive(Debug, PartialEq, Eq)]
pub struct Owner {
    identity: LaunchIdentity,
    offer: Option<PreparedOffer>,
    activity: Activity,
    phase: OwnerPhase,
    last_request: u64,
    revision: u64,
}

impl Owner {
    pub fn new(identity: LaunchIdentity, offer: Option<PreparedOffer>) -> Result<Self, Error> {
        identity.validate()?;
        if let Some(offer) = offer {
            offer.validate(identity)?;
        }
        Ok(Self {
            identity,
            offer,
            activity: Activity::Idle,
            phase: OwnerPhase::Attached,
            last_request: 0,
            revision: 1,
        })
    }

    pub const fn identity(&self) -> LaunchIdentity {
        self.identity
    }

    pub const fn phase(&self) -> OwnerPhase {
        self.phase
    }

    pub fn status(&self) -> StatusFrame {
        let closed = matches!(self.phase, OwnerPhase::Finalized | OwnerPhase::Disconnected);
        StatusFrame {
            identity: self.identity,
            revision: self.revision,
            availability: if closed {
                Availability::Unavailable
            } else if self.activity == Activity::Busy || self.phase != OwnerPhase::Attached {
                Availability::Busy
            } else {
                Availability::Available
            },
            offer: if closed { None } else { self.offer },
        }
    }

    pub fn set_activity(&mut self, activity: Activity) -> Result<(), Rejection> {
        if matches!(self.phase, OwnerPhase::Finalized | OwnerPhase::Disconnected) {
            return Err(Rejection::Unavailable);
        }
        if activity != self.activity {
            let revision = self.next_revision()?;
            self.activity = activity;
            self.revision = revision;
        }
        Ok(())
    }

    pub fn receive(&mut self, frame: RequestFrame) -> Result<Dispatch, Rejection> {
        Packet::Request(frame)
            .validate()
            .map_err(|_| Rejection::Invalid)?;
        if frame.identity != self.identity {
            return Err(Rejection::ForeignLaunch);
        }
        if frame.id.get() <= self.last_request {
            return Err(Rejection::Replayed);
        }
        if matches!(self.phase, OwnerPhase::Finalized | OwnerPhase::Disconnected) {
            return Err(Rejection::Unavailable);
        }
        let (phase, result) = match frame.request {
            Request::ShowManager => {
                if self.phase != OwnerPhase::Attached {
                    return Err(Rejection::WrongPhase);
                }
                (
                    OwnerPhase::Showing(frame.id),
                    Dispatch::Show(ShowPermit {
                        identity: self.identity,
                        request: frame.id,
                    }),
                )
            }
            Request::BeginReturn(id) => {
                if self.phase != OwnerPhase::Attached {
                    return Err(Rejection::WrongPhase);
                }
                if self.activity != Activity::Idle {
                    return Err(Rejection::Busy);
                }
                let offer = self.offer.ok_or(Rejection::NoOffer)?;
                if id != offer.id {
                    return Err(Rejection::WrongOffer);
                }
                let ticket = ReturnTicket {
                    identity: self.identity,
                    offer,
                    begin: frame.id,
                };
                (
                    OwnerPhase::Armed(ticket),
                    Dispatch::Reply(self.reply(frame.id, Reply::ReturnGranted(ticket))),
                )
            }
            Request::CancelReturn(ticket) => {
                self.armed(ticket)?;
                (
                    OwnerPhase::Attached,
                    Dispatch::Reply(self.reply(frame.id, Reply::ReturnCancelled(ticket))),
                )
            }
            Request::CommitReturn(ticket) => {
                self.armed(ticket)?;
                if self.activity != Activity::Idle {
                    return Err(Rejection::Busy);
                }
                (
                    OwnerPhase::AwaitingExit(ticket),
                    Dispatch::Reply(self.reply(frame.id, Reply::ReturnCommitted(ticket))),
                )
            }
        };
        // Publish only after every check succeeds, including counter bounds.
        // Foreign, replayed, wrong-ticket and other refused requests are inert.
        let revision = self.next_revision()?;
        self.phase = phase;
        self.last_request = frame.id.get();
        self.revision = revision;
        Ok(result)
    }

    pub fn complete_show(
        &mut self,
        permit: &ShowPermit,
        observed: ShowObservation,
    ) -> Result<ReplyFrame, Rejection> {
        if permit.identity != self.identity {
            return Err(Rejection::ForeignLaunch);
        }
        if self.phase != OwnerPhase::Showing(permit.request) {
            return Err(Rejection::WrongPhase);
        }
        let (phase, reply) = match observed {
            ShowObservation::Visible { owner_pid, hwnd } => {
                if owner_pid != self.identity.owner_pid || hwnd == 0 {
                    return Err(Rejection::ForeignLaunch);
                }
                (OwnerPhase::Attached, Reply::ManagerShown)
            }
            ShowObservation::Unavailable => (OwnerPhase::Disconnected, Reply::ManagerUnavailable),
        };
        let revision = self.next_revision()?;
        self.phase = phase;
        self.revision = revision;
        Ok(self.reply(permit.request, reply))
    }

    pub fn finish(&mut self, observed: Completion) -> Result<ApplyPermit, CompletionError> {
        let OwnerPhase::AwaitingExit(ticket) = self.phase else {
            return Err(CompletionError::NotCommitted);
        };
        if observed.identity != self.identity {
            return Err(CompletionError::ForeignLaunch);
        }
        if observed.current_package != self.identity.current_package {
            return Err(CompletionError::CurrentChanged);
        }
        if Some(observed.prepared) != self.offer || observed.prepared != ticket.offer {
            return Err(CompletionError::OfferChanged);
        }
        if self.activity != Activity::Idle {
            return Err(CompletionError::Busy);
        }
        exited(
            observed.studio,
            self.identity.studio_pid,
            CompletionError::StudioRunning,
            CompletionError::StudioFailed,
        )?;
        exited(
            observed.supervisor,
            self.identity.supervisor_pid,
            CompletionError::SupervisorRunning,
            CompletionError::SupervisorFailed,
        )?;
        if observed.job != JobObservation::Inactive {
            return Err(CompletionError::JobActive);
        }
        if observed.journal != JournalObservation::Cleared {
            return Err(CompletionError::JournalPending);
        }
        if observed.snapshot != SnapshotObservation::Unchanged {
            return Err(CompletionError::SnapshotChanged);
        }
        let revision = self
            .revision
            .checked_add(1)
            .ok_or(CompletionError::Exhausted)?;
        self.phase = OwnerPhase::Finalized;
        self.revision = revision;
        Ok(ApplyPermit { ticket })
    }

    /// Disconnect revokes pending consent. It never substitutes for observing
    /// process exit and never produces an ApplyPermit.
    pub fn disconnect(&mut self) -> Result<(), Rejection> {
        if !matches!(self.phase, OwnerPhase::Disconnected | OwnerPhase::Finalized) {
            let revision = self.next_revision()?;
            self.phase = OwnerPhase::Disconnected;
            self.revision = revision;
        }
        Ok(())
    }

    /// EOF after Commit is expected when Studio exits. It preserves consent,
    /// but grants no completion evidence: finish still needs the retained
    /// native process, Job and journal observations. Earlier EOF revokes it.
    pub fn peer_closed(&mut self) -> Result<(), Rejection> {
        if matches!(
            self.phase,
            OwnerPhase::AwaitingExit(_) | OwnerPhase::Finalized
        ) {
            Ok(())
        } else {
            self.disconnect()
        }
    }

    fn armed(&self, ticket: ReturnTicket) -> Result<(), Rejection> {
        match self.phase {
            OwnerPhase::Armed(expected) if expected == ticket => Ok(()),
            OwnerPhase::Armed(_) => Err(Rejection::WrongTicket),
            _ => Err(Rejection::WrongPhase),
        }
    }

    fn reply(&self, id: RequestId, reply: Reply) -> ReplyFrame {
        ReplyFrame {
            identity: self.identity,
            id,
            reply,
        }
    }

    fn next_revision(&self) -> Result<u64, Rejection> {
        self.revision.checked_add(1).ok_or(Rejection::Exhausted)
    }
}

fn exited(
    value: ProcessObservation,
    expected: u32,
    running: CompletionError,
    failed: CompletionError,
) -> Result<(), CompletionError> {
    match value {
        ProcessObservation::Running { pid } | ProcessObservation::Exited { pid, .. }
            if pid != expected =>
        {
            Err(CompletionError::ForeignLaunch)
        }
        ProcessObservation::Running { .. } => Err(running),
        ProcessObservation::Exited { code: 0, .. } => Ok(()),
        ProcessObservation::Exited { .. } => Err(failed),
    }
}
