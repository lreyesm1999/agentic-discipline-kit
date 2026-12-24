//! Context firewall: which knowledge may enter an agent's context, and why not.

use crate::model::{EXTRACTED, EpistemicType, Freshness, KnowledgeNode, NodeStatus, Ratio};
use adk_assurance::json::{py_float_repr, truthy};
use serde_json::Value;
use std::fmt;

/// The admission rules of a context contract. Budgets and roles are not decided here.
#[derive(Debug, Clone, PartialEq)]
pub struct FirewallRules {
    pub excluded_types: Vec<String>,
    pub min_confidence: Ratio,
    pub min_applicability: Ratio,
    pub allow_stale: bool,
    /// Empty means any domain.
    pub allowed_domains: Vec<String>,
    /// Empty means any technology.
    pub allowed_technologies: Vec<String>,
    pub require_provenance: bool,
}

/// Why a node stays out. There is no exclusion without one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExclusionReason {
    ExcludedType,
    Status(NodeStatus),
    UnapprovedExtraction,
    Superseded,
    Stale,
    LowApplicability,
    DomainMismatch,
    TechnologyMismatch,
    MissingProvenance,
    LowConfidence(Ratio),
}

impl fmt::Display for ExclusionReason {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            ExclusionReason::ExcludedType => "excluded node type",
            ExclusionReason::Status(status) => {
                return write!(formatter, "status={}", status.as_str());
            }
            ExclusionReason::UnapprovedExtraction => "unapproved_discovery_candidate",
            ExclusionReason::Superseded => "superseded",
            ExclusionReason::Stale => "stale knowledge",
            ExclusionReason::LowApplicability => "low_applicability",
            ExclusionReason::DomainMismatch => "domain_mismatch",
            ExclusionReason::TechnologyMismatch => "technology_mismatch",
            ExclusionReason::MissingProvenance => "missing_provenance",
            ExclusionReason::LowConfidence(minimum) => {
                return write!(formatter, "confidence<{}", py_float_repr(minimum.get()));
            }
        };
        formatter.write_str(text)
    }
}

/// The first rule that keeps `node` out, or `None` when it is admitted.
pub fn exclusion(node: &KnowledgeNode, rules: &FirewallRules) -> Option<ExclusionReason> {
    if rules.excluded_types.contains(&node.kind) {
        return Some(ExclusionReason::ExcludedType);
    }
    if matches!(
        node.status,
        NodeStatus::Contradicted | NodeStatus::Unsupported
    ) {
        return Some(ExclusionReason::Status(node.status));
    }
    let extracted = node.payload.get("origin").and_then(Value::as_str) == Some(EXTRACTED);
    if extracted && node.status != NodeStatus::Approved {
        return Some(ExclusionReason::UnapprovedExtraction);
    }
    if node.superseded_by.as_ref().is_some_and(|s| !s.is_empty()) {
        return Some(ExclusionReason::Superseded);
    }
    if node.freshness == Freshness::Stale && !rules.allow_stale {
        return Some(ExclusionReason::Stale);
    }
    if node.status.is_stale() && !rules.allow_stale {
        return Some(ExclusionReason::Status(node.status));
    }
    if node.applicability < rules.min_applicability {
        return Some(ExclusionReason::LowApplicability);
    }
    if !rules.allowed_domains.is_empty() && !rules.allowed_domains.contains(&node.domain) {
        return Some(ExclusionReason::DomainMismatch);
    }
    if let Some(technology) = node.payload.get("technology").filter(|t| truthy(t)) {
        let allowed = &rules.allowed_technologies;
        if !allowed.is_empty() && !allowed.iter().any(|a| technology == a.as_str()) {
            return Some(ExclusionReason::TechnologyMismatch);
        }
    }
    let sourced = matches!(
        node.kind.as_str(),
        "evidence" | "research_finding" | "feedback_signal"
    );
    if rules.require_provenance && sourced && node.source_ids.is_empty() {
        return Some(ExclusionReason::MissingProvenance);
    }
    let declared = matches!(
        node.epistemic_type,
        EpistemicType::UserDecision | EpistemicType::Fact
    );
    if node.confidence < rules.min_confidence && !declared {
        return Some(ExclusionReason::LowConfidence(rules.min_confidence));
    }
    None
}

/// Every node of a batch, either admitted or excluded with its reason.
#[derive(Debug, Clone, PartialEq)]
pub struct Screening<'a> {
    pub admitted: Vec<&'a KnowledgeNode>,
    pub excluded: Vec<(&'a KnowledgeNode, ExclusionReason)>,
}

/// Screens a batch. Both lists are ordered by id, whatever the input order.
pub fn screen<'a>(nodes: &'a [KnowledgeNode], rules: &FirewallRules) -> Screening<'a> {
    let mut ordered: Vec<&KnowledgeNode> = nodes.iter().collect();
    ordered.sort_by(|a, b| a.id.cmp(&b.id));
    let mut screening = Screening {
        admitted: Vec::new(),
        excluded: Vec::new(),
    };
    for node in ordered {
        match exclusion(node, rules) {
            None => screening.admitted.push(node),
            Some(reason) => screening.excluded.push((node, reason)),
        }
    }
    screening
}
