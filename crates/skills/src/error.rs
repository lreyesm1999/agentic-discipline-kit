//! The refusal type: a stable code plus a human message.

use std::fmt;

/// A refusal. Callers match on `code`; the message is advice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillError {
    pub code: &'static str,
    pub message: String,
}

impl SkillError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for SkillError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SkillError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_names_its_code() {
        let refusal = SkillError::new("UNKNOWN_SKILL", "Unknown skill: a");
        assert_eq!(refusal.to_string(), "UNKNOWN_SKILL: Unknown skill: a");
    }
}
