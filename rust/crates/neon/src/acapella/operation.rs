//! An explicit transport cancellation is distinct from an observed failure.
//! Only an admission check that reads the coordinator's own Stop token may
//! produce Cancelled. A later Stop never reclassifies an existing Fault.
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
            OperationError::Cancelled => "Операция Assist отменена.".into(),
            OperationError::Fault(error) => error,
        }
    }
}

impl std::fmt::Display for OperationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("Операция Assist отменена."),
            Self::Fault(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for OperationError {}
