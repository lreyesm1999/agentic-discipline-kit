//! Authority: the documented precedence of `AGENTS.md`, the runtime ranks
//! (`contracts.AUTHORITIES`) and the claim disposition of `Knowledge.claim`.

use crate::error::{ControlError, require};
use crate::json::{encode, py_blank, py_eq, py_str};
use crate::secrets::safe_data;
use serde_json::{Map, Value};

/// `AGENTS.md` "Authority order", highest first. Documented, not enforced by v2 code.
pub const DOCUMENTED_AUTHORITY: [&str; 8] = [
    "Explicit human-approved business intent",
    "Protected specification",
    "Acceptance contract",
    "Architecture policy",
    "Security policy",
    "Quality policy",
    "Repository conventions",
    "Implementation convenience",
];

/// A lower level may not silently override a higher one; the same level is no override.
/// `None` when either name is not a documented level.
pub fn may_override(challenger: &str, incumbent: &str) -> Option<bool> {
    let position = |name: &str| DOCUMENTED_AUTHORITY.iter().position(|level| *level == name);
    Some(position(challenger)? < position(incumbent)?)
}

/// The runtime authority classes of claims and entities, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Authority {
    Inference,
    Historical,
    Documentation,
    Code,
    Verified,
    Contract,
    Human,
}

impl Authority {
    pub const ALL: [Authority; 7] = [
        Authority::Inference,
        Authority::Historical,
        Authority::Documentation,
        Authority::Code,
        Authority::Verified,
        Authority::Contract,
        Authority::Human,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Authority::Inference => "inference",
            Authority::Historical => "historical",
            Authority::Documentation => "documentation",
            Authority::Code => "code",
            Authority::Verified => "verified",
            Authority::Contract => "contract",
            Authority::Human => "human",
        }
    }

    pub fn parse(name: &str) -> Option<Authority> {
        Self::ALL.into_iter().find(|a| a.as_str() == name)
    }

    /// `AUTHORITIES[name]`.
    pub fn rank(self) -> u8 {
        self as u8
    }
}

pub const OBSERVATIONS: [&str; 6] = [
    "INFERRED",
    "DECLARED",
    "OBSERVED",
    "VERIFIED",
    "UNKNOWN",
    "CONFLICTING",
];
pub const LIFECYCLES: [&str; 6] = [
    "ACTIVE",
    "DEPRECATED",
    "SUPERSEDED",
    "RETIRED",
    "HISTORICAL",
    "INVALID",
];

/// Claim dispositions. STALE is only ever written by `invalidate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Disposition {
    Canonical,
    Candidate,
    Conflicting,
    Rejected,
    Superseded,
    Stale,
}

impl Disposition {
    pub fn as_str(self) -> &'static str {
        match self {
            Disposition::Canonical => "CANONICAL",
            Disposition::Candidate => "CANDIDATE",
            Disposition::Conflicting => "CONFLICTING",
            Disposition::Rejected => "REJECTED",
            Disposition::Superseded => "SUPERSEDED",
            Disposition::Stale => "STALE",
        }
    }

    /// Dispositions a new claim can still conflict with.
    pub fn is_open(self) -> bool {
        matches!(
            self,
            Disposition::Canonical | Disposition::Candidate | Disposition::Conflicting
        )
    }
}

/// A claim already stored, as `store.list("claim")` returns it (ordered by id).
#[derive(Debug, Clone, PartialEq)]
pub struct StoredClaim {
    pub id: String,
    pub subject: Value,
    pub predicate: Value,
    pub value: Value,
    pub authority: Authority,
    pub disposition: Disposition,
}

/// What `Knowledge.claim` decides for a new claim and does to the older ones.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaimDecision {
    pub authority: Authority,
    pub disposition: Disposition,
    /// Ids of the open claims with a different value, in store order.
    pub conflicts: Vec<String>,
    /// Older claims whose disposition changes, in store order. Each also gains the new
    /// claim's id in its `conflicts` (v2 rebuilds that list through a `set`, so its order
    /// is not part of the contract).
    pub updates: Vec<(String, Disposition)>,
}

/// How the id of a proof obligation starts. It follows from the task, so anybody can compute it
/// beforehand.
pub const OBLIGATION_PREFIX: &str = "PO-";

const CLAIM_FIELDS: [&str; 7] = [
    "subject",
    "predicate",
    "value",
    "source_ref",
    "authority",
    "confidence",
    "observation",
];

/// `contracts.entity_contract` for a claim, which v2 checks as the entity
/// `{**data, "graph": "requirement", "type": "claim", "name": str(data["predicate"])}`.
fn claim_entity_contract(data: &Map<String, Value>) -> Result<Authority, ControlError> {
    let name = py_str(&data["predicate"]);
    require(
        !py_blank(&name),
        "INVALID_ENTITY",
        "name must be nonempty text",
    )?;
    require(
        data["source_ref"].as_str().is_some_and(|s| !py_blank(s)),
        "INVALID_ENTITY",
        "source_ref must be nonempty text",
    )?;
    let authority = data["authority"].as_str().and_then(Authority::parse);
    require(
        authority.is_some(),
        "INVALID_AUTHORITY",
        "Unknown authority class",
    )?;
    let confidence = &data["confidence"];
    require(
        confidence
            .as_f64()
            .is_some_and(|c| c.is_finite() && (0.0..=1.0).contains(&c)),
        "INVALID_CONFIDENCE",
        "Confidence must be 0..1",
    )?;
    require(
        data["observation"]
            .as_str()
            .is_some_and(|o| OBSERVATIONS.contains(&o)),
        "INVALID_OBSERVATION",
        "Unknown evidence class",
    )?;
    let lifecycle = data.get("lifecycle").map_or(Some("ACTIVE"), Value::as_str);
    require(
        lifecycle.is_some_and(|l| LIFECYCLES.contains(&l)),
        "INVALID_LIFECYCLE",
        "Unknown lifecycle",
    )?;
    let mut entity = data.clone();
    entity.insert("graph".into(), Value::from("requirement"));
    entity.insert("type".into(), Value::from("claim"));
    entity.insert("name".into(), Value::from(name));
    safe_data(&Value::Object(entity))?;
    Ok(authority.unwrap_or(Authority::Inference))
}

/// The caller's test of a claim's `evidence_refs` (it reads the store and artefacts).
pub type EvidenceCheck<'a> = dyn Fn(&Map<String, Value>) -> Result<(), ControlError> + 'a;

/// `Knowledge.claim` as a pure decision.
///
/// * `subject_lifecycle` is the lifecycle of the entity `data["subject"]` names, or
///   `None` when the store has no such entity (v2 refuses with NOT_FOUND).
/// * `existing` is every stored claim, in store order.
/// * `evidence_check` stands for the per-reference evidence test v2 performs when
///   `evidence_refs` is non-empty (it reads the store and the artefacts, so it stays
///   with the caller).
pub fn decide_claim(
    data: &Map<String, Value>,
    subject_lifecycle: Option<&str>,
    existing: &[StoredClaim],
    evidence_check: &EvidenceCheck<'_>,
) -> Result<ClaimDecision, ControlError> {
    require(
        CLAIM_FIELDS.iter().all(|f| data.contains_key(*f)),
        "INVALID_CLAIM",
        "Claim lacks provenance or statement",
    )?;
    let id = data.get("id").and_then(Value::as_str);
    require(
        !id.is_some_and(|id| id.starts_with(OBLIGATION_PREFIX)),
        "RESERVED_ID",
        "Only a proof obligation has an id that starts with PO-",
    )?;
    require(subject_lifecycle.is_some(), "NOT_FOUND", "Record not found")?;
    let authority = claim_entity_contract(data)?;
    let no_refs = Value::Array(Vec::new());
    let refs = data.get("evidence_refs").unwrap_or(&no_refs).as_array();
    require(
        refs.is_some_and(|refs| refs.iter().all(Value::is_string)),
        "INVALID_CLAIM",
        "evidence_refs must be a list of evidence ids",
    )?;
    let has_refs = refs.is_some_and(|refs| !refs.is_empty());
    let verified = data["observation"] == "VERIFIED";
    require(
        !verified || has_refs,
        "UNPROVEN_CLAIM",
        "Verified claims require evidence references",
    )?;
    if has_refs {
        evidence_check(data)?;
    }
    let value = encode(&data["value"]);
    let conflicts: Vec<&StoredClaim> = existing
        .iter()
        .filter(|c| {
            py_eq(&c.subject, &data["subject"])
                && py_eq(&c.predicate, &data["predicate"])
                && c.disposition.is_open()
                && encode(&c.value) != value
        })
        .collect();
    let eligible = verified || matches!(authority, Authority::Human | Authority::Contract);
    let higher = conflicts.iter().any(|c| c.authority >= authority);
    let canonical = eligible && !higher && subject_lifecycle == Some("ACTIVE");
    let disposition = if canonical {
        Disposition::Canonical
    } else if conflicts
        .iter()
        .any(|c| c.disposition == Disposition::Canonical && c.authority > authority)
    {
        Disposition::Rejected
    } else if !conflicts.is_empty() {
        Disposition::Conflicting
    } else {
        Disposition::Candidate
    };
    let demoted = if canonical {
        Disposition::Superseded
    } else {
        Disposition::Conflicting
    };
    Ok(ClaimDecision {
        authority,
        disposition,
        conflicts: conflicts.iter().map(|c| c.id.clone()).collect(),
        updates: conflicts
            .iter()
            .filter(|c| c.authority <= authority)
            .map(|c| (c.id.clone(), demoted))
            .collect(),
    })
}

/// Applies a decision to the stored claims, as the v2 transaction does.
pub fn apply_claim(
    existing: &mut Vec<StoredClaim>,
    id: String,
    data: &Map<String, Value>,
    decision: &ClaimDecision,
) {
    for (updated, disposition) in &decision.updates {
        if let Some(claim) = existing.iter_mut().find(|c| &c.id == updated) {
            claim.disposition = *disposition;
        }
    }
    existing.push(StoredClaim {
        id,
        subject: data["subject"].clone(),
        predicate: data["predicate"].clone(),
        value: data["value"].clone(),
        authority: decision.authority,
        disposition: decision.disposition,
    });
}
