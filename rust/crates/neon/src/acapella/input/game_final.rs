//! A same-child terminal observation, not an IPC frame or permission to
//! recreate old input ownership. Only the input owner can construct this
//! receipt in production. A decoded G9I1 State is deliberately another type.

use crate::acapella::assist_input::Token;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndReason {
    Normal,
    Cancelled,
    Fault,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageError {
    CommitFailed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(any(windows, test))]
pub(super) enum BuildError {
    Identity,
    Unreleased,
}

/// This type is only issued after the exact child owner is terminal. Empty
/// program ownership and a durable clean marker are independent facts. A
/// persistence failure cannot rewrite an already accepted native edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FinalReceipt {
    generation: u64,
    token: Token,
    reason: EndReason,
    remaining: u64,
    lease_clean: bool,
    storage_error: Option<StorageError>,
}

impl FinalReceipt {
    #[cfg(any(windows, test))]
    pub(in crate::acapella::input) fn from_terminal_owner(
        generation: u64,
        token: Token,
        reason: EndReason,
        remaining: u64,
        lease: Option<Result<(), StorageError>>,
    ) -> Result<Self, BuildError> {
        if generation == 0 || token.session() != generation || token.epoch() == 0 {
            return Err(BuildError::Identity);
        }
        // A dirty runtime owner must never even attempt a durable CLEAN
        // write. There is no boolean "confirmed" supplied by a parent.
        if remaining != 0 && lease.is_some() {
            return Err(BuildError::Unreleased);
        }
        Ok(Self {
            generation,
            token,
            reason,
            remaining,
            lease_clean: lease == Some(Ok(())),
            storage_error: lease.and_then(Result::err),
        })
    }

    pub fn generation(self) -> u64 {
        self.generation
    }
    pub fn token(self) -> Token {
        self.token
    }
    pub fn reason(self) -> EndReason {
        self.reason
    }
    pub fn program_clean(self) -> bool {
        self.remaining == 0
    }
    pub fn possible_owned(self) -> u64 {
        self.remaining
    }
    pub fn lease_clean(self) -> bool {
        self.lease_clean
    }
    pub fn storage_error(self) -> Option<StorageError> {
        self.storage_error
    }

    #[cfg(test)]
    pub(crate) fn fixture(
        generation: u64,
        token: Token,
        reason: EndReason,
        program_clean: bool,
        lease_clean: bool,
        storage_error: Option<StorageError>,
    ) -> Self {
        assert!(!lease_clean || storage_error.is_none());
        let lease = storage_error
            .map(Err)
            .or_else(|| lease_clean.then_some(Ok(())));
        Self::from_terminal_owner(
            generation,
            token,
            reason,
            if program_clean { 0 } else { 1 << 30 },
            lease,
        )
        .expect("coherent terminal fixture")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_identity_binds_the_child_generation_and_observer_epoch() {
        let token = Token::fixture(91, 7);
        let receipt =
            FinalReceipt::from_terminal_owner(91, token, EndReason::Cancelled, 0, Some(Ok(())))
                .unwrap();
        assert_eq!((receipt.generation(), receipt.token()), (91, token));
        for (generation, token) in [(0, token), (92, token), (91, Token::fixture(91, 0))] {
            assert_eq!(
                FinalReceipt::from_terminal_owner(generation, token, EndReason::Fault, 0, None),
                Err(BuildError::Identity)
            );
        }
    }

    #[test]
    fn a_retained_program_mask_cannot_claim_or_attempt_durable_clean() {
        let token = Token::fixture(91, 7);
        let remaining = (1 << 30) | (1 << 42);
        let receipt =
            FinalReceipt::from_terminal_owner(91, token, EndReason::Fault, remaining, None)
                .unwrap();
        assert_eq!(receipt.possible_owned(), remaining);
        assert!(!receipt.program_clean());
        assert!(!receipt.lease_clean());
        for lease in [Some(Ok(())), Some(Err(StorageError::CommitFailed))] {
            assert_eq!(
                FinalReceipt::from_terminal_owner(91, token, EndReason::Fault, remaining, lease),
                Err(BuildError::Unreleased)
            );
        }
    }

    #[test]
    fn failed_storage_commit_preserves_the_separate_program_clean_fact() {
        let receipt = FinalReceipt::from_terminal_owner(
            91,
            Token::fixture(91, 7),
            EndReason::Normal,
            0,
            Some(Err(StorageError::CommitFailed)),
        )
        .unwrap();
        assert!(receipt.program_clean());
        assert!(!receipt.lease_clean());
        assert_eq!(receipt.storage_error(), Some(StorageError::CommitFailed));
        assert_eq!(receipt.reason(), EndReason::Normal);
    }
}
