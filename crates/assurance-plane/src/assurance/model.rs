//! `model.py`: the shape of an obligation, and the merge that never weakens one.

use crate::record::{field, flag, integer, malformed, text, texts, with};
use adk_assurance::ControlError;
use adk_assurance::authority::OBLIGATION_PREFIX;
use adk_assurance::error::require;
use adk_assurance::json::{digest, py_blank, py_repr, sha256_hex};
use adk_assurance::secrets::safe_data;
use adk_assurance_store::{Record, Result};
use serde_json::Value;
use std::collections::BTreeSet;

pub const CRITICALITY: [&str; 4] = ["LOW", "STANDARD", "HIGH", "CRITICAL"];
pub const EVIDENCE_CLASSES: [&str; 4] = ["DETERMINISTIC", "MEASURED", "AGENT_JUDGMENT", "HUMAN"];
pub const COSTS: [&str; 4] = ["low", "medium", "high", "manual"];
pub const STATUSES: [&str; 10] = [
    "UNRESOLVED",
    "VERIFYING",
    "VERIFIED",
    "FAILED",
    "UNKNOWN",
    "BLOCKED",
    "CONFLICTED",
    "STALE",
    "WAIVED",
    "HUMAN_REQUIRED",
];
pub const CAPABILITIES: [&str; 23] = [
    "unit",
    "integration",
    "acceptance",
    "behavioral",
    "regression",
    "property",
    "invariant",
    "falsification",
    "test_strength",
    "contract_compatibility",
    "schema_compatibility",
    "migration_safety",
    "data_preservation",
    "historical_stability",
    "authorization_boundary",
    "security",
    "architecture",
    "static_analysis",
    "coverage",
    "reference_comparison",
    "qualitative_reference_comparison",
    "falsification_review",
    "human_judgment",
];
const FIELDS: [&str; 14] = [
    "task_id",
    "claim",
    "origin",
    "derivation",
    "criticality",
    "mandatory",
    "status",
    "phase",
    "enforced",
    "acceptable_proof_capabilities",
    "required_verifiers",
    "affected_paths",
    "affected_symbols",
    "dependencies",
];
/// Identity, authority and history: a recompilation never touches them.
const FROZEN: [&str; 8] = [
    "id",
    "version",
    "task_id",
    "claim",
    "status",
    "waiver_id",
    "created_at",
    "human_request",
];

/// `VERIFIED` and `WAIVED` close a claim; every other status is proof debt.
pub fn resolved(status: &str) -> bool {
    matches!(status, "VERIFIED" | "WAIVED")
}

/// The same claim of the same task always has the same identifier.
pub fn obligation_id(task_id: &str, origin_key: &str) -> String {
    let hash = sha256_hex(format!("{task_id}\0{origin_key}").as_bytes());
    format!("{OBLIGATION_PREFIX}{}", &hash[..16])
}

pub fn is_obligation(id: &str) -> bool {
    id.starts_with(OBLIGATION_PREFIX)
}

fn severity(criticality: &str) -> usize {
    CRITICALITY
        .iter()
        .position(|one| *one == criticality)
        .unwrap_or(0)
}

pub fn stronger<'a>(left: &'a str, right: &'a str) -> &'a str {
    if severity(right) > severity(left) {
        right
    } else {
        left
    }
}

/// A level or floor, which v2 compares as a number.
pub fn level(value: &Value) -> i64 {
    match value {
        Value::Bool(value) => i64::from(*value),
        value => value
            .as_i64()
            .or_else(|| value.as_f64().map(|number| number as i64))
            .unwrap_or(0),
    }
}

/// `depth`: the proof depth an obligation has reached.
pub fn depth(obligation: &Record) -> i64 {
    ["floor", "level"]
        .iter()
        .filter_map(|key| obligation.get(*key))
        .map(level)
        .find(|depth| *depth != 0)
        .unwrap_or(1)
}

fn text_list(value: Option<&Value>) -> bool {
    value.and_then(Value::as_array).is_some_and(|items| {
        items
            .iter()
            .all(|item| item.as_str().is_some_and(|text| !text.is_empty()))
    })
}

/// `obligation_contract`.
pub fn obligation_contract(data: &Record) -> std::result::Result<(), ControlError> {
    let check = |holds: bool, message: &str| require(holds, "INVALID_OBLIGATION", message);
    let known = |key: &str, allowed: &[&str]| {
        data[key]
            .as_str()
            .is_some_and(|text| allowed.contains(&text))
    };
    let missing: BTreeSet<&str> = FIELDS
        .into_iter()
        .filter(|key| !data.contains_key(*key))
        .collect();
    let named = py_repr(&missing.iter().copied().collect::<Vec<_>>().into());
    check(
        missing.is_empty(),
        &format!("Missing obligation fields: {named}"),
    )?;
    for key in ["task_id", "claim"] {
        check(
            data[key].as_str().is_some_and(|text| !py_blank(text)),
            &format!("{key} must be nonempty text"),
        )?;
    }
    check(known("criticality", &CRITICALITY), "Unknown criticality")?;
    check(known("status", &STATUSES), "Unknown obligation status")?;
    check(
        known("derivation", &["CONTRACT", "POLICY", "IMPACT"]),
        "Unknown derivation",
    )?;
    check(
        known("phase", &["INITIAL", "RECONCILED"]),
        "Unknown compilation phase",
    )?;
    for key in ["mandatory", "enforced"] {
        check(data[key].is_boolean(), &format!("{key} must be a boolean"))?;
    }
    for key in [
        "required_verifiers",
        "affected_paths",
        "affected_symbols",
        "dependencies",
    ] {
        check(text_list(data.get(key)), &format!("Invalid list: {key}"))?;
    }
    check(
        capabilities_known(&data["acceptable_proof_capabilities"]),
        "Unknown proof capability",
    )?;
    let origin = &data["origin"];
    check(
        [
            "requirement_ids",
            "acceptance_ids",
            "policy_ids",
            "architecture_ids",
            "generated_reason",
        ]
        .iter()
        .all(|key| origin.get(key).is_some()),
        "Obligation lacks provenance",
    )?;
    check(
        origin["generated_reason"]
            .as_str()
            .is_some_and(|text| !py_blank(text)),
        "Provenance needs the reason this obligation exists",
    )?;
    check(
        origin["acceptance_ids"]
            .as_array()
            .is_some_and(|ids| ids.iter().all(Value::is_u64)),
        "Acceptance provenance must be criterion indexes",
    )?;
    for key in ["requirement_ids", "policy_ids", "architecture_ids"] {
        check(
            text_list(origin.get(key)),
            &format!("Invalid provenance list: {key}"),
        )?;
    }
    safe_data(&Value::Object(data.clone()))
}

/// A list naming only known capabilities.
pub fn capabilities_known(value: &Value) -> bool {
    value.as_array().is_some_and(|items| {
        items.iter().all(|item| {
            item.as_str()
                .is_some_and(|name| CAPABILITIES.contains(&name))
        })
    })
}

fn union(left: &Record, right: &Record, key: &str) -> Result<Value> {
    let mut all: BTreeSet<String> = texts(left, key)?.into_iter().collect();
    all.extend(texts(right, key)?);
    Ok(all.into_iter().collect::<Vec<_>>().into())
}

/// `monotonic`: a recompiled obligation over the stored one, keeping whatever is stronger.
pub fn monotonic(previous: &Record, candidate: &Record) -> Result<Record> {
    let mut merged = previous.clone();
    for (key, value) in candidate {
        if !FROZEN.contains(&key.as_str()) {
            merged.insert(key.clone(), value.clone());
        }
    }
    let either = |key: &str| Value::from(flag(previous, key) || flag(candidate, key));
    Ok(with(
        &merged,
        [
            ("mandatory", either("mandatory")),
            (
                "criticality",
                stronger(
                    text(previous, "criticality")?,
                    text(candidate, "criticality")?,
                )
                .into(),
            ),
            ("enforced", either("enforced")),
            (
                "affected_paths",
                union(previous, candidate, "affected_paths")?,
            ),
            (
                "affected_symbols",
                union(previous, candidate, "affected_symbols")?,
            ),
            (
                "acceptable_proof_capabilities",
                union(previous, candidate, "acceptable_proof_capabilities")?,
            ),
            // The route is replaced, not accumulated: only the depth may never fall.
            ("floor", depth(previous).max(depth(candidate)).into()),
            ("dependencies", union(previous, candidate, "dependencies")?),
        ],
    ))
}

/// `contraction`: every way a proposed obligation asks for less than the stored one.
pub fn contraction(previous: &Record, candidate: &Record) -> Result<Vec<String>> {
    let mut findings = Vec::new();
    if flag(previous, "mandatory") && !flag(candidate, "mandatory") {
        findings.push("mandatory obligation would become optional".to_owned());
    }
    if severity(text(previous, "criticality")?) > severity(text(candidate, "criticality")?) {
        findings.push("criticality would be lowered".into());
    }
    if flag(previous, "enforced") && !flag(candidate, "enforced") {
        findings.push("enforced obligation would stop being enforced".into());
    }
    let offered = texts(candidate, "acceptable_proof_capabilities")?;
    let dropped: BTreeSet<String> = texts(previous, "acceptable_proof_capabilities")?
        .into_iter()
        .filter(|name| !offered.contains(name))
        .collect();
    if !dropped.is_empty() {
        let names: Vec<String> = dropped.into_iter().collect();
        findings.push(format!(
            "proof capabilities would be dropped: {}",
            names.join(", ")
        ));
    }
    if depth(candidate) < depth(previous) {
        findings.push("required proof depth would be lowered".into());
    }
    if flag(previous, "required_verifiers") && !flag(candidate, "required_verifiers") {
        findings.push("the claim would be left with no verifier at all".into());
    }
    Ok(findings)
}

/// `plan_digest`, over obligations in identifier order.
pub fn plan_digest(obligations: &[Record]) -> Result<String> {
    let mut rows = Vec::new();
    for obligation in obligations {
        let mut capabilities = texts(obligation, "acceptable_proof_capabilities")?;
        capabilities.sort();
        rows.push((
            text(obligation, "id")?,
            Value::from(vec![
                field(obligation, "id")?.clone(),
                field(obligation, "claim")?.clone(),
                field(obligation, "criticality")?.clone(),
                field(obligation, "mandatory")?.clone(),
                field(obligation, "enforced")?.clone(),
                capabilities.into(),
            ]),
        ));
    }
    rows.sort_by_key(|(id, _)| *id);
    let rows: Vec<Value> = rows.into_iter().map(|(_, row)| row).collect();
    Ok(digest(&rows.into()))
}

/// `obligation["origin"]`.
pub fn origin(obligation: &Record) -> Result<&Record> {
    field(obligation, "origin")?
        .as_object()
        .ok_or_else(|| malformed("origin"))
}

/// The acceptance criteria an obligation came from, as positions in the task's list.
pub fn criteria(obligation: &Record, task: &Record) -> Result<Vec<Value>> {
    let acceptance = crate::record::list(task, "acceptance")?;
    crate::record::list(origin(obligation)?, "acceptance_ids")?
        .iter()
        .map(|index| {
            index
                .as_u64()
                .and_then(|index| acceptance.get(index as usize))
                .cloned()
                .ok_or_else(|| malformed("acceptance index"))
        })
        .collect()
}

/// `task["attempts"] > task["budget"]["max_retries"]`.
pub fn retries_exhausted(task: &Record) -> Result<bool> {
    let limit = field(task, "budget")?["max_retries"].as_i64();
    Ok(integer(task, "attempts")? > limit.ok_or_else(|| malformed("max_retries"))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::record;

    fn obligation(criticality: &str, capabilities: &[&str], floor: i64) -> Record {
        record([
            ("mandatory", true.into()),
            ("enforced", true.into()),
            ("criticality", criticality.into()),
            ("affected_paths", vec!["a"].into()),
            ("affected_symbols", Vec::<String>::new().into()),
            ("dependencies", Vec::<String>::new().into()),
            ("required_verifiers", vec!["v"].into()),
            (
                "acceptable_proof_capabilities",
                capabilities.to_vec().into(),
            ),
            ("floor", floor.into()),
        ])
    }

    #[test]
    fn merging_never_weakens() {
        let strong = obligation("CRITICAL", &["unit", "security"], 3);
        let mut weak = obligation("LOW", &["unit"], 1);
        weak.insert("mandatory".into(), false.into());
        weak.insert("enforced".into(), false.into());
        weak.insert("required_verifiers".into(), Vec::<String>::new().into());
        assert_eq!(contraction(&strong, &weak).unwrap().len(), 6);
        assert!(contraction(&strong, &strong).unwrap().is_empty());
        let merged = monotonic(&strong, &weak).unwrap();
        for key in ["mandatory", "enforced", "criticality", "floor"] {
            assert_eq!(merged[key], strong[key], "{key}");
        }
        assert_eq!(
            merged["acceptable_proof_capabilities"],
            Value::from(vec!["security", "unit"])
        );
    }

    #[test]
    fn a_malformed_obligation_is_never_stored() {
        let origin = record([
            ("requirement_ids", vec!["R"].into()),
            ("acceptance_ids", vec![0u64].into()),
            ("policy_ids", Vec::<String>::new().into()),
            ("architecture_ids", Vec::<String>::new().into()),
            ("generated_reason", "because".into()),
        ]);
        let mut good = obligation("LOW", &["unit"], 1);
        for (key, value) in [
            ("task_id", Value::from("T")),
            ("claim", "it holds".into()),
            ("status", "UNRESOLVED".into()),
            ("derivation", "CONTRACT".into()),
            ("phase", "INITIAL".into()),
            ("origin", origin.into()),
        ] {
            good.insert(key.into(), value);
        }
        for key in FIELDS {
            good.entry(key).or_insert(Value::Null);
        }
        assert_eq!(obligation_contract(&good), Ok(()));
        for (key, value) in [
            ("claim", Value::from(" ")),
            ("criticality", "SOME".into()),
            ("mandatory", 1.into()),
            ("affected_paths", vec![""].into()),
            ("affected_symbols", vec![1].into()),
            ("dependencies", "one".into()),
            ("origin", Record::new().into()),
        ] {
            let mut bad = good.clone();
            bad.insert(key.into(), value);
            let refusal = obligation_contract(&bad).expect_err(key);
            assert_eq!(refusal.code, "INVALID_OBLIGATION", "{key}");
        }
        good.remove("claim");
        assert!(obligation_contract(&good).is_err());
    }
}
