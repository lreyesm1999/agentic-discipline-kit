//! Shared by the store tests: scratch folders, the v2 oracle, the scripted calls that
//! `scripts/assurance_oracle.py` (`run_step`, `snapshot`) also runs, and a snapshot of
//! everything a database reads back.

use adk_assurance_store::{Clock, Ids, Store, StoreError};
use rusqlite::types::ValueRef;
use serde_json::{Map, Number, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static SCRATCH: AtomicU64 = AtomicU64::new(0);

/// A new empty folder under `base` (default: the system temporary folder).
pub fn scratch_in(base: &Path, label: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let folder = base.join(format!(
        "adk-store-{label}-{}-{stamp}-{}",
        std::process::id(),
        SCRATCH.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&folder).expect("scratch folder");
    folder
}

pub fn scratch(label: &str) -> PathBuf {
    scratch_in(&std::env::temp_dir(), label)
}

/// The folder both runtimes can open: `ADK_STORE_SHARED_DIR`, else the temporary folder.
pub fn shared(label: &str) -> PathBuf {
    let base = std::env::var("ADK_STORE_SHARED_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    scratch_in(&base, label)
}

/// A path as the oracle's Python sees it. `ADK_ORACLE_PATH_MAP=/mnt/c/=C:/` rewrites the
/// prefix, for a Windows Python driven from WSL.
pub fn oracle_path(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    match std::env::var("ADK_ORACLE_PATH_MAP") {
        Ok(map) => match map.split_once('=') {
            Some((from, to)) if text.starts_with(from) => format!("{to}{}", &text[from.len()..]),
            _ => text,
        },
        Err(_) => text,
    }
}

/// The last version of v2, which `xtask oracle` takes from the history of the repository, as
/// the interpreter sees it.
fn oracle_root() -> String {
    std::env::var("ADK_ORACLE_ROOT")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../.oracle").into())
}

/// Runs `scripts/assurance_oracle.py` of v2 once over `requests` (`ADK_ORACLE_PYTHON`,
/// `ADK_ORACLE_ROOT`). An oracle that cannot run fails the calling test.
pub fn oracle(requests: &[Value]) -> Vec<Value> {
    let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
    let script = format!("{}/scripts/assurance_oracle.py", oracle_root());
    let mut child = Command::new(&python)
        .arg(&script)
        .env("PYTHONPATH", format!("{}/src", oracle_root()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("cannot start the v2 oracle `{python} {script}`: {e}"));
    let input = serde_json::to_vec(requests).expect("requests serialise");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(&input)
        .expect("send requests");
    let output = child.wait_with_output().expect("oracle finishes");
    assert!(
        output.status.success(),
        "oracle failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Vec<Value> = serde_json::from_slice(&output.stdout).expect("oracle answers JSON");
    assert_eq!(answers.len(), requests.len(), "one answer per request");
    answers
}

pub fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The oracle's `deterministic_store`: `start + n * step` and `prefix-<n as 32 hex>`.
pub fn deterministic(start: f64, step: f64) -> (Clock, Ids) {
    let mut ticks = 0u64;
    let mut ids = 0u64;
    (
        Box::new(move || {
            let now = start + (ticks as f64) * step;
            ticks += 1;
            now
        }),
        Box::new(move |prefix: &str| {
            let id = format!("{prefix}-{ids:032x}");
            ids += 1;
            id
        }),
    )
}

pub fn open_deterministic(path: &Path, start: f64, step: f64) -> Store {
    let (clock, ids) = deterministic(start, step);
    Store::open_with(path, true, Some(clock), Some(ids)).expect("store opens")
}

fn code(error: &StoreError) -> String {
    match error {
        StoreError::Control(error) => error.code.to_string(),
        StoreError::Sqlite(_) => "SQLITE".into(),
        StoreError::Json(error) => format!("JSON: {error}"),
        StoreError::Io(error) => format!("IO: {error}"),
    }
}

fn outcome(result: Result<Value, StoreError>) -> Value {
    let mut map = Map::new();
    match result {
        Ok(value) => map.insert("ok".into(), value),
        Err(error) => map.insert("error".into(), Value::from(code(&error))),
    };
    Value::Object(map)
}

fn records(list: Vec<Map<String, Value>>) -> Value {
    Value::Array(list.into_iter().map(Value::Object).collect())
}

fn optional_text(step: &Value, key: &str) -> Option<String> {
    step.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn object(step: &Value, key: &str) -> Map<String, Value> {
    step.get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

/// The oracle's `run_step`.
pub fn run_step(store: &mut Store, step: &Value) -> Value {
    let text = |key: &str| optional_text(step, key).unwrap_or_default();
    match step["do"].as_str().expect("step kind") {
        "tx" => {
            let mut results = Vec::new();
            let fail = step["fail"].as_bool().unwrap_or(false);
            let inner = step["steps"].as_array().cloned().unwrap_or_default();
            let outcome = store.transaction(|store| {
                for inner in &inner {
                    results.push(run_step(store, inner));
                }
                if fail {
                    Err(adk_assurance::ControlError::new("ROLLED_BACK", "scripted").into())
                } else {
                    Ok(())
                }
            });
            let mut map = Map::new();
            match outcome {
                Ok(()) => {
                    map.insert("ok".into(), Value::Array(results));
                }
                Err(error) => {
                    map.insert("error".into(), Value::from(code(&error)));
                    map.insert("steps".into(), Value::Array(results));
                }
            }
            Value::Object(map)
        }
        "put" => outcome(
            store
                .put(
                    &text("kind"),
                    &object(step, "data"),
                    step["expected"].as_i64(),
                    &text("actor"),
                )
                .map(Value::Object),
        ),
        "event" => outcome(
            store
                .event(&text("actor"), &text("action"), &object(step, "data"))
                .map(|()| Value::Null),
        ),
        "bump" => outcome(store.bump().map(Value::from)),
        "get" => outcome(
            store
                .get(&text("id"), optional_text(step, "kind").as_deref())
                .map(Value::Object),
        ),
        "list" => outcome(store.list(&text("kind")).map(records)),
        "history" => outcome(store.history(&text("id")).map(records)),
        "entities_at" => outcome(
            store
                .entities_at(step["version"].as_i64().expect("version"))
                .map(records),
        ),
        "timeline" => outcome(
            store
                .timeline(
                    optional_text(step, "id").as_deref(),
                    step["limit"].as_i64().expect("limit"),
                )
                .map(records),
        ),
        "audit" => outcome(store.audit().map(|audit| audit.to_json())),
        "knowledge_version" => outcome(store.knowledge_version().map(Value::from)),
        other => panic!("unknown step {other}"),
    }
}

fn cell(value: ValueRef<'_>) -> Value {
    match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => Value::from(number),
        ValueRef::Real(number) => Number::from_f64(number).map_or(Value::Null, Value::Number),
        ValueRef::Text(bytes) => Value::from(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(_) => panic!("no blobs in the v2 schema"),
    }
}

/// `dict(row)` for every row of `sql`.
pub fn rows(store: &Store, sql: &str) -> Vec<Value> {
    let mut statement = store.connection().prepare(sql).expect("query");
    let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
    let mut cursor = statement.query([]).expect("rows");
    let mut out = Vec::new();
    while let Some(row) = cursor.next().expect("row") {
        let mut map = Map::new();
        for (index, name) in names.iter().enumerate() {
            map.insert(name.clone(), cell(row.get_ref(index).expect("cell")));
        }
        out.push(Value::Object(map));
    }
    out
}

fn column(store: &Store, sql: &str, name: &str) -> Vec<String> {
    rows(store, sql)
        .into_iter()
        .map(|row| row[name].as_str().expect("text").to_owned())
        .collect()
}

/// The actors the generated scripts use; the snapshot filters the timeline by each.
pub const ACTORS: [&str; 3] = ["local", "agent", "E1"];

/// The oracle's `snapshot`.
pub fn snapshot(store: &Store) -> Value {
    let ids = column(store, "SELECT id FROM records ORDER BY id", "id");
    let kinds = column(
        store,
        "SELECT DISTINCT kind FROM records ORDER BY kind",
        "kind",
    );
    let knowledge = store.knowledge_version().expect("knowledge version");
    let mut tables = Map::new();
    for table in ["meta", "records", "revisions", "events", "search"] {
        tables.insert(
            table.into(),
            Value::Array(rows(
                store,
                &format!("SELECT * FROM {table} ORDER BY rowid"),
            )),
        );
    }
    let mut map = Map::new();
    map.insert("schema_version".into(), Value::from(store.schema_version()));
    map.insert("knowledge_version".into(), Value::from(knowledge));
    map.insert(
        "audit".into(),
        outcome(store.audit().map(|audit| audit.to_json())),
    );
    map.insert(
        "records".into(),
        Value::Array(
            ids.iter()
                .map(|id| Value::Object(store.get(id, None).expect("get")))
                .collect(),
        ),
    );
    map.insert(
        "history".into(),
        Value::Array(
            ids.iter()
                .map(|id| records(store.history(id).expect("history")))
                .collect(),
        ),
    );
    map.insert(
        "lists".into(),
        Value::Array(
            kinds
                .iter()
                .map(|kind| records(store.list(kind).expect("list")))
                .collect(),
        ),
    );
    map.insert(
        "entities_at".into(),
        Value::Array(
            (0..=knowledge)
                .map(|version| records(store.entities_at(version).expect("entities")))
                .collect(),
        ),
    );
    map.insert(
        "timeline".into(),
        records(store.timeline(None, 1000).expect("timeline")),
    );
    map.insert(
        "by_actor".into(),
        Value::Array(
            ACTORS
                .iter()
                .map(|actor| records(store.timeline(Some(actor), 1000).expect("timeline")))
                .collect(),
        ),
    );
    map.insert("tables".into(), Value::Object(tables));
    Value::Object(map)
}
