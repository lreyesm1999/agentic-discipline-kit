//! `intelligence.py`: the optional Agentic Intelligence handoff for one task.

use crate::measure::is_link;
use adk_assurance::json::{encode, object, sha256_hex, truthy};
use serde_json::{Map, Value};
use std::path::Path;

const GLOBAL_BLOCKER_CODES: [&str; 3] = ["missing_core_type", "missing_research", "discovery_gap"];
const MAX_BYTES: u64 = 2_000_000;

/// `intelligence_snapshot`'s answer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snapshot {
    pub reasons: Vec<Value>,
    pub constraints: Vec<Value>,
    pub binding: Option<String>,
}

impl Snapshot {
    pub fn to_json(&self) -> Value {
        object([
            ("reasons", self.reasons.clone().into()),
            ("constraints", self.constraints.clone().into()),
            ("binding", self.binding.clone().into()),
        ])
    }

    /// Whether v2 adds this handoff to a binding or a context.
    pub fn is_present(&self) -> bool {
        self.binding.is_some() || !self.reasons.is_empty()
    }

    fn invalid(detail: String) -> Self {
        Snapshot {
            reasons: vec![object([
                ("type", "intelligence_invalid".into()),
                ("detail", detail.into()),
            ])],
            ..Snapshot::default()
        }
    }
}

/// `json.dumps(value, sort_keys=True)`, with Python's default `", "` and `": "`.
fn dumps(value: &Value, out: &mut String) {
    match value {
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                dumps(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&encode(&Value::from(key.as_str())));
                out.push_str(": ");
                dumps(&map[key], out);
            }
            out.push('}');
        }
        scalar => out.push_str(&encode(scalar)),
    }
}

/// `str.splitlines()`: the line boundaries Python recognises.
fn python_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split([
        '\n', '\r', '\u{0b}', '\u{0c}', '\u{1c}', '\u{1d}', '\u{1e}', '\u{85}', '\u{2028}',
        '\u{2029}',
    ])
}

fn read(directory: &Path, name: &str, refusal: &str) -> Result<String, String> {
    let path = directory.join(name);
    let size = std::fs::metadata(&path)
        .ok()
        .filter(|data| data.is_file())
        .map(|data| data.len());
    if is_link(&path) || size.is_none_or(|size| size > MAX_BYTES) {
        return Err(refusal.to_owned());
    }
    std::fs::read_to_string(&path).map_err(|error| error.to_string())
}

fn read_json(directory: &Path, name: &str) -> Result<Value, String> {
    let text = read(
        directory,
        name,
        &format!("Invalid handoff artifact: {name}"),
    )?;
    serde_json::from_str(&text).map_err(|error| error.to_string())
}

fn blocker(row: &Map<String, Value>) -> Value {
    object([
        ("type", "intelligence_blocker".into()),
        ("code", row["code"].clone()),
        ("id", row["id"].clone()),
    ])
}

fn load(directory: &Path, task_id: &str) -> Result<Snapshot, String> {
    let readiness = read_json(directory, "readiness.json")?;
    let ready = readiness.get("ready").and_then(Value::as_bool);
    let rows = readiness.get("blockers").and_then(Value::as_array);
    let (Some(ready), Some(rows)) = (ready, rows) else {
        return Err("Invalid readiness report".into());
    };
    if ready != rows.is_empty() {
        return Err("Invalid readiness report".into());
    }
    let mut blockers = Vec::new();
    for row in rows {
        match row.as_object() {
            Some(row)
                if row.get("code").is_some_and(Value::is_string)
                    && row.get("id").is_some_and(Value::is_string) =>
            {
                blockers.push(row);
            }
            _ => return Err("Invalid readiness blocker".into()),
        }
    }
    let id = |row: &Map<String, Value>| row["id"].as_str().unwrap_or_default().to_owned();
    let mut reasons: Vec<Value> = blockers
        .iter()
        .filter(|row| {
            id(row) == task_id
                || row["code"]
                    .as_str()
                    .is_some_and(|code| GLOBAL_BLOCKER_CODES.contains(&code))
        })
        .map(|row| blocker(row))
        .collect();
    let context = read_json(directory, "latest-context.json")?;
    let Some(items) = context.get("items").and_then(Value::as_array) else {
        return Err("Invalid task context".into());
    };
    if context.get("root_id").and_then(Value::as_str) != Some(task_id) {
        return Err("Handoff context belongs to a different task".into());
    }
    let mut included = Vec::new();
    for item in items {
        match item
            .get("node")
            .and_then(|node| node.as_object()?.get("id"))
        {
            Some(Value::String(id)) => included.push(id.as_str()),
            // v2 collects the ids in a set, which cannot hold these: the file is malformed.
            Some(Value::Array(_)) => return Err("unhashable type: 'list'".into()),
            Some(Value::Object(_)) => return Err("unhashable type: 'dict'".into()),
            _ => {}
        }
    }
    reasons.extend(
        blockers
            .iter()
            .filter(|row| {
                id(row) != task_id && id(row).split(',').any(|part| included.contains(&part))
            })
            .map(|row| blocker(row)),
    );
    let mut constraints = Vec::new();
    let text = read(
        directory,
        "executable-constraints.jsonl",
        "Invalid executable constraints artifact",
    )?;
    for line in python_lines(&text) {
        if adk_assurance::json::py_blank(line) {
            continue;
        }
        let row: Value = serde_json::from_str(line).map_err(|error| error.to_string())?;
        let Some(name) = row.get("id").and_then(Value::as_str) else {
            return Err("Invalid executable constraint row".into());
        };
        if included.contains(&name) && row.get("severity") == Some(&Value::from("mandatory")) {
            if row.get("normative") != Some(&Value::Bool(true)) {
                reasons.push(object([
                    ("type", "intelligence_constraint_unapproved".into()),
                    ("id", name.into()),
                ]));
            }
            constraints.push(row);
        }
    }
    let mut encoded = String::new();
    dumps(
        &object([
            ("reasons", reasons.clone().into()),
            ("constraints", constraints.clone().into()),
        ]),
        &mut encoded,
    );
    Ok(Snapshot {
        reasons,
        constraints,
        binding: Some(sha256_hex(encoded.as_bytes())),
    })
}

/// `intelligence_snapshot(root, task_id)`. The refusals v2 words itself are the same text;
/// the detail of a malformed JSON file comes from the parser, so it differs from Python's.
pub fn snapshot(root: &Path, task_id: &str) -> Snapshot {
    let directory = root.join(".agentic").join("intelligence");
    if !directory.exists() {
        return Snapshot::default();
    }
    if is_link(&directory) || !directory.is_dir() {
        return Snapshot::invalid("handoff directory".into());
    }
    load(&directory, task_id).unwrap_or_else(Snapshot::invalid)
}

/// Ids of the constraints an approved plan must mention.
pub fn normative(snapshot: &Snapshot) -> Vec<String> {
    snapshot
        .constraints
        .iter()
        .filter(|row| row.get("normative") == Some(&Value::Bool(true)))
        .filter_map(|row| row.get("id").filter(|id| truthy(id))?.as_str())
        .map(str::to_owned)
        .collect()
}
