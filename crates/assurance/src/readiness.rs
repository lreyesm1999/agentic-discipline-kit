//! `Plane.readiness` over facts the caller has already read from the store.

use crate::json::{object, truthy};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadinessStatus {
    Ready,
    ReadyWithManagedUncertainty,
    Blocked,
}

impl ReadinessStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            ReadinessStatus::Ready => "READY",
            ReadinessStatus::ReadyWithManagedUncertainty => "READY_WITH_MANAGED_UNCERTAINTY",
            ReadinessStatus::Blocked => "BLOCKED",
        }
    }
}

/// A requirement entity the task names.
#[derive(Debug, Clone, PartialEq)]
pub struct Requirement {
    pub id: String,
    pub lifecycle: String,
    pub stale: bool,
}

/// Everything `Plane.readiness` reads, already measured.
#[derive(Debug, Clone, Default)]
pub struct ReadinessFacts {
    /// Each dependency and whether `proof_current` holds for it, in contract order.
    pub dependencies: Vec<(String, bool)>,
    pub requirements: Vec<Requirement>,
    pub verifier_commands: Vec<Vec<String>>,
    pub allowed_commands: Vec<Vec<String>>,
    /// Ids of CONFLICTING claims about any required subject, in store order.
    pub conflicting_claims: Vec<String>,
    /// The task's `blocker` field, if any (only its truthiness matters).
    pub blocker: Option<Value>,
    /// `intelligence_snapshot(...)["reasons"]`.
    pub intelligence_reasons: Vec<Value>,
    /// Ids of intelligence constraints marked `normative: true`.
    pub normative_constraints: Vec<String>,
    pub acceptance: Vec<String>,
    pub has_assumptions: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Readiness {
    pub status: ReadinessStatus,
    pub reasons: Vec<Value>,
}

fn word(character: char) -> bool {
    character.is_alphanumeric() || character == '_' || character == '-'
}

/// `re.search(rf"(?<![\w-]){re.escape(id)}(?![\w-])", criterion)`.
///
/// Python's `\w` is approximated by `char::is_alphanumeric` plus `_`; the two agree on
/// letters and digits but differ on a few combining marks and letter-numbers.
pub fn mentions(criterion: &str, id: &str) -> bool {
    // Every start position, overlapping ones included, as `re.search` tries them.
    let starts = criterion
        .char_indices()
        .map(|(i, _)| i)
        .chain([criterion.len()]);
    starts
        .filter(|start| criterion[*start..].starts_with(id))
        .any(|start| {
            let before = criterion[..start].chars().next_back();
            let after = criterion[start + id.len()..].chars().next();
            !before.is_some_and(word) && !after.is_some_and(word)
        })
}

pub fn readiness(facts: &ReadinessFacts) -> Readiness {
    let mut reasons = Vec::new();
    for (id, current) in &facts.dependencies {
        if !current {
            reasons.push(object([
                ("type", "dependency".into()),
                ("id", id.as_str().into()),
            ]));
        }
    }
    for requirement in &facts.requirements {
        if requirement.lifecycle != "ACTIVE" || requirement.stale {
            reasons.push(object([
                ("type", "knowledge".into()),
                ("id", requirement.id.as_str().into()),
            ]));
        }
    }
    for command in &facts.verifier_commands {
        if !facts.allowed_commands.contains(command) {
            reasons.push(object([
                ("type", "unapproved_command".into()),
                ("command", command.clone().into()),
            ]));
        }
    }
    for id in &facts.conflicting_claims {
        reasons.push(object([
            ("type", "conflict".into()),
            ("id", id.as_str().into()),
        ]));
    }
    if let Some(blocker) = facts.blocker.as_ref().filter(|b| truthy(b)) {
        reasons.push(object([
            ("type", "human".into()),
            ("reason", blocker.clone()),
        ]));
    }
    reasons.extend(facts.intelligence_reasons.iter().cloned());
    for id in &facts.normative_constraints {
        if !facts
            .acceptance
            .iter()
            .any(|criterion| mentions(criterion, id))
        {
            reasons.push(object([
                ("type", "intelligence_constraint_unmapped".into()),
                ("id", id.as_str().into()),
            ]));
        }
    }
    let status = if !reasons.is_empty() {
        ReadinessStatus::Blocked
    } else if facts.has_assumptions {
        ReadinessStatus::ReadyWithManagedUncertainty
    } else {
        ReadinessStatus::Ready
    };
    Readiness { status, reasons }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constraint_mentions_respect_word_boundaries() {
        assert!(mentions("Satisfies C-1 fully", "C-1"));
        assert!(!mentions("Satisfies C-12", "C-1"));
        for joined in ["xC-1", "x_C-1", "x-C-1", "C-1_", "C-1-"] {
            assert!(!mentions(joined, "C-1"), "{joined}");
        }
        assert!(mentions("(C-1)", "C-1"));
    }

    #[test]
    fn assumptions_downgrade_ready() {
        let facts = ReadinessFacts {
            has_assumptions: true,
            ..ReadinessFacts::default()
        };
        assert_eq!(
            readiness(&facts).status,
            ReadinessStatus::ReadyWithManagedUncertainty
        );
        let blocked = ReadinessFacts {
            blocker: Some("why?".into()),
            ..facts
        };
        assert_eq!(readiness(&blocked).status, ReadinessStatus::Blocked);
    }
}
