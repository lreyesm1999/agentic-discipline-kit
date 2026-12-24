//! `contracts.entity_contract` and `contracts.task_contract`: what a stored entity and a
//! task must look like, refused with v2's codes and messages in v2's order.

use adk_assurance::ControlError;
use adk_assurance::authority::{Authority, LIFECYCLES, OBSERVATIONS};
use adk_assurance::error::require;
use adk_assurance::json::{py_blank, py_repr};
use adk_assurance::paths::relative_path;
use adk_assurance::secrets::safe_data;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

type Checked = Result<(), ControlError>;

/// `contracts.GRAPHS`.
pub const GRAPHS: [&str; 7] = [
    "requirement",
    "architecture",
    "code",
    "decision",
    "execution",
    "evidence",
    "evolution",
];

/// `contracts.RELATIONS`.
pub const RELATIONS: [&str; 14] = [
    "depends_on",
    "specified_by",
    "verified_by",
    "planned_by",
    "implemented_by",
    "evidenced_by",
    "contains",
    "imports",
    "calls",
    "affects",
    "changes",
    "supersedes",
    "blocked_by",
    "claimed_by",
];

/// `f"{sorted(required - data.keys())}"`, or nothing when every field is there.
fn missing(data: &Map<String, Value>, required: &[&str]) -> Option<String> {
    let absent: BTreeSet<&str> = required
        .iter()
        .copied()
        .filter(|key| !data.contains_key(*key))
        .collect();
    (!absent.is_empty()).then(|| py_repr(&absent.into_iter().collect::<Vec<_>>().into()))
}

fn one_of(value: Option<&Value>, allowed: &[&str]) -> bool {
    value
        .and_then(Value::as_str)
        .is_some_and(|text| allowed.contains(&text))
}

fn nonblank(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !py_blank(text))
}

/// `isinstance(value, list) and all(isinstance(x, str) and x for x in value)`.
fn text_list(value: &Value) -> bool {
    value.as_array().is_some_and(|items| {
        items
            .iter()
            .all(|item| item.as_str().is_some_and(|text| !text.is_empty()))
    })
}

pub fn entity_contract(data: &Map<String, Value>) -> Checked {
    let absent = missing(
        data,
        &[
            "graph",
            "type",
            "name",
            "source_ref",
            "authority",
            "confidence",
            "observation",
        ],
    );
    if let Some(absent) = absent {
        return Err(ControlError::new(
            "INVALID_ENTITY",
            format!("Missing entity fields: {absent}"),
        ));
    }
    require(
        one_of(data.get("graph"), &GRAPHS),
        "INVALID_GRAPH",
        "Unknown specialized graph",
    )?;
    for key in ["name", "type", "source_ref"] {
        require(
            nonblank(&data[key]),
            "INVALID_ENTITY",
            &format!("{key} must be nonempty text"),
        )?;
    }
    require(
        data["authority"]
            .as_str()
            .is_some_and(|name| Authority::parse(name).is_some()),
        "INVALID_AUTHORITY",
        "Unknown authority class",
    )?;
    require(
        data["confidence"]
            .as_f64()
            .is_some_and(|value| (0.0..=1.0).contains(&value)),
        "INVALID_CONFIDENCE",
        "Confidence must be 0..1",
    )?;
    require(
        one_of(data.get("observation"), &OBSERVATIONS),
        "INVALID_OBSERVATION",
        "Unknown evidence class",
    )?;
    require(
        !data.contains_key("lifecycle") || one_of(data.get("lifecycle"), &LIFECYCLES),
        "INVALID_LIFECYCLE",
        "Unknown lifecycle",
    )?;
    safe_data(&Value::Object(data.clone()))
}

const TASK_FIELDS: [&str; 14] = [
    "objective",
    "scope",
    "out_of_scope",
    "requirements",
    "acceptance",
    "dependencies",
    "boundaries",
    "context",
    "verification",
    "required_evidence",
    "rollback",
    "definition_of_done",
    "risk",
    "budget",
];

/// `type(value) is int`, which a JSON integer is and a boolean or a float is not.
fn is_integer(value: &Value) -> bool {
    value.is_i64() || value.is_u64()
}

fn verifier_contract(verifier: &Value, data: &Map<String, Value>, criteria: usize) -> Checked {
    let Some(verifier) = verifier.as_object() else {
        return Err(ControlError::new(
            "INVALID_VERIFIER",
            "Verifier must be an object",
        ));
    };
    let required = ["kind", "command", "acceptance"];
    require(
        required.iter().all(|key| verifier.contains_key(*key))
            && verifier
                .keys()
                .all(|key| required.contains(&key.as_str()) || key == "inputs"),
        "INVALID_VERIFIER",
        "Verifier needs kind, command, acceptance",
    )?;
    require(
        data["required_evidence"]
            .as_array()
            .is_some_and(|kinds| kinds.contains(&verifier["kind"])),
        "INVALID_VERIFIER",
        "Verifier kind is not required evidence",
    )?;
    require(
        text_list(&verifier["command"])
            && verifier["command"].as_array().is_some_and(|argv| {
                !argv.is_empty()
                    && argv
                        .iter()
                        .all(|word| word.as_str().is_some_and(|text| !text.contains('\0')))
            }),
        "INVALID_COMMAND",
        "Use nonempty argv arrays",
    )?;
    require(
        verifier["acceptance"].as_array().is_some_and(|indexes| {
            indexes
                .iter()
                .all(|index| index.as_u64().is_some_and(|i| i < criteria as u64))
        }),
        "INVALID_VERIFIER",
        "Invalid acceptance indexes",
    )
}

pub fn task_contract(data: &Map<String, Value>) -> Checked {
    if let Some(absent) = missing(data, &TASK_FIELDS) {
        return Err(ControlError::new(
            "INVALID_TASK",
            format!("Missing contract fields: {absent}"),
        ));
    }
    require(
        data.keys().all(|key| {
            TASK_FIELDS.contains(&key.as_str())
                || matches!(key.as_str(), "assumptions" | "capabilities" | "priority")
        }),
        "INVALID_TASK",
        "Execution state is server-owned; only contract fields are accepted",
    )?;
    for key in ["assumptions", "capabilities"] {
        require(
            data.get(key).is_none_or(text_list),
            "INVALID_TASK",
            &format!("Invalid list: {key}"),
        )?;
    }
    for key in ["objective", "rollback", "definition_of_done"] {
        require(
            nonblank(&data[key]),
            "INVALID_TASK",
            &format!("{key} must be nonempty"),
        )?;
    }
    for key in [
        "scope",
        "out_of_scope",
        "requirements",
        "acceptance",
        "dependencies",
        "boundaries",
        "context",
        "required_evidence",
    ] {
        require(
            text_list(&data[key]),
            "INVALID_TASK",
            &format!("Invalid list: {key}"),
        )?;
    }
    let items = |key: &str| data[key].as_array().map(Vec::as_slice).unwrap_or_default();
    require(
        !items("scope").is_empty()
            && !items("acceptance").is_empty()
            && !items("required_evidence").is_empty(),
        "INVALID_TASK",
        "Scope, acceptance and evidence cannot be empty",
    )?;
    for path in items("scope") {
        relative_path(path.as_str().unwrap_or_default())?;
    }
    require(
        one_of(data.get("risk"), &["LOW", "STANDARD", "HIGH", "CRITICAL"]),
        "INVALID_RISK",
        "Unknown risk profile",
    )?;
    let verification = items("verification");
    require(
        !verification.is_empty(),
        "INVALID_TASK",
        "At least one verifier is required",
    )?;
    let criteria = items("acceptance").len();
    for verifier in verification {
        verifier_contract(verifier, data, criteria)?;
    }
    for inputs in verification.iter().filter_map(|v| v.get("inputs")) {
        let paths: Option<Vec<&str>> = inputs
            .as_array()
            .filter(|paths| !paths.is_empty())
            .and_then(|paths| paths.iter().map(Value::as_str).collect());
        let Some(paths) = paths else {
            return Err(ControlError::new(
                "INVALID_VERIFIER",
                "Verifier inputs must be nonempty paths",
            ));
        };
        for path in paths {
            relative_path(path)?;
        }
    }
    let covered: BTreeSet<u64> = verification
        .iter()
        .filter_map(|v| v["acceptance"].as_array())
        .flatten()
        .filter_map(Value::as_u64)
        .collect();
    require(
        covered.len() == criteria,
        "INVALID_TASK",
        "Every acceptance criterion needs a verifier",
    )?;
    require(
        items("required_evidence")
            .iter()
            .all(|kind| verification.iter().any(|v| &v["kind"] == kind)),
        "INVALID_TASK",
        "Required evidence lacks a verifier",
    )?;
    let budget = data["budget"]
        .as_object()
        .ok_or_else(|| ControlError::new("INVALID_BUDGET", "Budget must be an object"))?;
    for key in [
        "max_runtime",
        "max_retries",
        "max_files",
        "max_lines",
        "max_external_calls",
        "max_cost",
    ] {
        require(
            budget
                .get(key)
                .is_some_and(|value| is_integer(value) && value.as_u64().is_some()),
            "INVALID_BUDGET",
            &format!("{key} must be a nonnegative integer"),
        )?;
    }
    let amount = |key: &str| budget[key].as_u64().unwrap_or(0);
    require(
        (1..=3600).contains(&amount("max_runtime")) && amount("max_files") > 0,
        "INVALID_BUDGET",
        "Runtime must be 1..3600 seconds and max_files positive",
    )?;
    safe_data(&Value::Object(data.clone()))
}
