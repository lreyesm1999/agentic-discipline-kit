//! Deterministic contradictions between knowledge nodes. Nothing here asks a model.
//!
//! Every contradiction found stays open. Settling one is the owner's operation in the
//! control plane, so a decision recorded in the knowledge itself is only reported.

use crate::graph::Neighbours;
use crate::model::{KnowledgeEdge, KnowledgeNode, NodeStatus};
use crate::window::Window;
use adk_assurance::ControlError;
use adk_assurance::json::{object, py_eq, py_isspace, py_str, sha256_hex};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// How far from a conflict a task or acceptance test still counts as affected.
const AFFECTED_DEPTH: usize = 3;

/// The `payload.origin` of a `contradicts` relation a model proposed and nobody confirmed.
pub const MODEL_REVIEW: &str = "semantic_conflict_review";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConflictKind {
    /// Two values for one topic.
    Value,
    /// The same, between statements with a validity window.
    Temporal,
    /// The same subject, predicate and object, affirmed and denied.
    Logical,
    /// An explicit `contradicts` edge.
    Source,
}

impl ConflictKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ConflictKind::Value => "value",
            ConflictKind::Temporal => "temporal",
            ConflictKind::Logical => "logical",
            ConflictKind::Source => "source",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contradiction {
    pub topic: String,
    /// The two nodes, in id order.
    pub node_ids: [String; 2],
    /// The two values, in text order; empty unless the conflict is about a value.
    pub values: Vec<String>,
    pub kind: ConflictKind,
    /// Tasks and acceptance tests near either node, in id order.
    pub affected: Vec<String>,
}

impl Contradiction {
    pub fn id(&self) -> String {
        let text = format!("{}:{}", self.kind.as_str(), self.node_ids.join("|"));
        let digest = sha256_hex(text.as_bytes());
        format!("CONFLICT-{}", digest[..12].to_uppercase())
    }

    /// The id the source gives to a decision about this conflict.
    pub fn decision_id(&self) -> String {
        format!("ADR-{}", self.id())
    }

    pub fn to_json(&self) -> Value {
        object([
            ("id", self.id().into()),
            ("topic", self.topic.as_str().into()),
            ("node_ids", self.node_ids.to_vec().into()),
            ("values", self.values.clone().into()),
            ("kind", self.kind.as_str().into()),
            ("status", "unresolved".into()),
            ("affected", self.affected.clone().into()),
        ])
    }
}

/// Something the caller must know because the conflicts alone do not show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NoticeKind {
    /// The node's validity window is unreadable or reversed, so its conflicts are not
    /// reliable. A reversed window overlaps nothing.
    MalformedWindow,
    /// A `contradicts` edge proposed by a model; not evaluated here.
    ModelReviewNotEvaluated,
    /// The knowledge says this conflict is settled. The conflict stays open.
    ResolutionNotAccepted,
    /// The node's status is stale or needs revalidation, so it was not compared with the
    /// nodes that share its topic, claim or explicit edge. A conflict may be hidden.
    StaleNotCompared,
}

impl NoticeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NoticeKind::MalformedWindow => "malformed_window",
            NoticeKind::ModelReviewNotEvaluated => "model_review_not_evaluated",
            NoticeKind::ResolutionNotAccepted => "resolution_not_accepted",
            NoticeKind::StaleNotCompared => "stale_not_compared",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Notice {
    pub kind: NoticeKind,
    /// Ids of the nodes concerned.
    pub node_ids: Vec<String>,
}

impl Notice {
    pub fn to_json(&self) -> Value {
        object([
            ("notice", self.kind.as_str().into()),
            ("node_ids", self.node_ids.clone().into()),
        ])
    }
}

/// Both lists are sorted and do not depend on the input order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub conflicts: Vec<Contradiction>,
    pub notices: Vec<Notice>,
}

/// Finds the contradictions among `nodes`. A pair is reported once: a conflict of values
/// wins over a logical one, and that over an explicit edge.
pub fn detect(nodes: &[KnowledgeNode], edges: &[KnowledgeEdge]) -> Result<Detection, ControlError> {
    let mut all: BTreeMap<&str, &KnowledgeNode> = BTreeMap::new();
    for node in nodes {
        if all.insert(&node.id, node).is_some() {
            let message = format!("Two nodes share the id {}", node.id);
            return Err(ControlError::new("DUPLICATE_NODE", message));
        }
    }
    // Unsupported knowledge never enters a context. Stale knowledge can, so it is grouped
    // with the rest and reported, but not compared.
    let supported: BTreeMap<&str, &KnowledgeNode> = all
        .iter()
        .filter(|(_, node)| node.status != NodeStatus::Unsupported)
        .map(|(id, node)| (*id, *node))
        .collect();
    let mut notices = BTreeSet::new();
    let mut found = Findings {
        nodes: &all,
        neighbours: Neighbours::new(|id| all.contains_key(id), edges),
        pairs: BTreeMap::new(),
    };

    let mut by_topic: BTreeMap<(&str, String), Vec<&KnowledgeNode>> = BTreeMap::new();
    let mut by_claim: BTreeMap<(&str, [String; 3]), Vec<&KnowledgeNode>> = BTreeMap::new();
    for node in supported.values() {
        if !node.status.is_stale() && Window::of(&node.payload).malformed {
            notices.insert(notice(NoticeKind::MalformedWindow, [&node.id]));
        }
        let field = |key: &str| node.payload.get(key);
        let topic = field("topic").map(py_str).unwrap_or_default();
        let topic = topic.trim_matches(py_isspace);
        if !topic.is_empty() && field("value").is_some_and(|v| !v.is_null()) {
            by_topic
                .entry((&node.domain, topic.to_owned()))
                .or_default()
                .push(node);
        }
        if let (Some(subject), Some(predicate), Some(object), Some(_)) = (
            field("subject"),
            field("predicate"),
            field("object"),
            field("polarity"),
        ) {
            by_claim
                .entry((&node.domain, [subject, predicate, object].map(py_str)))
                .or_default()
                .push(node);
        }
    }

    for ((_, topic), group) in &by_topic {
        for (left, right) in overlapping(&compared(group, &mut notices)) {
            let (a, b) = (&left.payload["value"], &right.payload["value"]);
            if !py_eq(a, b) {
                let mut keys = left.payload.keys().chain(right.payload.keys());
                let kind = if keys.any(|k| k.contains("effective_")) {
                    ConflictKind::Temporal
                } else {
                    ConflictKind::Value
                };
                let mut values = vec![py_str(a), py_str(b)];
                values.sort();
                found.record(left, right, topic, kind, values);
            }
        }
    }
    for ((_, [subject, predicate, _]), group) in &by_claim {
        for (left, right) in overlapping(&compared(group, &mut notices)) {
            if !py_eq(&left.payload["polarity"], &right.payload["polarity"]) {
                let topic = format!("{subject}:{predicate}");
                found.record(left, right, &topic, ConflictKind::Logical, Vec::new());
            }
        }
    }
    for edge in edges.iter().filter(|e| e.relation == "contradicts") {
        let ends = (
            supported.get(edge.source.as_str()),
            supported.get(edge.target.as_str()),
        );
        let (Some(left), Some(right)) = ends else {
            continue;
        };
        let origin = edge.payload.get("origin").and_then(Value::as_str);
        if origin == Some(MODEL_REVIEW) {
            let kind = NoticeKind::ModelReviewNotEvaluated;
            notices.insert(notice(kind, [&left.id, &right.id]));
        } else if compared(&[*left, *right], &mut notices).len() == 2 {
            found.record(left, right, "explicit", ConflictKind::Source, Vec::new());
        }
    }

    let conflicts: Vec<Contradiction> = found.pairs.into_values().collect();
    for conflict in &conflicts {
        let settled = conflict.decision_id();
        let decision = supported.get(settled.as_str());
        if decision.is_some_and(|d| !d.status.is_stale()) {
            notices.insert(notice(NoticeKind::ResolutionNotAccepted, [&settled]));
        }
    }
    Ok(Detection {
        conflicts,
        notices: notices.into_iter().collect(),
    })
}

fn notice<const N: usize>(kind: NoticeKind, node_ids: [&String; N]) -> Notice {
    let mut node_ids: Vec<String> = node_ids.into_iter().cloned().collect();
    node_ids.sort();
    Notice { kind, node_ids }
}

/// The nodes of a group that are not stale. Each stale one that had something to be
/// compared with leaves a notice.
fn compared<'a>(
    group: &[&'a KnowledgeNode],
    notices: &mut BTreeSet<Notice>,
) -> Vec<&'a KnowledgeNode> {
    let (stale, current): (Vec<&KnowledgeNode>, Vec<&KnowledgeNode>) =
        group.iter().partition(|n| n.status.is_stale());
    if group.len() > 1 {
        let kind = NoticeKind::StaleNotCompared;
        notices.extend(stale.iter().map(|n| notice(kind, [&n.id])));
    }
    current
}

/// Every pair of a group whose validity windows share an instant.
fn overlapping<'a>(group: &[&'a KnowledgeNode]) -> Vec<(&'a KnowledgeNode, &'a KnowledgeNode)> {
    let windows: Vec<Window> = group.iter().map(|n| Window::of(&n.payload)).collect();
    let mut pairs = Vec::new();
    for (i, left) in group.iter().enumerate() {
        for (j, right) in group.iter().enumerate().take(i) {
            if windows[i].overlaps(&windows[j]) {
                pairs.push((*right, *left));
            }
        }
    }
    pairs
}

struct Findings<'a> {
    nodes: &'a BTreeMap<&'a str, &'a KnowledgeNode>,
    neighbours: Neighbours<'a>,
    pairs: BTreeMap<[String; 2], Contradiction>,
}

impl Findings<'_> {
    fn record(
        &mut self,
        left: &KnowledgeNode,
        right: &KnowledgeNode,
        topic: &str,
        kind: ConflictKind,
        values: Vec<String>,
    ) {
        let mut node_ids = [left.id.clone(), right.id.clone()];
        node_ids.sort();
        if self.pairs.contains_key(&node_ids) {
            return;
        }
        let [a, b] = &node_ids;
        // Ids come out in order.
        let near = self.neighbours.within(&[a, b], AFFECTED_DEPTH);
        let affected = near
            .into_keys()
            .filter(|id| matches!(self.nodes[id].kind.as_str(), "task" | "acceptance_test"))
            .map(str::to_owned)
            .collect();
        let conflict = Contradiction {
            topic: topic.to_owned(),
            values,
            kind,
            affected,
            node_ids: node_ids.clone(),
        };
        self.pairs.insert(node_ids, conflict);
    }
}
