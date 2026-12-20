//! A cached original return state machine for each owner-issued staged offer.
//! Metadata alone cannot attach it: only the actual wrapped Status may do so.
use crate::update_owner::{
    ClientPhase, ClientState, LaunchIdentity, PreparedOffer, Rejection, StatusFrame,
};

pub struct ReturnClient {
    identity: LaunchIdentity,
    expected: Option<PreparedOffer>,
    client: Option<ClientState>,
}

impl ReturnClient {
    pub fn new(identity: LaunchIdentity) -> Result<Self, crate::update_owner::Error> {
        identity.validate()?;
        Ok(Self {
            identity,
            expected: None,
            client: None,
        })
    }

    /// Repeating the same offer retains all request/status counters. A new
    /// immutable offer may replace an attached dormant session, never a ticket.
    pub fn observe(&mut self, offer: PreparedOffer) -> Result<(), Rejection> {
        offer
            .validate(self.identity)
            .map_err(|_| Rejection::Invalid)?;
        if let Some(expected) = self.expected {
            let phase = self.client.as_ref().ok_or(Rejection::Invalid)?.phase();
            if expected == offer {
                return if matches!(phase, ClientPhase::Connecting | ClientPhase::Attached) {
                    Ok(())
                } else {
                    Err(Rejection::Busy)
                };
            }
            if expected.id == offer.id {
                return Err(Rejection::WrongOffer);
            }
            if phase != ClientPhase::Attached {
                return Err(Rejection::Busy);
            }
        }
        self.client = Some(ClientState::new(self.identity).map_err(|_| Rejection::Invalid)?);
        self.expected = Some(offer);
        Ok(())
    }

    pub fn accept_status(&mut self, status: StatusFrame) -> Result<(), Rejection> {
        if status.identity != self.identity {
            return Err(Rejection::ForeignLaunch);
        }
        if status.offer != self.expected || self.expected.is_none() {
            return Err(Rejection::WrongOffer);
        }
        self.client
            .as_mut()
            .ok_or(Rejection::NoOffer)?
            .accept_status(status)
    }

    pub const fn client(&self) -> Option<&ClientState> {
        self.client.as_ref()
    }
    pub fn client_mut(&mut self) -> Option<&mut ClientState> {
        self.client.as_mut()
    }
}
