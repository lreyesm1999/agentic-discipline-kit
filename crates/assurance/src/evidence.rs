//! Evidence freshness and the completion predicates.
//!
//! Ported from `verification.fresh`, `completion_proof`, `complete` and from the parts
//! of `assurance.resolver` that decide whether evidence closes an obligation
//! (`artifact_intact`, `outcome_matches`, `run_consistent`, `matches`, `current_for`,
//! `resolve`, `debt`). Reading the store, fingerprinting files and compiling
//! obligations stay with the caller; what they produce is passed in.

use crate::error::{ControlError, require};
use crate::json::{digest, py_eq, py_number_cmp, sha256_hex};
use crate::transitions::TaskState;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// What is found at `.agentic/control/evidence/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Artifact {
    /// A regular file, not a link, in a directory that is not a link.
    Present(Vec<u8>),
    Missing,
    /// The file or its directory is a symbolic link: never trusted.
    Linked,
}

/// An evidence row as the store holds it (only the fields the predicates read).
#[derive(Debug, Clone, PartialEq)]
pub struct Evidence {
    pub id: String,
    /// `digest(verifier spec)`.
    pub verifier: String,
    pub result: String,
    pub stale: bool,
    /// `run_consistent` as recorded; `None` for rows written before it existed.
    pub run_consistent: Option<bool>,
    pub binding: Value,
    pub artifact_hash: String,
    pub exit_code: Value,
    pub finished_at: Value,
    pub acceptance: Vec<i64>,
    pub obligation_ids: Vec<String>,
    pub obligation_bindings: Option<Map<String, Value>>,
    pub evidence_class: Option<String>,
}

/// `resolver.artifact_intact`.
pub fn artifact_intact(evidence: &Evidence, artifact: &Artifact) -> bool {
    matches!(artifact, Artifact::Present(bytes) if sha256_hex(bytes) == evidence.artifact_hash)
}

/// `verification.fresh`: same binding (Python `==`) and an intact artefact.
pub fn fresh(evidence: &Evidence, current: &Value, artifact: &Artifact) -> bool {
    py_eq(&evidence.binding, current) && artifact_intact(evidence, artifact)
}

/// `resolver.outcome_matches`: the row's verdict must be the one the run wrote into its
/// hashed artefact. BLOCKED is the one verdict the plane assigns itself.
pub fn outcome_matches(evidence: &Evidence, artifact: &Artifact) -> bool {
    let Artifact::Present(bytes) = artifact else {
        return false;
    };
    let Ok(Value::Object(recorded)) = serde_json::from_slice::<Value>(bytes) else {
        return false;
    };
    // `recorded.get("exit_code")` is None when absent, which equals a null exit code.
    if !py_eq(
        recorded.get("exit_code").unwrap_or(&Value::Null),
        &evidence.exit_code,
    ) {
        return false;
    }
    evidence.result == "BLOCKED"
        || recorded
            .get("result")
            .is_some_and(|r| r.as_str() == Some(evidence.result.as_str()))
}

/// `resolver.run_consistent`.
pub fn run_consistent(evidence: &Evidence) -> bool {
    evidence.run_consistent.unwrap_or(!evidence.stale)
}

/// A proof obligation, as the compiler stored it.
#[derive(Debug, Clone, PartialEq)]
pub struct Obligation {
    pub id: String,
    /// `WAIVED` short-circuits resolution; any other value is resolved from evidence.
    pub status: String,
    /// `CONTRACT` obligations also accept evidence for one of their acceptance criteria.
    pub derivation: String,
    pub acceptance_ids: Vec<i64>,
    pub required_verifiers: Vec<String>,
    pub deterministic_available: bool,
    pub human_required: bool,
    pub route: Option<String>,
    pub mandatory: bool,
    pub enforced: bool,
}

/// `resolver.matches`.
pub fn matches(evidence: &Evidence, obligation: &Obligation) -> bool {
    evidence.obligation_ids.contains(&obligation.id)
        || (obligation.derivation == "CONTRACT"
            && obligation
                .acceptance_ids
                .iter()
                .any(|i| evidence.acceptance.contains(i)))
}

/// `resolver.current_for`.
pub fn current_for(
    evidence: &Evidence,
    obligation: &Obligation,
    scoped: &Value,
    task_binding: &Value,
    artifact: &Artifact,
) -> bool {
    if !run_consistent(evidence) || !artifact_intact(evidence, artifact) {
        return false;
    }
    if !outcome_matches(evidence, artifact) {
        return false;
    }
    match evidence
        .obligation_bindings
        .as_ref()
        .and_then(|b| b.get(&obligation.id))
    {
        Some(recorded) if !recorded.is_null() => py_eq(recorded, scoped),
        _ => py_eq(&evidence.binding, task_binding),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Resolution {
    pub obligation_id: String,
    pub status: &'static str,
    pub reason: String,
    pub current: Vec<String>,
    pub stale: Vec<String>,
    pub superseded: Vec<String>,
    pub missing_verifiers: Vec<String>,
    pub binding_digest: Option<String>,
}

/// `resolver.resolve`: one obligation against the task's evidence (in store order).
/// `scoped` is the obligation's own binding, `task_binding` the task-wide one.
pub fn resolve(
    obligation: &Obligation,
    evidence: &[Evidence],
    scoped: &Value,
    task_binding: &Value,
    artifacts: &dyn Fn(&str) -> Artifact,
) -> Resolution {
    if obligation.status == "WAIVED" {
        return Resolution {
            obligation_id: obligation.id.clone(),
            status: "WAIVED",
            reason: "an owner waiver is recorded for this obligation".into(),
            current: vec![],
            stale: vec![],
            superseded: vec![],
            missing_verifiers: vec![],
            binding_digest: None,
        };
    }
    let required: BTreeSet<&String> = obligation.required_verifiers.iter().collect();
    let related: Vec<&Evidence> = evidence.iter().filter(|e| matches(e, obligation)).collect();
    let matched: Vec<&Evidence> = related
        .iter()
        .copied()
        .filter(|e| required.is_empty() || required.contains(&e.verifier))
        .collect();
    let current: Vec<&Evidence> = matched
        .iter()
        .copied()
        .filter(|e| current_for(e, obligation, scoped, task_binding, &artifacts(&e.id)))
        .collect();
    // `e not in current` compares whole rows; two equal rows are treated alike.
    let stale: Vec<&Evidence> = matched
        .iter()
        .copied()
        .filter(|e| !current.iter().any(|c| c == e))
        .collect();
    let results: BTreeSet<&str> = current.iter().map(|e| e.result.as_str()).collect();
    let dominated = obligation.deterministic_available;
    let proven: BTreeSet<&String> = current
        .iter()
        .filter(|e| {
            e.result == "PASS"
                && !(dominated && e.evidence_class.as_deref() == Some("AGENT_JUDGMENT"))
        })
        .map(|e| &e.verifier)
        .collect();
    let (mut status, mut reason) = if results.contains("FAIL") && results.contains("PASS") {
        (
            "CONFLICTED",
            "current evidence both supports and refutes this claim".to_string(),
        )
    } else if results.contains("FAIL") {
        ("FAILED", "current evidence refutes this claim".into())
    } else if results.contains("BLOCKED") {
        (
            "BLOCKED",
            "a required verifier could not run to a verdict".into(),
        )
    } else if results.contains("UNKNOWN") {
        ("UNKNOWN", "a required verifier returned no verdict".into())
    } else if required.is_empty() {
        (
            "UNKNOWN",
            obligation
                .route
                .clone()
                .unwrap_or_else(|| "no verifier is selected for this claim".into()),
        )
    } else if required.is_subset(&proven) {
        (
            "VERIFIED",
            "every required verifier has current passing evidence".into(),
        )
    } else if !stale.is_empty() {
        (
            "STALE",
            "the evidence for this claim no longer matches current inputs".into(),
        )
    } else {
        (
            "UNRESOLVED",
            "required evidence has not been produced yet".into(),
        )
    };
    if obligation.human_required && status == "UNRESOLVED" {
        status = "HUMAN_REQUIRED";
        reason = "no automated verifier can settle this claim".into();
    }
    let ids = |rows: &[&Evidence]| rows.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
    Resolution {
        obligation_id: obligation.id.clone(),
        status,
        reason,
        current: ids(&current),
        stale: ids(&stale),
        superseded: related
            .iter()
            .filter(|e| !matched.iter().any(|m| m == *e))
            .map(|e| e.id.clone())
            .collect(),
        missing_verifiers: required.difference(&proven).map(|v| (*v).clone()).collect(),
        binding_digest: Some(digest(scoped)),
    }
}

/// `resolver.debt(...)["outstanding"]`: mandatory, enforced obligations not VERIFIED or
/// WAIVED. `resolutions` pairs each obligation with its resolution.
pub fn outstanding(resolutions: &[(Obligation, Resolution)]) -> Vec<Resolution> {
    resolutions
        .iter()
        .filter(|(o, r)| o.mandatory && o.enforced && !matches!(r.status, "VERIFIED" | "WAIVED"))
        .map(|(_, r)| r.clone())
        .collect()
}

/// Everything `completion_proof` reads, already measured.
pub struct ProofInputs<'a> {
    pub readiness_blocked: bool,
    /// The task-wide binding now, or the refusal measuring it raised.
    pub binding: Result<Value, ControlError>,
    /// `digest(spec)` of each declared verifier, in contract order.
    pub verifiers: &'a [String],
    /// The task's evidence rows, in store order.
    pub evidence: &'a [Evidence],
    pub artifacts: &'a dyn Fn(&str) -> Artifact,
    /// The verdict of `check_changes` for the task now.
    pub changes: Result<(), ControlError>,
}

/// `verification.completion_proof`: the latest evidence of every declared verifier,
/// passing, not stale and fresh. This is the 2.0 predicate: it trusts the row's
/// `result` (ADK3-003 finding 1, case `evidence-row-forged-to-pass`); only
/// [`complete`], through the obligation resolution, compares it with the artefact.
pub fn completion_proof<'a>(inputs: &ProofInputs<'a>) -> Result<Vec<&'a Evidence>, ControlError> {
    require(
        !inputs.readiness_blocked,
        "NOT_READY",
        "Dependencies, knowledge, permissions or decisions are blocked",
    )?;
    let current = inputs.binding.clone()?;
    let mut selected = Vec::new();
    for verifier in inputs.verifiers {
        let candidates: Vec<&Evidence> = inputs
            .evidence
            .iter()
            .filter(|e| &e.verifier == verifier)
            .collect();
        require(
            !candidates.is_empty(),
            "MISSING_EVIDENCE",
            "Required verifier has no execution",
        )?;
        // Python's max keeps the first of equal keys.
        let latest = candidates
            .iter()
            .copied()
            .reduce(|best, e| {
                if py_number_cmp(&e.finished_at, &best.finished_at).is_gt() {
                    e
                } else {
                    best
                }
            })
            .expect("candidates is not empty");
        require(
            latest.result == "PASS"
                && !latest.stale
                && fresh(latest, &current, &(inputs.artifacts)(&latest.id)),
            "STALE_OR_FAILED_EVIDENCE",
            "Latest required proof is stale, failed or tampered",
        )?;
        selected.push(latest);
    }
    inputs.changes.clone()?;
    Ok(selected)
}

/// A checkpoint row: its payload and the hash recorded for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Checkpoint {
    pub payload: Value,
    pub content_hash: String,
}

/// Everything `complete` reads besides the proof inputs.
pub struct CompletionInputs<'a> {
    pub state: TaskState,
    pub proof: ProofInputs<'a>,
    /// The outstanding proof debt (empty when assurance is disabled).
    pub outstanding: &'a [Resolution],
    pub checkpoints: &'a [Checkpoint],
    /// `None` for a task without a workspace; otherwise whether its integration gate is
    /// current (that check reads the repository, so it stays with the caller).
    pub integration_current: Option<bool>,
}

/// `verification.complete`, minus the writes: the ids that become the task's `proof`.
/// v2 runs `completion_proof` twice (before and inside the transaction); on one
/// snapshot both runs agree, so it runs once here.
pub fn complete(inputs: &CompletionInputs<'_>) -> Result<Vec<String>, ControlError> {
    require(
        inputs.state == TaskState::Verifying,
        "INVALID_TRANSITION",
        "Only a verified task can complete",
    )?;
    let proof = completion_proof(&inputs.proof)?;
    require(
        inputs.outstanding.is_empty(),
        "PROOF_DEBT",
        &format!(
            "Mandatory proof obligations are unresolved: {}",
            inputs
                .outstanding
                .iter()
                .map(|r| format!("{} {}", r.obligation_id, r.status))
                .collect::<Vec<_>>()
                .join("; ")
        ),
    )?;
    let latest = inputs.checkpoints.iter().reduce(|best, c| {
        let key = |c: &Checkpoint| c.payload.get("timestamp").cloned().unwrap_or(Value::Null);
        if py_number_cmp(&key(c), &key(best)).is_gt() {
            c
        } else {
            best
        }
    });
    let Some(latest) = latest else {
        return Err(ControlError::new(
            "CHECKPOINT_REQUIRED",
            "Checkpoint before completion",
        ));
    };
    require(
        digest(&latest.payload) == latest.content_hash,
        "CHECKPOINT_CORRUPT",
        "Checkpoint content does not match its hash",
    )?;
    require(
        inputs.integration_current.unwrap_or(true),
        "INTEGRATION_REQUIRED",
        "Workspace changes need a current integration gate",
    )?;
    Ok(proof.iter().map(|e| e.id.clone()).collect())
}

/// `verification.binding` assembled from parts the caller measured. The keys are the
/// v2 keys; `intelligence` is present only when v2 would add it.
#[derive(Debug, Clone, Default)]
pub struct BindingParts {
    pub files: Map<String, Value>,
    pub requirements: Map<String, Value>,
    pub canonical_constraints: Map<String, Value>,
    pub protected_files: Map<String, Value>,
    pub dependencies: Map<String, Value>,
    pub verification: Value,
    pub acceptance: Value,
    pub policy: Value,
    pub intelligence: Option<Value>,
}

pub fn binding(parts: &BindingParts) -> Value {
    let mut map = Map::new();
    map.insert("files".into(), Value::Object(parts.files.clone()));
    map.insert(
        "requirements".into(),
        Value::Object(parts.requirements.clone()),
    );
    map.insert(
        "canonical_constraints".into(),
        Value::Object(parts.canonical_constraints.clone()),
    );
    map.insert(
        "protected_files".into(),
        Value::Object(parts.protected_files.clone()),
    );
    map.insert(
        "dependencies".into(),
        Value::Object(parts.dependencies.clone()),
    );
    map.insert(
        "verification".into(),
        Value::from(digest(&parts.verification)),
    );
    map.insert("acceptance".into(), Value::from(digest(&parts.acceptance)));
    map.insert("policy".into(), Value::from(digest(&parts.policy)));
    if let Some(intelligence) = &parts.intelligence {
        map.insert("intelligence".into(), intelligence.clone());
    }
    Value::Object(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn old_rows_are_judged_by_what_they_recorded() {
        let bytes = br#"{"exit_code": 0, "result": "PASS"}"#.to_vec();
        let row = Evidence {
            id: "E".into(),
            verifier: "V".into(),
            result: "PASS".into(),
            stale: false,
            run_consistent: None,
            binding: json!("task"),
            artifact_hash: sha256_hex(&bytes),
            exit_code: json!(0),
            finished_at: json!(1),
            acceptance: vec![0],
            obligation_ids: vec!["O".into()],
            obligation_bindings: None,
            evidence_class: None,
        };
        let obligation = Obligation {
            id: "O".into(),
            status: "UNRESOLVED".into(),
            derivation: "POLICY".into(),
            acceptance_ids: vec![],
            required_verifiers: vec!["V".into()],
            deterministic_available: false,
            human_required: false,
            route: None,
            mandatory: true,
            enforced: true,
        };
        let artifact = Artifact::Present(bytes);
        let current = |row: &Evidence, artifact: &Artifact| {
            current_for(row, &obligation, &json!("own"), &json!("task"), artifact)
        };
        assert!(current(&row, &artifact));
        assert!(!current(&row, &Artifact::Missing));
        let mut stale = row.clone();
        stale.stale = true;
        assert!(!current(&stale, &artifact));
        stale.run_consistent = Some(true);
        assert!(current(&stale, &artifact));
        // An obligation's own binding decides, unless none was recorded.
        let mut bound = row.clone();
        for (recorded, expected) in [
            (json!("own"), true),
            (json!("x"), false),
            (json!(null), true),
        ] {
            let bindings = json!({"O": recorded});
            bound.obligation_bindings = bindings.as_object().cloned();
            assert_eq!(current(&bound, &artifact), expected, "{recorded}");
        }
        let mut blocked = row;
        blocked.result = "BLOCKED".into();
        assert!(current(&blocked, &artifact));
        blocked.artifact_hash = "0".into();
        assert!(!current(&blocked, &artifact));
    }
}
