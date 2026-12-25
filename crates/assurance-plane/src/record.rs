//! Reading stored records. v2 indexes dictionaries; a missing or mistyped field there is a
//! crash, and here it is a `StoreError::Json` naming the field.

use adk_assurance::json::truthy;
use adk_assurance_store::{Record, Result, StoreError};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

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

/// `str(Path(path))`: the separators of the system, and nothing that says no more than ".".
pub(crate) fn shown(path: &Path) -> String {
    let parts = path.components().filter(|part| *part != Component::CurDir);
    let path: PathBuf = parts.collect();
    if path.as_os_str().is_empty() {
        return ".".into();
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::shown;
    use std::path::Path;

    #[test]
    fn a_path_is_shown_as_python_shows_it() {
        let separator = std::path::MAIN_SEPARATOR_STR;
        for (path, parts) in [
            ("a/b", &["a", "b"][..]),
            ("./a//b/./c/", &["a", "b", "c"]),
            ("../a", &["..", "a"]),
            ("", &["."]),
            ("./", &["."]),
        ] {
            assert_eq!(shown(Path::new(path)), parts.join(separator), "{path}");
        }
    }
}
