//! `requirements.py`: the graph from requirements to evidence.

use crate::Validate;
use crate::error::{GateError, Result};
use crate::files;
use crate::json::{Json, repr, show};
use crate::text;
use adk_assurance::json::py_eq;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

/// The kinds of node each relation may join.
fn relation(name: &str) -> Option<[&'static [&'static str]; 2]> {
    const ANY: &[&str] = &[
        "requirement",
        "spec",
        "acceptance",
        "task",
        "test",
        "code",
        "evidence",
    ];
    Some(match name {
        "specified_by" => [&["requirement"], &["spec"]],
        "verified_by" => [
            &["requirement", "spec", "acceptance"],
            &["acceptance", "test"],
        ],
        "planned_by" => [&["requirement", "spec", "acceptance"], &["task"]],
        "implemented_by" => [&["requirement", "spec", "acceptance", "task"], &["code"]],
        "evidenced_by" => [
            &["requirement", "spec", "acceptance", "task", "test", "code"],
            &["evidence"],
        ],
        "depends_on" => [ANY, ANY],
        _ => return None,
    })
}

fn type_error(message: &str) -> GateError {
    GateError::Crash(format!("TypeError: {message}"))
}

/// `value in container` for a set or the keys of a dictionary, which raises for a value
/// that has no hash.
fn hashable(value: Option<&Value>) -> Result<Option<&str>> {
    match value {
        Some(value @ (Value::Array(_) | Value::Object(_))) => Err(type_error(&format!(
            "unhashable type: '{}'",
            Json::from(value).type_name()
        ))),
        value => Ok(value.and_then(Value::as_str)),
    }
}

fn in_set(value: Option<&Value>, set: &[&str]) -> Result<bool> {
    Ok(hashable(value)?.is_some_and(|text| set.contains(&text)))
}

type Nodes<'a> = Map<String, Value>;

fn known<'a>(nodes: &'a Nodes, value: Option<&Value>) -> Result<Option<(&'a String, &'a Value)>> {
    Ok(hashable(value)?.and_then(|id| nodes.get_key_value(id)))
}

fn equal(left: Option<&Value>, right: Option<&Value>) -> bool {
    py_eq(left.unwrap_or(&Value::Null), right.unwrap_or(&Value::Null))
}

pub fn validate_requirement_graph(
    graph: &Value,
    base_path: Option<&Path>,
    complete: bool,
    validate: Validate<'_>,
) -> Result<Vec<String>> {
    let mut errors = validate(graph, "requirement-graph.schema.json")?;
    let empty = Value::Array(Vec::new());
    let raw = |key: &str| graph.get(key).unwrap_or(&empty);
    let (Value::Array(raw_nodes), Value::Array(raw_edges)) = (raw("nodes"), raw("edges")) else {
        return Ok(errors);
    };

    let mut nodes = Nodes::new();
    for (index, node) in raw_nodes.iter().enumerate() {
        let Some(id) = node.get("id").and_then(Value::as_str) else {
            continue;
        };
        if nodes.contains_key(id) {
            errors.push(format!(
                "nodes.{index}.id: duplicate node id {}",
                text::repr(id)
            ));
            continue;
        }
        nodes.insert(id.to_owned(), node.clone());
        if let (Some(base), Some(path)) = (base_path, node.get("path").and_then(Value::as_str))
            && !files::is_file(&files::path(&files::show(&base.join(path))))?
        {
            errors.push(format!("nodes.{index}.path: file not found: {path}"));
        }
    }

    let shown = |value: Option<&Value>| repr(value.unwrap_or(&Value::Null));
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for (index, edge) in raw_edges.iter().enumerate() {
        if !edge.is_object() {
            continue;
        }
        let (source, target) = (edge.get("from"), edge.get("to"));
        let from = known(&nodes, source)?;
        if from.is_none() {
            errors.push(format!(
                "edges.{index}.from: unknown node {}",
                shown(source)
            ));
        }
        let to = known(&nodes, target)?;
        if to.is_none() {
            errors.push(format!("edges.{index}.to: unknown node {}", shown(target)));
        }
        if equal(source, target) {
            errors.push(format!("edges.{index}: self-reference is not allowed"));
        }
        let (Some((from, source)), Some((to, target))) = (from, to) else {
            continue;
        };
        let Some(name) = hashable(edge.get("relation"))? else {
            continue;
        };
        let Some([sources, targets]) = relation(name) else {
            continue;
        };
        let (source, target) = (source.get("type"), target.get("type"));
        if !in_set(source, sources)? || !in_set(target, targets)? {
            let shown = |kind: Option<&Value>| show(kind.unwrap_or(&Value::Null));
            errors.push(format!(
                "edges.{index}: {name} cannot connect {} to {}",
                shown(source),
                shown(target)
            ));
        } else if name != "depends_on" {
            next.entry(from).or_default().push(to);
        }
    }

    if complete {
        let kind = |id: &str| nodes[id].get("type").and_then(Value::as_str);
        for id in nodes.keys().filter(|id| kind(id) == Some("requirement")) {
            let mut visited = HashSet::from([id.as_str()]);
            let mut queue = VecDeque::from([id.as_str()]);
            let mut reaches_evidence = false;
            while let Some(current) = queue.pop_front() {
                if kind(current) == Some("evidence") {
                    reaches_evidence = true;
                    break;
                }
                let targets = next.get(current).into_iter().flatten().copied();
                queue.extend(targets.filter(|target| visited.insert(target)));
            }
            if !reaches_evidence {
                errors.push(format!(
                    "requirements.{id}: no traceability path reaches evidence"
                ));
            }
        }
    }
    Ok(errors)
}

/// The items `for item in graph.get(key, [])` sees that may be objects.
fn iterated<'a>(graph: &'a Value, key: &str) -> Result<&'a [Value]> {
    match graph.get(key) {
        Some(Value::Array(items)) => Ok(items),
        // Characters and keys: never an object.
        None | Some(Value::String(_) | Value::Object(_)) => Ok(&[]),
        Some(other) => Err(type_error(&format!(
            "'{}' object is not iterable",
            Json::from(other).type_name()
        ))),
    }
}

pub fn orphan_requirements(graph: &Value) -> Result<Vec<String>> {
    let mut nodes = Nodes::new();
    for node in iterated(graph, "nodes")? {
        if let Some(id) = node.get("id").and_then(Value::as_str) {
            nodes.insert(id.to_owned(), node.clone());
        }
    }
    let mut traced = HashSet::new();
    for edge in iterated(graph, "edges")? {
        let field = |key: &str| edge.get(key).and_then(Value::as_str);
        let (Some(source), Some(target), Some(name)) =
            (field("from"), field("to"), field("relation"))
        else {
            continue;
        };
        let (Some(from), Some(to), Some([sources, targets])) =
            (nodes.get(source), nodes.get(target), relation(name))
        else {
            continue;
        };
        if in_set(from.get("type"), sources)? && in_set(to.get("type"), targets)? {
            traced.insert(source.to_owned());
        }
    }
    Ok(nodes
        .iter()
        .filter(|(id, node)| {
            node.get("type").and_then(Value::as_str) == Some("requirement") && !traced.contains(*id)
        })
        .map(|(id, _)| id.clone())
        .collect())
}
