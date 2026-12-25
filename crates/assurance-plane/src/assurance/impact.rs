//! `impact.py`: what recorded links say a change reaches. Nothing is inferred beyond them.

use crate::knowledge;
use crate::record::{flag, record, text};
use adk_assurance_store::{Record, Result, Store};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

fn is(entity: &Record, key: &str, value: &str) -> bool {
    entity.get(key).and_then(Value::as_str) == Some(value)
}

/// `reached(plane, paths)`, three links deep.
pub fn reached(store: &Store, paths: &[String]) -> Result<Record> {
    let wanted: BTreeSet<&str> = paths.iter().map(String::as_str).collect();
    let mut dependents: BTreeMap<String, Record> = BTreeMap::new();
    let mut symbols = BTreeSet::new();
    for entity in store.list("entity")? {
        let source = text(&entity, "source_ref")?;
        if !wanted.contains(source) {
            continue;
        }
        if is(&entity, "type", "symbol") && !flag(&entity, "stale") {
            symbols.insert(format!("{source}::{}", text(&entity, "name")?));
        }
        if is(&entity, "type", "file") {
            for other in knowledge::impact(store, text(&entity, "id")?, "in", 3)? {
                if is(&other, "lifecycle", "ACTIVE") && !flag(&other, "stale") {
                    dependents.insert(text(&other, "id")?.to_owned(), other);
                }
            }
        }
    }
    let mut requirements = Vec::new();
    let mut files = BTreeSet::new();
    for (id, entity) in &dependents {
        if is(entity, "graph", "requirement") {
            requirements.push(id.clone());
        }
        let source = text(entity, "source_ref")?;
        if is(entity, "type", "file") && !wanted.contains(source) {
            files.insert(source.to_owned());
        }
    }
    let sorted = |set: BTreeSet<String>| Value::from(set.into_iter().collect::<Vec<_>>());
    Ok(record([
        ("changed_paths", paths.to_vec().into()),
        ("observed_symbols", sorted(symbols)),
        ("dependent_requirements", requirements.into()),
        ("dependent_paths", sorted(files)),
        (
            "resolution",
            "recorded links between measured files, symbols and requirements".into(),
        ),
        (
            "unresolved",
            "cross-language call graphs and runtime reachability remain UNKNOWN".into(),
        ),
    ]))
}
