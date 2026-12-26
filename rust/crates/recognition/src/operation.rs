//! Cancellation observed at a source checkpoint, distinct from a completed
//! read or validation failure. Legacy callers retain their String interface.
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OperationError {
    Cancelled,
    Fault(String),
}

impl OperationError {
    pub fn check_stop(stop: &AtomicBool) -> Result<(), Self> {
        if stop.load(Ordering::Acquire) {
            Err(Self::Cancelled)
        } else {
            Ok(())
        }
    }
}

impl From<String> for OperationError {
    fn from(error: String) -> Self {
        Self::Fault(error)
    }
}

impl From<&str> for OperationError {
    fn from(error: &str) -> Self {
        Self::Fault(error.into())
    }
}

impl From<OperationError> for String {
    fn from(error: OperationError) -> Self {
        match error {
            OperationError::Cancelled => crate::CANCELLED.into(),
            OperationError::Fault(message) => message,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_observed_checkpoint_creates_cancellation() {
        let stop = AtomicBool::new(true);
        assert_eq!(
            OperationError::check_stop(&stop),
            Err(OperationError::Cancelled)
        );
        assert_eq!(
            OperationError::from(crate::CANCELLED),
            OperationError::Fault(crate::CANCELLED.into())
        );
        assert_eq!(String::from(OperationError::Cancelled), crate::CANCELLED);
        assert_eq!(
            String::from(OperationError::Fault("read failed".into())),
            "read failed"
        );
    }
}
