use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientPhase {
    Connecting,
    Attached,
    ShowPending,
    BeginPending,
    Armed,
    Closing,
    CancelPending,
    CommitPending,
    Committed,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientEvent {
    ManagerShown,
    ManagerUnavailable,
    ReturnGranted(ReturnTicket),
    CancelRequired(ReturnTicket),
    ReturnCancelled,
    ReturnCommitted,
    Rejected(Rejection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Abandonment {
    WaitingForGrant,
    CancelRequired,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ClosePermit {
    identity: LaunchIdentity,
    ticket: ReturnTicket,
    page_generation: u64,
}

impl ClosePermit {
    pub const fn ticket(&self) -> ReturnTicket {
        self.ticket
    }

    pub const fn page_generation(&self) -> u64 {
        self.page_generation
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Connecting,
    Attached,
    Showing(RequestId),
    Beginning {
        request: RequestId,
        offer: PreparedOffer,
        page: u64,
        valid: bool,
    },
    Armed {
        ticket: ReturnTicket,
        page: u64,
        valid: bool,
    },
    Closing {
        ticket: ReturnTicket,
        page: u64,
    },
    Cancelling {
        request: RequestId,
        ticket: ReturnTicket,
    },
    Committing {
        request: RequestId,
        ticket: ReturnTicket,
    },
    Committed,
    Unavailable,
}

/// Local Studio state, initially unbound despite a syntactically valid
/// inherited bootstrap. Only an exact owner Status attaches the page.
#[derive(Debug, PartialEq, Eq)]
pub struct ClientState {
    identity: LaunchIdentity,
    stage: Stage,
    availability: Availability,
    offer: Option<PreparedOffer>,
    status_revision: u64,
    last_request: u64,
}

impl ClientState {
    pub fn new(identity: LaunchIdentity) -> Result<Self, Error> {
        identity.validate()?;
        Ok(Self {
            identity,
            stage: Stage::Connecting,
            availability: Availability::Unavailable,
            offer: None,
            status_revision: 0,
            last_request: 0,
        })
    }

    pub const fn identity(&self) -> LaunchIdentity {
        self.identity
    }

    pub const fn availability(&self) -> Availability {
        self.availability
    }

    pub const fn offer(&self) -> Option<PreparedOffer> {
        self.offer
    }

    pub const fn phase(&self) -> ClientPhase {
        match self.stage {
            Stage::Connecting => ClientPhase::Connecting,
            Stage::Attached => ClientPhase::Attached,
            Stage::Showing(_) => ClientPhase::ShowPending,
            Stage::Beginning { .. } => ClientPhase::BeginPending,
            Stage::Armed { .. } => ClientPhase::Armed,
            Stage::Closing { .. } => ClientPhase::Closing,
            Stage::Cancelling { .. } => ClientPhase::CancelPending,
            Stage::Committing { .. } => ClientPhase::CommitPending,
            Stage::Committed => ClientPhase::Committed,
            Stage::Unavailable => ClientPhase::Unavailable,
        }
    }

    /// The first valid status is the handshake. Later status revisions must
    /// increase and cannot replace this connection's immutable prepared plan.
    pub fn accept_status(&mut self, status: StatusFrame) -> Result<(), Rejection> {
        Packet::Status(status)
            .validate()
            .map_err(|_| Rejection::Invalid)?;
        if status.identity != self.identity {
            return Err(Rejection::ForeignLaunch);
        }
        if status.revision <= self.status_revision {
            return Err(Rejection::Replayed);
        }
        if matches!(self.stage, Stage::Unavailable | Stage::Committed) {
            return Err(Rejection::Unavailable);
        }
        if status.availability != Availability::Unavailable
            && self.status_revision != 0
            && status.offer != self.offer
        {
            return Err(Rejection::WrongOffer);
        }
        let stage = if status.availability == Availability::Unavailable {
            Stage::Unavailable
        } else if self.stage == Stage::Connecting {
            Stage::Attached
        } else {
            self.stage
        };
        self.stage = stage;
        self.availability = status.availability;
        self.offer = status.offer;
        self.status_revision = status.revision;
        Ok(())
    }

    pub fn show_manager(&mut self, id: RequestId) -> Result<RequestFrame, Rejection> {
        self.attached()?;
        self.request_id(id)?;
        self.stage = Stage::Showing(id);
        self.last_request = id.get();
        Ok(self.frame(id, Request::ShowManager))
    }

    pub fn begin_return(
        &mut self,
        id: RequestId,
        offer_id: OfferId,
        page_generation: u64,
        activity: Activity,
    ) -> Result<RequestFrame, Rejection> {
        self.attached()?;
        self.request_id(id)?;
        if self.availability != Availability::Available || activity != Activity::Idle {
            return Err(Rejection::Busy);
        }
        if page_generation == 0 {
            return Err(Rejection::StalePage);
        }
        let offer = self.offer.ok_or(Rejection::NoOffer)?;
        if offer.id != offer_id {
            return Err(Rejection::WrongOffer);
        }
        self.stage = Stage::Beginning {
            request: id,
            offer,
            page: page_generation,
            valid: true,
        };
        self.last_request = id.get();
        Ok(self.frame(id, Request::BeginReturn(offer_id)))
    }

    /// Call for an unsolicited page close/change, not the intentional page
    /// close after begin_closing. A delayed grant then requires cancellation;
    /// it can never authorize closing a later page or a later request.
    pub fn abandon_page(&mut self, page_generation: u64) -> Result<Abandonment, Rejection> {
        let (stage, outcome) = match self.stage {
            Stage::Beginning {
                request,
                offer,
                page,
                ..
            } if page == page_generation => (
                Stage::Beginning {
                    request,
                    offer,
                    page,
                    valid: false,
                },
                Abandonment::WaitingForGrant,
            ),
            Stage::Armed { ticket, page, .. } | Stage::Closing { ticket, page }
                if page == page_generation =>
            {
                (
                    Stage::Armed {
                        ticket,
                        page,
                        valid: false,
                    },
                    Abandonment::CancelRequired,
                )
            }
            Stage::Beginning { .. } | Stage::Armed { .. } | Stage::Closing { .. } => {
                return Err(Rejection::StalePage);
            }
            _ => return Err(Rejection::WrongPhase),
        };
        self.stage = stage;
        Ok(outcome)
    }

    pub fn receive(&mut self, frame: ReplyFrame) -> Result<ClientEvent, Rejection> {
        Packet::Reply(frame)
            .validate()
            .map_err(|_| Rejection::Invalid)?;
        if frame.identity != self.identity {
            return Err(Rejection::ForeignLaunch);
        }
        let request = match self.stage {
            Stage::Showing(id)
            | Stage::Beginning { request: id, .. }
            | Stage::Cancelling { request: id, .. }
            | Stage::Committing { request: id, .. } => id,
            _ => return Err(Rejection::WrongPhase),
        };
        if frame.id != request {
            return Err(Rejection::Replayed);
        }
        let (stage, event) = match (self.stage, frame.reply) {
            (Stage::Showing(_), Reply::ManagerShown) => {
                (Stage::Attached, ClientEvent::ManagerShown)
            }
            (Stage::Showing(_), Reply::ManagerUnavailable) => {
                (Stage::Unavailable, ClientEvent::ManagerUnavailable)
            }
            (
                Stage::Beginning {
                    request,
                    offer,
                    page,
                    valid,
                },
                Reply::ReturnGranted(ticket),
            ) => {
                if ticket.begin != request || ticket.offer != offer {
                    return Err(Rejection::WrongTicket);
                }
                (
                    Stage::Armed {
                        ticket,
                        page,
                        valid,
                    },
                    if valid {
                        ClientEvent::ReturnGranted(ticket)
                    } else {
                        ClientEvent::CancelRequired(ticket)
                    },
                )
            }
            (Stage::Cancelling { ticket, .. }, Reply::ReturnCancelled(actual)) => {
                if actual != ticket {
                    return Err(Rejection::WrongTicket);
                }
                (Stage::Attached, ClientEvent::ReturnCancelled)
            }
            (Stage::Committing { ticket, .. }, Reply::ReturnCommitted(actual)) => {
                if actual != ticket {
                    return Err(Rejection::WrongTicket);
                }
                (Stage::Committed, ClientEvent::ReturnCommitted)
            }
            (Stage::Showing(_) | Stage::Beginning { .. }, Reply::Rejected(reason)) => {
                (Stage::Attached, ClientEvent::Rejected(reason))
            }
            (Stage::Cancelling { .. } | Stage::Committing { .. }, Reply::Rejected(reason)) => {
                (Stage::Unavailable, ClientEvent::Rejected(reason))
            }
            _ => return Err(Rejection::WrongPhase),
        };
        self.stage = stage;
        if stage == Stage::Unavailable {
            self.availability = Availability::Unavailable;
            self.offer = None;
        }
        Ok(event)
    }

    /// Recheck the live page generation and actual App activity after the
    /// BeginReturn reply. The resulting permit survives the intentional page
    /// close and the normal WM_CLOSE guards, not an unrelated page change.
    pub fn begin_closing(
        &mut self,
        page_generation: u64,
        activity: Activity,
    ) -> Result<ClosePermit, Rejection> {
        let Stage::Armed {
            ticket,
            page,
            valid,
        } = self.stage
        else {
            return Err(Rejection::WrongPhase);
        };
        if !valid || page != page_generation {
            return Err(Rejection::StalePage);
        }
        if activity != Activity::Idle {
            return Err(Rejection::Busy);
        }
        self.stage = Stage::Closing { ticket, page };
        Ok(ClosePermit {
            identity: self.identity,
            ticket,
            page_generation: page,
        })
    }

    pub fn cancel_return(&mut self, id: RequestId) -> Result<RequestFrame, Rejection> {
        let ticket = match self.stage {
            Stage::Armed { ticket, .. } | Stage::Closing { ticket, .. } => ticket,
            _ => return Err(Rejection::WrongPhase),
        };
        self.request_id(id)?;
        self.stage = Stage::Cancelling {
            request: id,
            ticket,
        };
        self.last_request = id.get();
        Ok(self.frame(id, Request::CancelReturn(ticket)))
    }

    pub fn commit_return(
        &mut self,
        id: RequestId,
        permit: &ClosePermit,
        observed: GracefulFinalization,
    ) -> Result<RequestFrame, Rejection> {
        if permit.identity != self.identity {
            return Err(Rejection::ForeignLaunch);
        }
        if self.stage
            != (Stage::Closing {
                ticket: permit.ticket,
                page: permit.page_generation,
            })
        {
            return Err(Rejection::WrongPhase);
        }
        self.request_id(id)?;
        if !observed.complete() {
            return Err(Rejection::IncompleteShutdown);
        }
        self.stage = Stage::Committing {
            request: id,
            ticket: permit.ticket,
        };
        self.last_request = id.get();
        Ok(self.frame(id, Request::CommitReturn(permit.ticket)))
    }

    pub fn disconnect(&mut self) {
        self.stage = Stage::Unavailable;
        self.availability = Availability::Unavailable;
        self.offer = None;
    }

    fn attached(&self) -> Result<(), Rejection> {
        match self.stage {
            Stage::Attached => Ok(()),
            Stage::Connecting | Stage::Unavailable | Stage::Committed => {
                Err(Rejection::Unavailable)
            }
            _ => Err(Rejection::WrongPhase),
        }
    }

    fn request_id(&self, id: RequestId) -> Result<(), Rejection> {
        if id.get() <= self.last_request {
            Err(Rejection::Replayed)
        } else {
            Ok(())
        }
    }

    fn frame(&self, id: RequestId, request: Request) -> RequestFrame {
        RequestFrame {
            identity: self.identity,
            id,
            request,
        }
    }
}
