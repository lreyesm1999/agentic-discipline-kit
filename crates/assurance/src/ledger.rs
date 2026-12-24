//! The hash-chained evidence ledger (`evidence.append_evidence`, `verify_ledger`) over
//! records already read; reading lines, locking and hashing artefact files stay with
//! the caller.

use crate::json::{encode, py_eq, py_repr, sha256_hex};
use serde_json::{Map, Value};

/// Every field a ledger record must carry.
pub const REQUIRED_FIELDS: [&str; 10] = [
    "artifact",
    "artifact_sha256",
    "command",
    "exit_code",
    "previous_record_sha256",
    "record_sha256",
    "sequence",
    "status",
    "timestamp_utc",
    "tool",
];

/// `_record_hash`: SHA-256 of the record (without `record_sha256`) as canonical JSON.
pub fn record_hash(record: &Map<String, Value>) -> String {
    sha256_hex(encode(&Value::Object(record.clone())).as_bytes())
}

/// What a caller found for a record's artefact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactCheck {
    NotFound,
    Sha256(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LedgerReport {
    pub status: &'static str,
    pub records: usize,
    pub head_sha256: Value,
    pub errors: Vec<String>,
}

/// `verify_ledger`. `artifacts`, when given, is consulted for each record's `artifact`
/// path, which also appears verbatim in the "not found" message (v2 prints it through
/// `pathlib.Path`, which only matters for unnormalised paths).
///
/// Returns `Err` where v2 raises instead of reporting: an `artifact` that is not text
/// while artefacts are checked.
pub fn verify_records(
    records: &[Map<String, Value>],
    artifacts: Option<&dyn Fn(&str) -> ArtifactCheck>,
) -> Result<LedgerReport, String> {
    let mut errors = Vec::new();
    let mut previous = Value::Null;
    for (offset, record) in records.iter().enumerate() {
        let index = offset + 1;
        let missing: Vec<&str> = REQUIRED_FIELDS
            .iter()
            .copied()
            .filter(|f| !record.contains_key(*f))
            .collect();
        if !missing.is_empty() {
            errors.push(format!(
                "record {index}: missing fields {}",
                missing.join(", ")
            ));
            continue;
        }
        if !py_eq(&record["sequence"], &Value::from(index)) {
            errors.push(format!(
                "record {index}: invalid sequence {}",
                py_repr(&record["sequence"])
            ));
        }
        if !py_eq(&record["previous_record_sha256"], &previous) {
            errors.push(format!("record {index}: previous hash does not match"));
        }
        let claimed = record["record_sha256"].clone();
        let mut payload = record.clone();
        payload.remove("record_sha256");
        if !py_eq(&claimed, &Value::from(record_hash(&payload))) {
            errors.push(format!("record {index}: record hash does not match"));
        }
        if let Some(check) = artifacts {
            let path = record["artifact"]
                .as_str()
                .ok_or_else(|| format!("record {index}: artifact is not a path"))?;
            match check(path) {
                ArtifactCheck::NotFound => {
                    errors.push(format!("record {index}: artifact not found: {path}"));
                }
                ArtifactCheck::Sha256(actual) => {
                    if !py_eq(&Value::from(actual), &record["artifact_sha256"]) {
                        errors.push(format!("record {index}: artifact hash does not match"));
                    }
                }
            }
        }
        previous = claimed;
    }
    let status = if !records.is_empty() && errors.is_empty() {
        "PASS"
    } else {
        "FAIL"
    };
    if records.is_empty() {
        errors.push("ledger contains no evidence records".into());
    }
    Ok(LedgerReport {
        status,
        records: records.len(),
        head_sha256: previous,
        errors,
    })
}

/// What one append records about the run.
#[derive(Debug, Clone)]
pub struct Run<'a> {
    pub timestamp_utc: &'a str,
    pub tool: &'a str,
    pub command: &'a str,
    pub exit_code: i64,
    /// The resolved artefact path.
    pub artifact: &'a str,
    pub artifact_sha256: &'a str,
}

/// `append_evidence` minus the I/O: refuses to extend an invalid chain, then builds the
/// next record. Like v2, the existing chain is checked without artefact checks.
pub fn next_record(
    records: &[Map<String, Value>],
    run: &Run<'_>,
) -> Result<Map<String, Value>, String> {
    if !records.is_empty() {
        let report = verify_records(records, None)?;
        if report.status != "PASS" {
            return Err(format!(
                "refusing to append to an invalid evidence ledger: {}",
                report.errors.join("; ")
            ));
        }
    }
    let previous = records
        .last()
        .and_then(|r| r.get("record_sha256"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut record = Map::new();
    record.insert("sequence".into(), Value::from(records.len() + 1));
    record.insert("timestamp_utc".into(), Value::from(run.timestamp_utc));
    record.insert("tool".into(), Value::from(run.tool));
    record.insert("command".into(), Value::from(run.command));
    record.insert("exit_code".into(), Value::from(run.exit_code));
    record.insert(
        "status".into(),
        Value::from(if run.exit_code == 0 { "PASS" } else { "FAIL" }),
    );
    record.insert("artifact".into(), Value::from(run.artifact));
    record.insert("artifact_sha256".into(), Value::from(run.artifact_sha256));
    record.insert("previous_record_sha256".into(), previous);
    let hash = record_hash(&record);
    record.insert("record_sha256".into(), Value::from(hash));
    Ok(record)
}
