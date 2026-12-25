//! Context contracts: what a role needs, may use and must not see.
//!
//! `contracts/*.json` are the seven role contracts of the source, byte for byte. Their
//! budgets are in tokens; ADK decides in bytes, see [`ContextContract::budget_bytes`].

use crate::firewall::FirewallRules;
use crate::model::{Ratio, invalid, ratio, text, texts};
use adk_assurance::ControlError;
use serde_json::Value;

/// The estimate the control plane uses too. No budget is decided in tokens.
pub const BYTES_PER_TOKEN: usize = 4;

const FIELDS: [&str; 13] = [
    "name",
    "required_types",
    "optional_types",
    "excluded_types",
    "min_confidence",
    "min_applicability",
    "max_tokens",
    "max_depth",
    "allow_stale",
    "include_blocking_unknowns",
    "allowed_domains",
    "allowed_technologies",
    "require_provenance",
];

const ROLES: [(&str, &str); 7] = [
    ("architect", include_str!("../contracts/architect.json")),
    (
        "backend-implementer",
        include_str!("../contracts/backend-implementer.json"),
    ),
    (
        "frontend-implementer",
        include_str!("../contracts/frontend-implementer.json"),
    ),
    (
        "product-analyst",
        include_str!("../contracts/product-analyst.json"),
    ),
    ("qa", include_str!("../contracts/qa.json")),
    (
        "research-agent",
        include_str!("../contracts/research-agent.json"),
    ),
    (
        "security-reviewer",
        include_str!("../contracts/security-reviewer.json"),
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct ContextContract {
    pub name: String,
    /// Types that get a place before the rest. This is a preference among optional
    /// knowledge; only the caller makes an item mandatory.
    pub required_types: Vec<String>,
    pub optional_types: Vec<String>,
    pub rules: FirewallRules,
    /// Whether optional items that are still uncertain may be selected.
    pub include_blocking_unknowns: bool,
    pub max_tokens: usize,
    /// Steps from the root an optional item may be.
    pub max_depth: usize,
}

impl ContextContract {
    /// Reads a contract. An unknown field is refused: ignoring a misspelt limit would
    /// widen the contract.
    pub fn from_json(record: &Value) -> Result<ContextContract, ControlError> {
        let fields = record
            .as_object()
            .ok_or_else(|| invalid("contract", "an object"))?;
        if let Some(unknown) = fields.keys().find(|k| !FIELDS.contains(&k.as_str())) {
            return Err(invalid(unknown, "absent: a contract has no such field"));
        }
        Ok(ContextContract {
            name: text(record, "name")?,
            required_types: texts(record, "required_types")?,
            optional_types: texts(record, "optional_types")?,
            rules: FirewallRules {
                excluded_types: texts(record, "excluded_types")?,
                min_confidence: threshold(record, "min_confidence", 0.55)?,
                min_applicability: threshold(record, "min_applicability", 0.5)?,
                allow_stale: flag(record, "allow_stale", false)?,
                allowed_domains: texts(record, "allowed_domains")?,
                allowed_technologies: texts(record, "allowed_technologies")?,
                require_provenance: flag(record, "require_provenance", true)?,
            },
            include_blocking_unknowns: flag(record, "include_blocking_unknowns", true)?,
            max_tokens: integer(record, "max_tokens", 12_000)?,
            max_depth: integer(record, "max_depth", 3)?,
        })
    }

    /// The contract shipped for a role; `None` when there is no such role.
    pub fn role(name: &str) -> Result<Option<ContextContract>, ControlError> {
        let Some((_, text)) = ROLES.iter().find(|(role, _)| *role == name) else {
            return Ok(None);
        };
        let record: Value =
            serde_json::from_str(text).map_err(|_| invalid("contract", "valid JSON"))?;
        ContextContract::from_json(&record).map(Some)
    }

    pub fn role_names() -> [&'static str; 7] {
        ROLES.map(|(name, _)| name)
    }

    /// The contract's token budget as bytes, a default for the caller's own budget.
    pub fn budget_bytes(&self) -> usize {
        self.max_tokens.saturating_mul(BYTES_PER_TOKEN)
    }
}

fn threshold(record: &Value, key: &str, default: f64) -> Result<Ratio, ControlError> {
    match record.get(key) {
        None => Ratio::new(default).ok_or_else(|| invalid(key, "a number between 0 and 1")),
        Some(_) => ratio(record, key),
    }
}

fn flag(record: &Value, key: &str, default: bool) -> Result<bool, ControlError> {
    match record.get(key) {
        None => Ok(default),
        Some(value) => value.as_bool().ok_or_else(|| invalid(key, "true or false")),
    }
}

fn integer(record: &Value, key: &str, default: usize) -> Result<usize, ControlError> {
    match record.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| invalid(key, "a non-negative integer")),
    }
}
