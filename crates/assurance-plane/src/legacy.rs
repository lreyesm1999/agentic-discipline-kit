//! `migration.py`: the import of a 1.x requirement graph as history, and the way back from
//! a changeset. The original file is only read.

use crate::contract::entity_contract;
use crate::plane::Plane;
use crate::record::{field, integer, record, shown, text, texts, version, with};
use crate::requirement_graph::problems;
use crate::{Record, Result, Store};
use adk_assurance::error::require;
use adk_assurance::json::{digest, py_blank};
use serde_json::Value;
use std::path::Path;

fn graph_of(kind: &str) -> &'static str {
    match kind {
        "code" => "code",
        "test" | "evidence" => "evidence",
        "task" => "execution",
        _ => "requirement",
    }
}

/// `import_legacy`: every node becomes a historical entity, and nothing becomes active.
pub fn import_legacy(plane: &mut Plane, path: &Path, dry_run: bool) -> Result<Record> {
    let graph: Value =
        serde_json::from_slice(&std::fs::read(path).map_err(crate::session_file::named(path))?)?;
    let errors = problems(&graph)?;
    require(
        errors.is_empty(),
        "INVALID_LEGACY_GRAPH",
        &errors.join("; "),
    )?;
    let source = crate::measure::resolve(path)?;
    let source: Value = shown(&source).into();
    let source_hash: Value = digest(&graph).into();
    for import in plane.store.list("import")? {
        if field(&import, "source_hash")? == &source_hash {
            return Ok(record([
                ("already_imported", true.into()),
                ("mapping", field(&import, "mapping")?.clone()),
            ]));
        }
    }
    let part = |name: &str| graph[name].as_array().map_or(&[][..], Vec::as_slice);
    let (nodes, edges) = (part("nodes"), part("edges"));
    if dry_run {
        return Ok(record([
            ("dry_run", true.into()),
            ("nodes", nodes.len().into()),
            ("edges", edges.len().into()),
            ("source", source),
            ("writes", vec!["knowledge database"].into()),
            ("original_unchanged", true.into()),
        ]));
    }
    let mapping = plane.store.transaction(|store| {
        let mut mapping = Record::new();
        store.bump()?;
        for node in nodes {
            let kind = node["type"].as_str().unwrap_or_default();
            let payload = record([
                ("id", store.uid("ENT")?.into()),
                ("graph", graph_of(kind).into()),
                ("type", kind.into()),
                ("name", node["id"].clone()),
                ("source_ref", source.clone()),
                ("authority", "historical".into()),
                ("observation", "DECLARED".into()),
                ("confidence", 0.5.into()),
                ("lifecycle", "HISTORICAL".into()),
                ("stale", false.into()),
                ("legacy_id", node["id"].clone()),
                ("legacy_payload", node.clone()),
            ]);
            entity_contract(&payload)?;
            let created = store.put("entity", &payload, None, "local")?;
            let name = node["id"].as_str().unwrap_or_default();
            mapping.insert(name.into(), created["id"].clone());
        }
        for edge in edges {
            let end = |name: &str| text(&mapping, edge[name].as_str().unwrap_or_default());
            let relation = edge["relation"].as_str().unwrap_or_default();
            let id = store.uid("EDGE")?;
            store.connection().execute(
                "INSERT INTO edges VALUES (?,?,?,?)",
                [id.as_str(), end("from")?, end("to")?, relation],
            )?;
        }
        let import = record([
            ("source", source.clone()),
            ("source_hash", source_hash),
            ("mapping", mapping.clone().into()),
            ("disposition", "HISTORICAL_REVIEW_REQUIRED".into()),
        ]);
        store.put("import", &import, None, "local")?;
        Ok(mapping)
    })?;
    Ok(record([
        ("mapping", mapping.into()),
        ("disposition", "HISTORICAL_REVIEW_REQUIRED".into()),
        ("original_unchanged", true.into()),
    ]))
}

fn is_active(entity: &Record) -> Result<bool> {
    Ok(text(entity, "lifecycle")? == "ACTIVE")
}

/// The entity as it is, and what it was before the changeset when it existed.
fn before(store: &Store, id: &str, base: i64) -> Result<(Record, Option<Record>)> {
    let mut history = store.history(id)?;
    let applied = history
        .iter()
        .rfind(|one| one["knowledge_version"] == base + 1)
        .map(|one| one["version"].clone());
    let current = store.get(id, Some("entity"))?;
    require(
        applied.is_some_and(|applied| applied == current["version"]),
        "VERSION_CONFLICT",
        "Entity changed after this changeset",
    )?;
    history.pop();
    let previous = history
        .pop()
        .and_then(|one| one["payload"].as_object().cloned());
    Ok((current, previous))
}

/// `rollback_changeset`: a new revision with the content of before. Later work is never
/// overwritten and retired intent never comes back this way.
pub fn rollback_changeset(plane: &mut Plane, id: &str, reason: &str) -> Result<Record> {
    require(
        !py_blank(reason),
        "REASON_REQUIRED",
        "Rollback requires a reason",
    )?;
    plane.store.transaction(|store| {
        let change = store.get(id, Some("changeset"))?;
        require(
            text(&change, "status")? == "APPLIED",
            "INVALID_CHANGESET",
            "Changeset is not applied",
        )?;
        let base = integer(&change, "base_version")?;
        let mut snapshots = Vec::new();
        for entity in texts(&change, "entities")? {
            snapshots.push(before(store, &entity, base)?);
        }
        store.bump()?;
        for (current, previous) in snapshots {
            let payload = match previous {
                Some(previous) => previous,
                None => with(
                    &current,
                    [
                        ("lifecycle", "HISTORICAL".into()),
                        ("lifecycle_reason", reason.into()),
                    ],
                ),
            };
            require(
                is_active(&current)? || !is_active(&payload)?,
                "RESURRECTION_BLOCKED",
                "Restoring active intent requires explicit replacement review",
            )?;
            let payload = with(&payload, [("id", current["id"].clone())]);
            store.put("entity", &payload, Some(version(&current)?), "local")?;
        }
        for (left, right) in crate::knowledge::edges(store, Some("depends_on"))? {
            let left = store.get(&left, Some("entity"))?;
            let right = store.get(&right, Some("entity"))?;
            require(
                !is_active(&left)? || is_active(&right)?,
                "RETIRED_DEPENDENCY",
                "Rollback would retire knowledge with active dependents",
            )?;
        }
        let undone = with(
            &change,
            [
                ("status", "ROLLED_BACK".into()),
                ("rollback_reason", reason.into()),
            ],
        );
        store.put("changeset", &undone, Some(version(&change)?), "local")
    })
}
