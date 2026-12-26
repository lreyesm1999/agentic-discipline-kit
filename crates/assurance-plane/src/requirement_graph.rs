//! `requirements.validate_requirement_graph` as the import of a 1.x graph uses it: without
//! looking for the files of the nodes, and without asking for complete traceability.
//!
//! Where a wrong type makes Python stop with a crash (a document that is not an object, an
//! identifier or a relation that is a list), the violations are the answer here.

use crate::schema::described;
use crate::{Record, Result};
use adk_assurance::json::{py_eq, py_repr, py_str};
use serde_json::Value;

const SCHEMA: &str = include_str!("../../../schemas/requirement-graph.schema.json");

/// `RELATION_TYPES`: what each relation may connect.
fn ends(relation: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    const ANY: [&str; 7] = [
        "requirement",
        "spec",
        "acceptance",
        "task",
        "test",
        "code",
        "evidence",
    ];
    Some(match relation {
        "specified_by" => (&["requirement"], &["spec"]),
        "verified_by" => (
            &["requirement", "spec", "acceptance"],
            &["acceptance", "test"],
        ),
        "planned_by" => (&["requirement", "spec", "acceptance"], &["task"]),
        "implemented_by" => (&["requirement", "spec", "acceptance", "task"], &["code"]),
        "evidenced_by" => (
            &["requirement", "spec", "acceptance", "task", "test", "code"],
            &["evidence"],
        ),
        "depends_on" => (&ANY, &ANY),
        _ => return None,
    })
}

/// What is wrong with a requirement graph, in Python's words and order.
pub fn problems(graph: &Value) -> Result<Vec<String>> {
    let mut errors = described(&serde_json::from_str(SCHEMA)?, graph);
    let empty = Value::Array(Vec::new());
    let part = |name: &str| graph.get(name).unwrap_or(&empty).as_array();
    let (Some(raw_nodes), Some(raw_edges)) = (part("nodes"), part("edges")) else {
        return Ok(errors);
    };
    let mut nodes = Record::new();
    for (index, node) in raw_nodes.iter().enumerate() {
        let Some(id) = node.get("id").and_then(Value::as_str) else {
            continue;
        };
        if nodes.contains_key(id) {
            let shown = py_repr(&id.into());
            errors.push(format!("nodes.{index}.id: duplicate node id {shown}"));
        } else {
            nodes.insert(id.into(), node.clone());
        }
    }
    for (index, edge) in raw_edges.iter().enumerate() {
        if !edge.is_object() {
            continue;
        }
        let end = |name: &str| edge.get(name).unwrap_or(&Value::Null);
        let node = |end: &Value| end.as_str().and_then(|id| nodes.get(id));
        let (source, target) = (end("from"), end("to"));
        for (name, end) in [("from", source), ("to", target)] {
            if node(end).is_none() {
                let shown = py_repr(end);
                errors.push(format!("edges.{index}.{name}: unknown node {shown}"));
            }
        }
        if py_eq(source, target) {
            errors.push(format!("edges.{index}: self-reference is not allowed"));
        }
        let relation = end("relation").as_str().unwrap_or_default();
        let (Some(from), Some(to), Some((sources, targets))) =
            (node(source), node(target), ends(relation))
        else {
            continue;
        };
        let kind = |node: &Value| node.get("type").cloned().unwrap_or_default();
        let (from, to) = (kind(from), kind(to));
        let allowed =
            |kind: &Value, kinds: &[&str]| kind.as_str().is_some_and(|k| kinds.contains(&k));
        if !allowed(&from, sources) || !allowed(&to, targets) {
            errors.push(format!(
                "edges.{index}: {relation} cannot connect {} to {}",
                py_str(&from),
                py_str(&to)
            ));
        }
    }
    Ok(errors)
}
