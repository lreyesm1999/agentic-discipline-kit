//! The refusal type: v2's `ControlError` code plus a human message.

use std::fmt;

/// A refusal. Only `code` is part of the v2 contract; the message is advice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlError {
    pub code: &'static str,
    pub message: String,
}

impl ControlError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for ControlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ControlError {}

/// `contracts.require`.
pub fn require(condition: bool, code: &'static str, message: &str) -> Result<(), ControlError> {
    if condition {
        Ok(())
    } else {
        Err(ControlError::new(code, message))
    }
}
