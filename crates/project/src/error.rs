//! What an operation can fail with, told apart the way the callers in Python tell them apart.

use adk_assurance::ControlError;
use adk_assurance_plane::StoreError;
use serde_json::{Value, json};
use std::fmt;

/// A failure. Its text is Python's `str(exception)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// `AgenticError`.
    Agentic(String),
    /// `ControlError`, an `AgenticError` with a code.
    Control(ControlError),
    /// `ValueError`, and what ends Python with a traceback.
    Value(String),
    /// `OSError`.
    Os(String),
    /// `sqlite3.Error`.
    Sqlite(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    /// `isinstance(exc, AgenticError)`.
    pub fn is_agentic(&self) -> bool {
        matches!(self, Error::Agentic(_) | Error::Control(_))
    }

    /// `exc.code`, as the control command line reports it.
    pub fn code(&self) -> &'static str {
        match self {
            Error::Control(error) => error.code,
            _ => "OPERATION_FAILED",
        }
    }

    /// What the command line prints for a failure, before it exits with 2.
    pub fn report(&self) -> Value {
        json!({"status": "ERROR", "error": self.to_string()})
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Error::Control(error) => &error.message,
            Error::Agentic(text) | Error::Value(text) | Error::Os(text) | Error::Sqlite(text) => {
                text
            }
        })
    }
}

impl std::error::Error for Error {}

impl From<ControlError> for Error {
    fn from(error: ControlError) -> Self {
        Error::Control(error)
    }
}

impl From<StoreError> for Error {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::Control(error) => Error::Control(error),
            StoreError::Sqlite(error) => Error::Sqlite(error.to_string()),
            StoreError::Json(error) => Error::Value(error.to_string()),
            StoreError::Io(error) => Error::Os(crate::files::os_text(&error, None)),
        }
    }
}

pub fn agentic<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::Agentic(text.into()))
}

pub fn value<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::Value(text.into()))
}
