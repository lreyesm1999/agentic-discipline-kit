//! What stops a command, by how the Python command line answers it.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateError {
    /// `AgenticError` and its subclasses.
    Agentic(String),
    /// `OSError` and `ValueError`: reported like the former, but not caught by the
    /// commands that expect a refusal of git.
    Other(String),
    /// An exception Python lets through: a traceback and exit code 1, with no answer.
    Crash(String),
}

pub type Result<T> = std::result::Result<T, GateError>;

impl GateError {
    pub fn message(&self) -> &str {
        match self {
            GateError::Agentic(text) | GateError::Other(text) | GateError::Crash(text) => text,
        }
    }
}

impl fmt::Display for GateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for GateError {}

pub(crate) fn refuse<T>(message: impl Into<String>) -> Result<T> {
    Err(GateError::Agentic(message.into()))
}
