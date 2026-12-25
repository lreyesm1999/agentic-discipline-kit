//! What an agent is shown of one item.
//!
//! An optional item is shown at a level: each level adds fields to the one below, and no
//! text is ever cut. A mandatory item is always shown whole. The raw text of a source is
//! not a level, so no selection can include it: the caller asks for [`raw_sources`].

use crate::model::{KnowledgeNode, named};
use adk_assurance::json::sha256_hex;
use serde_json::{Map, Value};

named! {
    Level {
        /// That the item exists: id, type, title and authority.
        L0 = "L0",
        /// And what it says.
        L1 = "L1",
        /// And how far to trust it: status, kind of statement, confidence, source ids.
        L2 = "L2",
        /// And where it was found: locations of evidence and exact origin.
        L3 = "L3",
    }
}

named! {
    /// Content that is delivered whole or not at all. The caller marks it; nothing a
    /// node says about itself does.
    Mandatory {
        Contract = "contract",
        Invariant = "invariant",
        TestResult = "test_result",
        ExactError = "exact_error",
        SecurityFinding = "security_finding",
        Authorization = "authorization",
        Evidence = "evidence",
        Instruction = "instruction",
    }
}

/// An optional item at a level.
pub fn at_level(node: &KnowledgeNode, level: Level) -> Value {
    let depth = level as usize;
    let mut view = Map::new();
    let mut add = |key: &str, value: Value| {
        view.insert(key.to_owned(), value);
    };
    add("id", node.id.as_str().into());
    add("type", node.kind.as_str().into());
    add("title", node.title.as_str().into());
    add("authority", node.standing().authority.as_str().into());
    if depth >= 1 {
        add("statement", node.statement.as_str().into());
    }
    if depth >= 2 {
        add("status", node.status.as_str().into());
        add("epistemic_type", node.epistemic_type.as_str().into());
        add("confidence", node.confidence.get().into());
        add("source_ids", node.source_ids.clone().into());
    }
    if depth >= 3 {
        if node.is_sourced() {
            let found = |key: &str| node.payload.get(key).cloned();
            let nowhere = || Value::Object(Map::new());
            add(
                "locations",
                found("evidence_locations").unwrap_or_else(nowhere),
            );
            add("locator", found("locator").unwrap_or_else(|| "".into()));
        }
        if let Some(origin) = &node.origin {
            add("origin", origin.to_json());
        }
    }
    Value::Object(view)
}

/// A mandatory item: every field of the node, why it is mandatory, and the authority ADK
/// gives it.
pub fn whole(node: &KnowledgeNode, mandatory: Mandatory) -> Value {
    let mut view = node.to_json();
    view["mandatory"] = mandatory.as_str().into();
    view["authority"] = node.standing().authority.as_str().into();
    view
}

/// The archived text behind a source, or why there is none to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSource {
    pub id: String,
    /// The hash the source node declares.
    pub raw_hash: Option<String>,
    /// Absent when the source or its archive is missing, or the bytes do not match.
    pub content: Option<Vec<u8>>,
}

/// L4: the raw text of the sources of one item, on explicit request. `load` reads the
/// caller's archive by hash; bytes with another hash are not returned.
pub fn raw_sources(
    source_ids: &[String],
    nodes: &[KnowledgeNode],
    load: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Vec<RawSource> {
    let raw = |id: &String| {
        let source = nodes.iter().find(|n| n.id == *id && n.kind == "source");
        let raw_hash = source.and_then(|s| s.payload.get("raw_hash")?.as_str());
        RawSource {
            id: id.clone(),
            raw_hash: raw_hash.map(str::to_owned),
            content: raw_hash.and_then(|hash| load(hash).filter(|c| sha256_hex(c) == hash)),
        }
    };
    source_ids.iter().map(raw).collect()
}
