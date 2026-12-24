//! The knowledge model: what a node says, what kind of statement it is, where it applies
//! and where it came from. None of it says who may impose it; that is [`Standing`].

use adk_assurance::ControlError;
use adk_assurance::authority::Authority;
use adk_assurance::error::require;
use adk_assurance::json::{object as json_object, py_blank};
use serde_json::{Map, Value};

/// Payload `origin` of a statement an agent extracted from prose.
pub const EXTRACTED: &str = "discovery_extraction";

macro_rules! named {
    ($(#[$doc:meta])* $name:ident { $($(#[$note:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$note])* $variant),+
        }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text),+
                }
            }

            pub fn parse(name: &str) -> Option<$name> {
                Self::ALL.iter().copied().find(|v| v.as_str() == name)
            }
        }
    };
}

pub(crate) use named;

named! {
    /// How far a statement reaches.
    Tier {
        Global = "global",
        Domain = "domain",
        Project = "project",
        Task = "task",
    }
}

named! {
    /// What kind of statement a node makes, as its source declares it.
    EpistemicType {
        Fact = "fact",
        UserDecision = "user_decision",
        Inference = "inference",
        Assumption = "assumption",
        Recommendation = "recommendation",
        Observation = "observation",
    }
}

named! {
    /// Life cycle in the source graph. `Verified` is the source's word, not ADK evidence.
    NodeStatus {
        Discovered = "discovered",
        Understood = "understood",
        Validated = "validated",
        Approved = "approved",
        Implemented = "implemented",
        Verified = "verified",
        Contradicted = "contradicted",
        Ambiguous = "ambiguous",
        Unsupported = "unsupported",
        Stale = "stale",
        NeedsRevalidation = "needs_revalidation",
        Blocked = "blocked",
    }
}

impl NodeStatus {
    /// The source no longer stands by the node. The firewall and the contradiction
    /// detector share this test, so what one admits the other does not overlook.
    pub fn is_stale(self) -> bool {
        matches!(self, NodeStatus::Stale | NodeStatus::NeedsRevalidation)
    }
}

named! {
    Freshness {
        High = "high",
        Medium = "medium",
        Low = "low",
        Stale = "stale",
    }
}

/// A number in `0..=1`. NaN cannot be one, so a threshold test never passes by accident.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Ratio(f64);

impl Ratio {
    pub fn new(value: f64) -> Option<Ratio> {
        (0.0..=1.0).contains(&value).then_some(Ratio(value))
    }

    pub fn get(self) -> f64 {
        self.0
    }
}

/// The exact source of an imported node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    pub repo: String,
    pub commit: String,
    pub node_id: String,
    pub content_hash: String,
}

impl Origin {
    fn from_json(value: &Value) -> Result<Origin, ControlError> {
        let hex = |text: &str, lengths: &[usize]| {
            lengths.contains(&text.len())
                && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        let origin = Origin {
            repo: text(value, "repo")?,
            commit: text(value, "commit")?,
            node_id: text(value, "node_id")?,
            content_hash: text(value, "content_hash")?,
        };
        require(
            !py_blank(&origin.repo)
                && !py_blank(&origin.node_id)
                && hex(&origin.commit, &[40, 64])
                && hex(&origin.content_hash, &[64]),
            "INVALID_KNOWLEDGE",
            "origin needs a repo, a full commit, a node id and a SHA-256 content hash",
        )?;
        Ok(origin)
    }
}

impl Origin {
    pub fn to_json(&self) -> Value {
        json_object([
            ("repo", self.repo.as_str().into()),
            ("commit", self.commit.as_str().into()),
            ("node_id", self.node_id.as_str().into()),
            ("content_hash", self.content_hash.as_str().into()),
        ])
    }
}

/// What ADK lets a knowledge node claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub authority: Authority,
    /// One of `adk_assurance::authority::OBSERVATIONS`.
    pub observation: &'static str,
}

#[derive(Debug, Clone, PartialEq)]
pub struct KnowledgeNode {
    pub id: String,
    /// The node type (`type` in JSON): requirement, constraint, evidence...
    pub kind: String,
    pub title: String,
    pub statement: String,
    pub domain: String,
    pub tier: Tier,
    pub scope_id: Option<String>,
    pub status: NodeStatus,
    pub epistemic_type: EpistemicType,
    pub confidence: Ratio,
    pub applicability: Ratio,
    pub freshness: Freshness,
    /// 0 to 100, as the source declares it. It only orders optional knowledge.
    pub priority: u8,
    pub source_ids: Vec<String>,
    pub superseded_by: Option<String>,
    pub payload: Map<String, Value>,
    pub origin: Option<Origin>,
}

impl KnowledgeNode {
    /// Reads a node record. The fields that decide admission are required and closed: an
    /// absent or unknown value is refused, not defaulted. Keys this crate does not use
    /// are ignored, so a record cannot declare its own authority.
    pub fn from_json(record: &Value) -> Result<KnowledgeNode, ControlError> {
        let node = KnowledgeNode {
            id: text(record, "id")?,
            kind: text(record, "type")?,
            title: text(record, "title")?,
            statement: text(record, "statement")?,
            domain: text(record, "domain")?,
            tier: match record.get("tier") {
                None => Tier::Project,
                Some(_) => known(record, "tier", Tier::parse)?,
            },
            scope_id: optional_text(record, "scope_id")?,
            status: known(record, "status", NodeStatus::parse)?,
            epistemic_type: known(record, "epistemic_type", EpistemicType::parse)?,
            confidence: ratio(record, "confidence")?,
            applicability: ratio(record, "applicability")?,
            freshness: known(record, "freshness", Freshness::parse)?,
            priority: match record.get("priority") {
                None => 50,
                Some(value) => value
                    .as_u64()
                    .and_then(|p| u8::try_from(p).ok())
                    .filter(|p| *p <= 100)
                    .ok_or_else(|| invalid("priority", "an integer from 0 to 100"))?,
            },
            source_ids: texts(record, "source_ids")?,
            superseded_by: optional_text(record, "superseded_by")?,
            payload: object(record, "payload")?,
            origin: record.get("origin").map(Origin::from_json).transpose()?,
        };
        require(
            !node.id.is_empty() && !node.kind.is_empty(),
            "INVALID_KNOWLEDGE",
            "id and type must not be empty",
        )?;
        require(
            node.tier != Tier::Task || node.scope_id.as_ref().is_some_and(|s| !s.is_empty()),
            "INVALID_KNOWLEDGE",
            "task knowledge must name its scope_id",
        )?;
        Ok(node)
    }

    /// Whether the type reports what a source says, so it must name one.
    pub fn is_sourced(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "evidence" | "research_finding" | "feedback_signal"
        )
    }

    /// The whole node, as [`KnowledgeNode::from_json`] reads it.
    pub fn to_json(&self) -> Value {
        let mut record = json_object([
            ("id", self.id.as_str().into()),
            ("type", self.kind.as_str().into()),
            ("title", self.title.as_str().into()),
            ("statement", self.statement.as_str().into()),
            ("domain", self.domain.as_str().into()),
            ("tier", self.tier.as_str().into()),
            ("scope_id", self.scope_id.clone().into()),
            ("status", self.status.as_str().into()),
            ("epistemic_type", self.epistemic_type.as_str().into()),
            ("confidence", self.confidence.get().into()),
            ("applicability", self.applicability.get().into()),
            ("freshness", self.freshness.as_str().into()),
            ("priority", self.priority.into()),
            ("source_ids", self.source_ids.clone().into()),
            ("superseded_by", self.superseded_by.clone().into()),
            ("payload", self.payload.clone().into()),
        ]);
        if let Some(origin) = &self.origin {
            record["origin"] = origin.to_json();
        }
        record
    }

    /// The authority a node enters ADK with.
    ///
    /// The source does not authenticate who decided or verified something, so nothing it
    /// says goes above `documentation`: only the owner raises a claim, inside ADK. Agent
    /// inferences stay inferences whatever status, confidence or sources they carry, and
    /// so does a statement an agent extracted, whatever type it was given.
    pub fn standing(&self) -> Standing {
        let extracted = self.payload.get("origin").and_then(Value::as_str) == Some(EXTRACTED);
        match self.epistemic_type {
            EpistemicType::Fact | EpistemicType::UserDecision | EpistemicType::Observation
                if !extracted =>
            {
                Standing {
                    authority: Authority::Documentation,
                    observation: "DECLARED",
                }
            }
            _ => Standing {
                authority: Authority::Inference,
                observation: "INFERRED",
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KnowledgeEdge {
    pub source: String,
    pub target: String,
    pub relation: String,
    pub payload: Map<String, Value>,
}

impl KnowledgeEdge {
    pub fn from_json(record: &Value) -> Result<KnowledgeEdge, ControlError> {
        Ok(KnowledgeEdge {
            source: text(record, "source")?,
            target: text(record, "target")?,
            relation: text(record, "relation")?,
            payload: object(record, "payload")?,
        })
    }
}

pub(crate) fn invalid(key: &str, expected: &str) -> ControlError {
    ControlError::new("INVALID_KNOWLEDGE", format!("{key} must be {expected}"))
}

pub(crate) fn text(record: &Value, key: &str) -> Result<String, ControlError> {
    let value = record.get(key).and_then(Value::as_str);
    value.map(str::to_owned).ok_or_else(|| invalid(key, "text"))
}

fn optional_text(record: &Value, key: &str) -> Result<Option<String>, ControlError> {
    match record.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(_) => text(record, key).map(Some),
    }
}

pub(crate) fn texts(record: &Value, key: &str) -> Result<Vec<String>, ControlError> {
    let Some(value) = record.get(key) else {
        return Ok(Vec::new());
    };
    value
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .map(|i| i.as_str().map(str::to_owned))
                .collect()
        })
        .ok_or_else(|| invalid(key, "a list of text"))
}

fn object(record: &Value, key: &str) -> Result<Map<String, Value>, ControlError> {
    match record.get(key) {
        None => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map.clone()),
        Some(_) => Err(invalid(key, "an object")),
    }
}

pub(crate) fn ratio(record: &Value, key: &str) -> Result<Ratio, ControlError> {
    let value = record.get(key).and_then(Value::as_f64);
    value
        .and_then(Ratio::new)
        .ok_or_else(|| invalid(key, "a number between 0 and 1"))
}

fn known<T>(record: &Value, key: &str, parse: fn(&str) -> Option<T>) -> Result<T, ControlError> {
    let value = record.get(key).and_then(Value::as_str);
    value
        .and_then(parse)
        .ok_or_else(|| invalid(key, "a known value"))
}
