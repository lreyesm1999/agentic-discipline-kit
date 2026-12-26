//! Reading the reports that this crate builds, for the texts that people read.

use serde_json::Value;

/// `str(report[key])`; a report that is not complete shows as empty.
pub fn text<'a>(report: &'a Value, key: &str) -> &'a str {
    report[key].as_str().unwrap_or_default()
}

pub fn flag(report: &Value, key: &str) -> bool {
    report[key].as_bool().unwrap_or_default()
}

pub fn list<'a>(report: &'a Value, key: &str) -> &'a [Value] {
    report[key].as_array().map_or(&[], Vec::as_slice)
}

pub fn texts<'a>(report: &'a Value, key: &str) -> Vec<&'a str> {
    list(report, key).iter().filter_map(Value::as_str).collect()
}

/// Whether work can go on: orchestration is there, or was declined on purpose.
pub fn usable(readiness: &Value) -> bool {
    matches!(text(readiness, "execution_readiness"), "READY" | "DEGRADED")
}
