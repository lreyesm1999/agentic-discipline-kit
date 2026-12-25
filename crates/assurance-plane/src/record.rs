//! Reading stored records. v2 indexes dictionaries; a missing or mistyped field there is a
//! crash, and here it is a `StoreError::Json` naming the field.

use adk_assurance::json::truthy;
use adk_assurance_store::{Record, Result, StoreError};
use serde_json::Value;

/// A stored record that does not have the shape v2 gives it.
pub fn malformed(detail: impl std::fmt::Display) -> StoreError {
    StoreError::Json(serde_json::Error::io(std::io::Error::other(format!(
        "malformed record: {detail}"
    ))))
}

/// `record[key]`.
pub fn field<'a>(record: &'a Record, key: &str) -> Result<&'a Value> {
    record.get(key).ok_or_else(|| malformed(key))
}

pub fn text<'a>(record: &'a Record, key: &str) -> Result<&'a str> {
    field(record, key)?.as_str().ok_or_else(|| malformed(key))
}

pub fn integer(record: &Record, key: &str) -> Result<i64> {
    field(record, key)?.as_i64().ok_or_else(|| malformed(key))
}

pub fn list<'a>(record: &'a Record, key: &str) -> Result<&'a [Value]> {
    field(record, key)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| malformed(key))
}

/// A list of text, as every path, identifier and capability list is.
pub fn texts(record: &Record, key: &str) -> Result<Vec<String>> {
    list(record, key)?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(|| malformed(key))
        })
        .collect()
}

/// `bool(record.get(key))`.
pub fn flag(record: &Record, key: &str) -> bool {
    record.get(key).is_some_and(truthy)
}

pub fn version(record: &Record) -> Result<i64> {
    integer(record, "version")
}

/// `{**record, **changes}`.
pub fn with<const N: usize>(record: &Record, changes: [(&str, Value); N]) -> Record {
    let mut merged = record.clone();
    for (key, value) in changes {
        merged.insert(key.into(), value);
    }
    merged
}

/// `{key: value, ...}`.
pub fn record<const N: usize>(pairs: [(&str, Value); N]) -> Record {
    with(&Record::new(), pairs)
}
