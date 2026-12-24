//! Executable constraints: structured rules a node carries in `payload.constraint`.

use crate::model::{EpistemicType, KnowledgeNode, NodeStatus};
use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::json::{object, py_isspace};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    Mandatory,
    Recommended,
    Informational,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Mandatory => "mandatory",
            Severity::Recommended => "recommended",
            Severity::Informational => "informational",
        }
    }

    pub fn parse(name: &str) -> Option<Severity> {
        [
            Severity::Mandatory,
            Severity::Recommended,
            Severity::Informational,
        ]
        .into_iter()
        .find(|s| s.as_str() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutableConstraint {
    pub id: String,
    pub scope: String,
    pub rule: String,
    pub severity: Severity,
    /// How the rule asks to be verified. It is a request, not a result.
    pub verification: String,
    pub statement: String,
    /// The source declares this rule mandatory and decided by its user. That may add an
    /// obligation in ADK. It never satisfies one: the decision is not authenticated.
    pub normative: bool,
    pub status: NodeStatus,
    pub epistemic_type: EpistemicType,
    pub source_ids: Vec<String>,
}

impl ExecutableConstraint {
    /// The row format of `executable-constraints.jsonl`, which the control plane reads.
    pub fn to_json(&self) -> Value {
        object([
            ("id", self.id.as_str().into()),
            ("scope", self.scope.as_str().into()),
            ("rule", self.rule.as_str().into()),
            ("severity", self.severity.as_str().into()),
            ("verification", self.verification.as_str().into()),
            ("statement", self.statement.as_str().into()),
            ("normative", self.normative.into()),
            ("status", self.status.as_str().into()),
            ("epistemic_type", self.epistemic_type.as_str().into()),
            ("source_ids", self.source_ids.clone().into()),
        ])
    }
}

/// Compiles the constraint a node carries; `None` when its rule is only prose.
pub fn compile(node: &KnowledgeNode) -> Result<Option<ExecutableConstraint>, ControlError> {
    let refuse = |message: &str| ControlError::new("INVALID_CONSTRAINT", message);
    require(
        matches!(node.kind.as_str(), "constraint" | "invariant"),
        "INVALID_CONSTRAINT",
        "Only constraint or invariant nodes can carry executable constraints",
    )?;
    let spec = match node.payload.get("constraint") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(spec)) => spec,
        Some(_) => return Err(refuse("Constraint specification must be an object")),
    };
    let scope = nonempty(spec, "scope")?;
    let rule = nonempty(spec, "rule")?;
    let verification = nonempty(spec, "verification")?;
    let severity = spec
        .get("severity")
        .and_then(Value::as_str)
        .and_then(Severity::parse)
        .ok_or_else(|| {
            refuse("Constraint severity must be mandatory, recommended, or informational")
        })?;
    Ok(Some(ExecutableConstraint {
        id: node.id.clone(),
        scope,
        rule,
        severity,
        verification,
        statement: node.statement.clone(),
        normative: severity == Severity::Mandatory
            && node.status == NodeStatus::Approved
            && node.epistemic_type == EpistemicType::UserDecision,
        status: node.status,
        epistemic_type: node.epistemic_type,
        source_ids: node.source_ids.clone(),
    }))
}

fn nonempty(spec: &Map<String, Value>, field: &str) -> Result<String, ControlError> {
    let text = spec.get(field).and_then(Value::as_str).unwrap_or_default();
    let text = text.trim_matches(py_isspace);
    require(
        !text.is_empty(),
        "INVALID_CONSTRAINT",
        &format!("Constraint {field} must be a nonempty string"),
    )?;
    Ok(text.to_owned())
}
