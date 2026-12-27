//! Scratch projects, the v2 oracle and the scripted calls that
//! `scripts/assurance_plane_oracle.py` (`Script`) also runs.

use crate::command_line;
use crate::host::OracleHost;
use adk_assurance::json::{digest, encode, sha256_hex};
use adk_assurance::mcp::Session;
use adk_assurance_plane::adopt::adopt_with;
use adk_assurance_plane::assurance::compiler::Phase;
use adk_assurance_plane::assurance::registry::Registry;
use adk_assurance_plane::assurance::{migration, service};
use adk_assurance_plane::gate::run_gate;
use adk_assurance_plane::knowledge::{self, Query};
use adk_assurance_plane::plane::{audit_plan, parallel_safety};
use adk_assurance_plane::record::{list, text, version, with};
use adk_assurance_plane::{Plane, Record, Result, Store, StoreError};
use adk_assurance_plane::{api, discovery};
use adk_assurance_plane::{intelligence, measure, verification, workspaces};
use adk_assurance_store::{Clock, Ids};
use rusqlite::types::ValueRef;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

static SCRATCH: AtomicU64 = AtomicU64::new(0);

/// A folder removed when the test ends well, and kept to look at when it does not.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(label: &str) -> Scratch {
        let folder = std::env::temp_dir().join(format!(
            "adk-plane-{label}-{}-{}",
            std::process::id(),
            SCRATCH.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&folder).expect("scratch folder");
        Scratch(measure::resolve(&folder).expect("scratch path"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

pub fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The last version of v2, which `xtask oracle` takes from the history of the repository, as
/// the interpreter sees it.
pub fn oracle_root() -> String {
    std::env::var("ADK_ORACLE_ROOT")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../.oracle").into())
}

/// Where Python finds v2. What 3.0 corrects on purpose is corrected in v2 too, in the one
/// file of the first folder.
pub fn oracle_path() -> std::ffi::OsString {
    let corrected = concat!(env!("CARGO_MANIFEST_DIR"), "/../project/tests/corrected");
    let corrected = adk_assurance_plane::measure::resolve(Path::new(corrected));
    let path = [
        corrected.expect("a folder"),
        Path::new(&oracle_root()).join("src"),
    ];
    std::env::join_paths(path).expect("a path")
}

pub fn oracle(requests: &[Value]) -> Vec<Value> {
    let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
    let script = format!("{}/scripts/assurance_oracle.py", oracle_root());
    let mut child = Command::new(&python)
        .arg(&script)
        .env("PYTHONPATH", oracle_path())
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

/// `World` of the oracle.
pub struct World {
    now: Mutex<f64>,
    ids: AtomicU64,
    tokens: AtomicU64,
    verifier_seconds: Mutex<f64>,
    /// What a preflight answers; without one the real preflight runs.
    flight: Mutex<Option<Record>>,
}

/// `READY` of the oracle.
fn ready() -> Record {
    let flight = json!({
        "mode": "FULL",
        "reason": "every requirement is met; the full workflow is available",
        "requirements": [{"requirement": "git", "status": "PASS", "detail": "working tree"}],
        "safe_to_proceed": true,
        "status": "PASS",
    });
    flight.as_object().expect("an object").clone()
}

impl World {
    fn uid(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{:032x}",
            self.ids.fetch_add(1, Ordering::SeqCst) + 1
        )
    }

    fn now(&self) -> f64 {
        *self.now.lock().expect("clock")
    }

    pub fn flight(&self) -> Option<Record> {
        self.flight.lock().expect("a flight").clone()
    }

    /// The identifiers that another process has gone on counting.
    pub fn counted(&self, ids: u64) {
        self.ids.store(ids, Ordering::SeqCst);
    }

    pub fn sources(self: &Arc<World>) -> (Clock, Ids) {
        let (clock, ids) = (self.clone(), self.clone());
        (
            Box::new(move || clock.now()),
            Box::new(move |prefix: &str| ids.uid(prefix)),
        )
    }

    pub fn pass(&self, seconds: f64) {
        *self.now.lock().expect("clock") += seconds;
    }

    /// What `open` needs to go on from here, so much later.
    pub fn advanced(&self, seconds: f64) -> Value {
        json!({"now": self.now() + seconds, "ids": self.ids.load(Ordering::SeqCst)})
    }
}

pub fn open(root: &Path, seeded: &Value) -> (Plane, Arc<World>) {
    let world = Arc::new(World {
        now: Mutex::new(seeded["now"].as_f64().expect("clock")),
        ids: AtomicU64::new(seeded["ids"].as_u64().expect("ids")),
        tokens: AtomicU64::new(0),
        verifier_seconds: Mutex::new(0.25),
        flight: Mutex::new(Some(ready())),
    });
    let mut plane = open_in(root, &world).expect("the adopted project opens");
    plane.host = Some(OracleHost::new(world.clone()));
    (plane, world)
}

/// Another connection to the project, in the same world.
pub fn open_in(root: &Path, world: &Arc<World>) -> Result<Plane> {
    let (clock, ids) = world.sources();
    let tokens = world.clone();
    let tokens = Box::new(move || {
        let count = tokens.tokens.fetch_add(1, Ordering::SeqCst) + 1;
        Ok(format!("session-{count}"))
    });
    let mut plane = Plane::open_with(root, Some(clock), Some(ids), Some(tokens))?;
    let timed = world.clone();
    plane.gate = Box::new(move |command, folder, limit| {
        let mut result = run_gate(command, folder, limit);
        result.duration_seconds = *timed.verifier_seconds.lock().expect("seconds");
        *timed.now.lock().expect("clock") += result.duration_seconds;
        result
    });
    Ok(plane)
}

/// Replaces every `{"$ref": [step, key, ...]}` by what that step answered.
pub fn resolve(value: &Value, results: &[Value]) -> Value {
    match value {
        Value::Object(map) => match map.get("$ref").and_then(Value::as_array) {
            Some(path) => {
                let step = path[0].as_u64().expect("step") as usize;
                let mut found = results.get(step).and_then(|result| result.get("ok"));
                for key in &path[1..] {
                    found = found.and_then(|found| match key {
                        Value::String(key) => found.get(key),
                        key => found.get(key.as_u64()? as usize),
                    });
                }
                match found {
                    None | Some(Value::Null) => "missing".into(),
                    Some(found) => found.clone(),
                }
            }
            None => map
                .iter()
                .map(|(key, item)| (key.clone(), resolve(item, results)))
                .collect::<Record>()
                .into(),
        },
        Value::Array(items) => items.iter().map(|item| resolve(item, results)).collect(),
        scalar => scalar.clone(),
    }
}

struct Step<'a>(&'a Value);

impl Step<'_> {
    fn text(&self, key: &str) -> &str {
        self.0[key].as_str().unwrap_or_default()
    }

    fn number(&self, key: &str) -> i64 {
        self.0[key].as_i64().expect("a whole number")
    }

    fn texts(&self, key: &str) -> Vec<String> {
        let items = self.0[key].as_array().expect("a list");
        let text = |item: &Value| item.as_str().expect("text").to_owned();
        items.iter().map(text).collect()
    }

    fn scope(&self) -> Option<Vec<String>> {
        (!self.0["scope"].is_null()).then(|| self.texts("scope"))
    }

    fn data(&self, key: &str) -> Record {
        self.0[key].as_object().expect("an object").clone()
    }
}

fn put(store: &mut Store, step: &Step) -> Result<Record> {
    let kind = step.text("kind");
    let mut data = step.data("data");
    store.transaction(|store| {
        let mut expected = None;
        if step.0["merge"] == true {
            let current = store.get(text(&data, "id")?, Some(kind))?;
            expected = Some(version(&current)?);
            let mut merged = current;
            merged.extend(std::mem::take(&mut data));
            data = merged;
        }
        store.put(kind, &data, expected, "local")
    })
}

fn evidence(plane: &mut Plane, world: &World, step: &Step) -> Result<Record> {
    let task = plane.store.get(step.text("task"), Some("task"))?;
    let verifier = &list(&task, "verification")?[step.number("verifier") as usize];
    let binding = verification::binding(&plane.env, &plane.store, &task)?;
    let folder = plane.env.directory.join("evidence");
    plane.store.transaction(|store| {
        let id = world.uid("EVD");
        std::fs::create_dir_all(&folder)?;
        let output = format!(
            "{{\"exit_code\": {}, \"result\": {}}}",
            encode(&step.0["exit_code"]),
            encode(&step.0["result"])
        );
        std::fs::write(folder.join(format!("{id}.json")), &output)?;
        let record = with(
            &Record::new(),
            [
                ("id", id.into()),
                ("task_id", task["id"].clone()),
                ("verifier", digest(verifier).into()),
                ("acceptance", verifier["acceptance"].clone()),
                ("result", step.0["result"].clone()),
                ("stale", false.into()),
                ("binding", binding),
                ("artifact_hash", sha256_hex(output.as_bytes()).into()),
                ("exit_code", step.0["exit_code"].clone()),
                ("finished_at", world.now().into()),
            ],
        );
        store.put("evidence", &record, None, "local")
    })
}

#[cfg(unix)]
pub fn symlink(target: &str, path: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, path)
}

#[cfg(windows)]
pub fn symlink(target: &str, path: &Path) -> std::io::Result<()> {
    let target = target.replace('/', "\\");
    // Windows has a separate kind of link for folders.
    if path.with_file_name(&target).is_dir() {
        return std::os::windows::fs::symlink_dir(target, path);
    }
    std::os::windows::fs::symlink_file(target, path)
}

fn git(folder: &Path, arguments: &[String]) -> std::io::Result<()> {
    let mut command = Command::new("git");
    command.args(["-c", "commit.gpgsign=false"]).args(arguments);
    for role in ["AUTHOR", "COMMITTER"] {
        command
            .env(format!("GIT_{role}_NAME"), "oracle")
            .env(format!("GIT_{role}_EMAIL"), "oracle@example.invalid")
            .env(format!("GIT_{role}_DATE"), "1700000000 +0000");
    }
    let output = command.current_dir(folder).output()?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).into_owned();
    Err(std::io::Error::other(message))
}

/// The project, or with `in` the workspace of that task.
fn folder(plane: &Plane, step: &Step) -> Result<PathBuf> {
    if step.0["in"].is_null() {
        return Ok(plane.env.root.clone());
    }
    let task = plane.store.get(step.text("in"), Some("task"))?;
    let workspace = task["workspace_id"].as_str().unwrap_or("missing");
    let workspace = plane.store.get(workspace, Some("workspace"))?;
    Ok(text(&workspace, "path")?.into())
}

fn records(records: Vec<Record>) -> Value {
    records.into_iter().map(Value::Object).collect()
}

fn run(plane: &mut Plane, world: &Arc<World>, step: &Step) -> Result<Value> {
    let task = |plane: &Plane| plane.store.get(step.text("task"), Some("task"));
    let (task_id, session) = (step.text("task"), step.text("session"));
    let root = plane.env.root.clone();
    let answer: Record = match step.text("do") {
        "write" => {
            let path = folder(plane, step)?.join(step.text("path"));
            std::fs::create_dir_all(path.parent().expect("a parent"))?;
            std::fs::write(path, step.text("text"))?;
            return Ok(Value::Null);
        }
        "remove" => {
            let _ = std::fs::remove_file(root.join(step.text("path")));
            return Ok(Value::Null);
        }
        "symlink" => {
            symlink(step.text("target"), &root.join(step.text("path")))?;
            return Ok(Value::Null);
        }
        "advance" => {
            *world.now.lock().expect("clock") += step.0["seconds"].as_f64().expect("seconds");
            return Ok(Value::Null);
        }
        "put" => put(&mut plane.store, step)?,
        "evidence" => evidence(plane, world, step)?,
        "measure" => {
            let files = measure::fingerprint(&root, step.scope().as_deref())?;
            let lines = measure::line_counts(&root, files.keys())?;
            with(
                &Record::new(),
                [
                    ("files", files.into()),
                    ("links", measure::link_fingerprint(&root)?.into()),
                    ("lines", lines.into()),
                ],
            )
        }
        "validate_inputs" => {
            measure::validate_inputs(&root, &step.texts("scope"))?;
            return Ok(Value::Null);
        }
        "intelligence" => return Ok(intelligence::snapshot(&root, task_id).to_json()),
        "apply" => {
            let changes: Vec<Record> = step.0["changes"]
                .as_array()
                .expect("changes")
                .iter()
                .map(|change| change.as_object().expect("a change").clone())
                .collect();
            let base = plane.store.knowledge_version()? + step.number("behind");
            knowledge::apply(
                &mut plane.store,
                &changes,
                base,
                step.text("reason"),
                "local",
            )?
        }
        "link" => knowledge::link(
            &mut plane.store,
            step.text("source"),
            step.text("target"),
            step.text("relation"),
        )?,
        "query" => {
            let query = Query {
                text: step.text("text").into(),
                graph: step.0["graph"].as_str().map(str::to_owned),
                historical: step.0["historical"] == true,
                limit: step.number("limit"),
                at_version: step.0["at_version"].as_i64(),
            };
            return Ok(records(knowledge::query(&plane.store, &query)?));
        }
        "impact" => {
            return Ok(records(knowledge::impact(
                &plane.store,
                step.text("id"),
                step.text("direction"),
                step.number("depth"),
            )?));
        }
        "record_claim" => plane.record_claim(&step.data("data"))?,
        "resolve_claim" => {
            knowledge::resolve_claim(&mut plane.store, step.text("id"), step.text("reason"))?
        }
        "lifecycle" => knowledge::lifecycle(
            &mut plane.store,
            step.text("id"),
            step.text("state"),
            step.text("reason"),
        )?,
        "approve_command" => plane.approve_command(&step.texts("command"))?,
        "create_task" => plane.create_task(&step.data("contract"))?,
        "audit_plan" => audit_plan(&step.data("contract")),
        "parallel_safety" => parallel_safety(&step.data("left"), &step.data("right"))?,
        "readiness" => plane.readiness(task_id)?,
        "ready" => plane.ready(task_id)?,
        "resolve_blocker" => plane.resolve_blocker(task_id, step.text("decision"))?,
        "transition" => plane.transition(task_id, step.text("to"), step.text("reason"))?,
        "join" => plane.join(step.text("name"), &step.texts("capabilities"))?,
        "claim" => plane.claim(task_id, session, step.number("seconds"))?,
        "heartbeat" => plane.heartbeat(task_id, session, step.number("seconds"))?,
        "release" => plane.release(task_id, session, step.0["blocker"].as_str())?,
        "checkpoint" => plane.checkpoint(task_id, session, &step.data("data"))?,
        "context" => plane.context(task_id, step.number("budget"))?,
        "resume" => plane.resume(task_id, session, step.number("budget"))?,
        "status" => plane.status()?,
        "git" => {
            git(&folder(plane, step)?, &step.texts("arguments"))?;
            return Ok(Value::Null);
        }
        "verifier_seconds" => {
            *world.verifier_seconds.lock().expect("seconds") =
                step.0["seconds"].as_f64().expect("seconds");
            return Ok(Value::Null);
        }
        "verify" => {
            let mut specs = None;
            if let Some(positions) = step.0["verifiers"].as_array() {
                let task = task(plane)?;
                let declared = list(&task, "verification")?;
                let digests: BTreeSet<String> = positions
                    .iter()
                    .map(|at| digest(&declared[at.as_u64().expect("a position") as usize]))
                    .collect();
                specs = Some(digests);
            }
            plane.verify(task_id, session, specs.as_ref())?
        }
        "complete" => plane.complete(task_id, session)?,
        "schema" => {
            let version = step.text("version").parse().expect("a version");
            plane.store.set_schema_version(version)?;
            return Ok(Value::Null);
        }
        "migration_plan" => migration::plan(&plane.store)?,
        "migrate" => migration::migrate(&plane.env, &mut plane.store)?,
        "rollback" => migration::rollback(&mut plane.store, step.text("id"), step.text("reason"))?,
        "registry" => Registry::of(&plane.store)?.view()?,
        "register_verifier" => service::register_verifier(&mut plane.store, &step.data("data"))?,
        "compile" => {
            let phase = match step.text("phase") {
                "INITIAL" => Phase::Initial,
                _ => Phase::Reconciled,
            };
            service::compile_plan(&plane.env, &mut plane.store, task_id, phase)?
        }
        "assure" => plane.assure(task_id, session, step.number("rounds"))?,
        "assurance_status" => service::status(&plane.env, &plane.store, step.0["task"].as_str())?,
        "debt" => service::debt_report(&plane.env, &plane.store, step.0["task"].as_str())?,
        "explain" => service::explain(&plane.env, &plane.store, step.text("id"))?,
        "waive" => service::waive(
            &plane.env,
            &mut plane.store,
            step.text("id"),
            step.text("reason"),
            step.text("authorization"),
        )?,
        "resolve_human" => service::resolve_human(
            &plane.env,
            &mut plane.store,
            step.text("id"),
            step.text("decision"),
            step.0["accepted"] == true,
        )?,
        "integrity" => service::integrity(&plane.env, &plane.store)?,
        "plan_view" => service::plan_view(&plane.store, task_id)?,
        "create_workspace" => workspaces::create(&plane.env, &mut plane.store, task_id)?,
        "integration_gate" => {
            workspaces::integration_gate(&plane.env, &mut plane.store, task_id, session)?
        }
        "cleanup" => workspaces::cleanup(&plane.env, &mut plane.store, task_id)?,
        "refresh" => workspaces::refresh(&plane.env, &mut plane.store, task_id)?,
        "merge" => workspaces::merge(&plane.env, &mut plane.store, task_id, session)?,
        "invalidate" => plane.invalidate()?,
        "scan" => discovery::scan(&root)?,
        "flight" => {
            *world.flight.lock().expect("a flight") = step.0["flight"].as_object().cloned();
            return Ok(Value::Null);
        }
        "cli" => {
            let host = plane.host.clone().expect("a host");
            let words = step.texts("arguments");
            return Ok(command_line::run(&root, world, host, &words));
        }
        "adopt" => {
            let (clock, ids) = world.sources();
            let folder = root.join(step.text("path"));
            adopt_with(&folder, step.0["dry_run"] == true, Some(clock), Some(ids))?
        }
        "policy" => plane.store.transaction(|store| {
            let current = adk_assurance_plane::plane::policy(store)?;
            let paths = step.0["protected_paths"].clone();
            let changed = with(&current, [("protected_paths", paths)]);
            store.put("policy", &changed, Some(version(&current)?), "local")
        })?,
        "tree" => tree(&root.join(step.text("path"))),
        "mode" => return Ok(mode(&root.join(step.text("path")))?),
        "database" => return Ok(tables(&Store::open(root.join(step.text("path")), false)?)),
        "console" => return Ok(crate::console::ask(&root, &step.0["requests"])),
        "call" => api::call(
            plane,
            step.text("name"),
            &step.data("arguments"),
            step.0["local"] == true,
        )?,
        "mcp" => {
            let mut session = Session::new();
            for message in [
                json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params":
                    {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {}}}),
                json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            ] {
                session.receive(&message, plane);
            }
            let messages = step.0["messages"].as_array().expect("messages");
            let answers = messages.iter().map(|m| session.receive(m, plane));
            return Ok(answers.map(Option::unwrap_or_default).collect());
        }
        "ready_tasks" => return Ok(records(plane.ready_tasks()?)),
        "changed_paths" => {
            let task = task(plane)?;
            return Ok(verification::changed_paths(&plane.env, &plane.store, &task)?.into());
        }
        "check_changes" => {
            let task = task(plane)?;
            verification::check_changes(&plane.env, &plane.store, &task)?;
            return Ok(Value::Null);
        }
        "binding" => {
            let task = task(plane)?;
            return verification::binding(&plane.env, &plane.store, &task);
        }
        "proof_current" => {
            let task = task(plane)?;
            return Ok(verification::proof_current(&plane.env, &plane.store, &task)?.into());
        }
        "completion_proof" => return Ok(plane.completion_proof(task_id)?.into()),
        other => panic!("unknown step {other}"),
    };
    Ok(answer.into())
}

#[cfg(unix)]
fn mode(path: &Path) -> std::io::Result<Value> {
    use std::os::unix::fs::PermissionsExt;
    Ok((path.metadata()?.permissions().mode() & 0o777).into())
}

#[cfg(windows)]
fn mode(path: &Path) -> std::io::Result<Value> {
    path.metadata().map(|_| Value::Null)
}

/// Every file of a folder by content, without Git and the database.
fn tree(root: &Path) -> Record {
    let mut found = Record::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in std::fs::read_dir(folder).expect("a folder") {
            let entry = entry.expect("an entry");
            let path = entry.path();
            if entry.file_type().expect("a type").is_dir() {
                pending.push(path);
                continue;
            }
            let name = path.strip_prefix(root).expect("inside").to_string_lossy();
            let name = name.replace('\\', "/");
            let skipped = format!("{name}/").contains(".git/") || name.contains("state.db");
            if !skipped && path.is_file() {
                let bytes = std::fs::read(&path).expect("a file");
                found.insert(name, sha256_hex(&bytes).into());
            }
        }
    }
    found
}

fn answer(result: Result<Value>) -> Value {
    match result {
        Ok(value) => json!({ "ok": value }),
        Err(StoreError::Control(error)) => json!({"error": error.code, "message": error.message}),
        Err(StoreError::Sqlite(_)) => json!({"error": "SQLITE"}),
        Err(StoreError::Io(_)) => json!({"error": "OS"}),
        Err(StoreError::Json(error)) => {
            eprintln!("malformed: {error}");
            json!({"error": "MALFORMED"})
        }
    }
}

pub fn tables(store: &Store) -> Value {
    let mut all = Record::new();
    for table in ["meta", "records", "revisions", "edges", "events"] {
        let mut statement = store
            .connection()
            .prepare(&format!("SELECT * FROM {table} ORDER BY 1"))
            .expect("table");
        let names: Vec<String> = statement.column_names().map(str::to_owned).collect();
        let mut rows = statement.query([]).expect("rows");
        let mut found = Vec::new();
        while let Some(row) = rows.next().expect("row") {
            let mut record = Record::new();
            for (index, name) in names.iter().enumerate() {
                let value = match row.get_ref(index).expect("column") {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(number) => number.into(),
                    ValueRef::Real(number) => number.into(),
                    ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned().into(),
                    ValueRef::Blob(_) => panic!("unexpected blob"),
                };
                record.insert(name.clone(), value);
            }
            found.push(Value::Object(record));
        }
        all.insert(table.into(), found.into());
    }
    all.into()
}

/// The first place where two values differ, for the message of a failed comparison.
fn apart(ours: &Value, theirs: &Value, at: &str) -> Option<String> {
    match (ours, theirs) {
        (Value::Object(left), Value::Object(right)) if left.keys().eq(right.keys()) => left
            .iter()
            .find_map(|(key, value)| apart(value, &right[key], &format!("{at}.{key}"))),
        (Value::Array(left), Value::Array(right)) if left.len() == right.len() => left
            .iter()
            .zip(right)
            .enumerate()
            .find_map(|(index, (one, other))| apart(one, other, &format!("{at}[{index}]"))),
        // Of a long text, the first line that differs, with the one before it.
        (Value::String(left), Value::String(right)) if left.contains('\n') && left != right => {
            let (mut left, mut right) = (left.lines(), right.lines());
            let mut before = "";
            loop {
                let (one, other) = (left.next(), right.next());
                if one != other || one.is_none() {
                    return Some(format!("{at}: after {before:?}: {one:?} and {other:?}"));
                }
                before = one.unwrap_or_default();
            }
        }
        _ => (encode(ours) != encode(theirs)).then(|| format!("{at}: {ours} and {theirs}")),
    }
}

pub struct Case {
    pub name: String,
    pub root: PathBuf,
    pub files: Value,
    pub script: Vec<Value>,
}

/// v2 also said that work was claimed when nobody had claimed it, or somebody else had.
fn corrected(mut theirs: Value) -> Value {
    let answer = &theirs["ok"];
    if let Some(printed) = answer.get("output").and_then(Value::as_str) {
        // The command line prints the same answer, and its driver reads it again.
        let read = corrected(json!({"ok": answer["json"]}))["ok"].take();
        if read != answer["json"] {
            let [said, right] = [&answer["json"], &read].map(|one| encode(&one["data"]["reason"]));
            let printed = printed.replace(&said, &right);
            theirs["ok"]["output"] = printed.into();
            theirs["ok"]["json"] = read;
        }
        return theirs;
    }
    if !answer.get("data").is_some_and(Value::is_object) {
        return theirs;
    }
    let data = &mut theirs["ok"]["data"];
    if data["task"]["state"] == "READY"
        && data["reason"] == "the task is claimed and the work may proceed"
    {
        data["reason"] = "the task is ready, and nobody has claimed it".into();
    } else if data["lease"].is_null()
        && data["reason"] == "the task is claimed and the work may proceed"
    {
        data["reason"] = "the task is claimed already: go on with the session of that claim".into();
    }
    theirs
}

/// A refusal says here in words what it needs, and v2 gave the identifiers only.
fn unexplained(mut ours: Value, theirs: &Value) -> Value {
    if ours["ok"].get("json").is_some() {
        let read = json!({"ok": ours["ok"]["json"]});
        let plain = unexplained(read.clone(), &json!({"ok": theirs["ok"]["json"]}));
        if plain != read {
            ours["ok"]["json"] = plain["ok"].clone();
            ours["ok"]["output"] = theirs["ok"]["output"].clone();
        }
        return ours;
    }
    let Some(data) = ours.pointer_mut("/ok/data") else {
        return ours;
    };
    if data["code"] == "PROOF_DEBT" && data["needs"].as_array().is_some_and(|n| !n.is_empty()) {
        let data = data.as_object_mut().expect("an answer");
        data.remove("needs");
        let said = data["reason"].as_str().unwrap_or_default();
        assert!(
            said.starts_with("the work is not complete because"),
            "{said}"
        );
        data["reason"] = theirs["ok"]["data"]["reason"].clone();
    }
    ours
}

/// Runs every case through v2 and then here, on the same path, and compares every answer
/// and every table. Returns v2's results of each case.
pub fn compare(cases: &[Case]) -> Vec<Vec<Value>> {
    let requests: Vec<Value> = cases
        .iter()
        .map(|case| {
            json!({
                "op": "plane",
                "root": case.root,
                "files": case.files,
                "clock": 1_700_000_000.5,
                "script": case.script,
            })
        })
        .collect();
    let mut answers = Vec::new();
    for (case, expected) in cases.iter().zip(oracle(&requests)) {
        assert!(
            expected["exception"].is_null(),
            "{}: v2 {expected}",
            case.name
        );
        let (mut plane, world) = open(&case.root, &expected["seeded"]);
        // The name of `side` in the oracle, for files outside the project.
        let side = format!("{}.side", case.root.display());
        std::fs::create_dir(side).expect("a folder beside the project");
        let mut results: Vec<Value> = Vec::new();
        for (index, step) in case.script.iter().enumerate() {
            let step = resolve(step, &results);
            let theirs = &corrected(expected["results"][index].clone());
            let ours = unexplained(answer(run(&mut plane, &world, &Step(&step))), theirs);
            // The value broke v2, or its driver would not bind it: here it only has to fail.
            if step["odd"] == true && matches!(theirs["error"].as_str(), Some("CRASH" | "SQLITE")) {
                assert!(ours["error"].is_string(), "{}: {step}: {ours}", case.name);
                results.push(ours);
                continue;
            }
            assert_eq!(
                encode(&ours),
                encode(theirs),
                "{} step {index}: {step}\n apart: {}\n ours: {ours}\n v2: {theirs}",
                case.name,
                apart(&ours, theirs, "").unwrap_or_default()
            );
            results.push(ours);
        }
        let ours = tables(&plane.store);
        for (name, theirs) in expected["tables"].as_object().expect("tables") {
            let rows = ours[name].as_array().expect("rows");
            for (index, theirs) in theirs.as_array().expect("rows").iter().enumerate() {
                assert_eq!(
                    rows.get(index).map(encode),
                    Some(encode(theirs)),
                    "{}: {name} row {index}",
                    case.name
                );
            }
            assert_eq!(rows.len(), theirs.as_array().expect("rows").len());
        }
        let audit = plane.store.audit().expect("audit").to_json();
        assert_eq!(encode(&audit), encode(&expected["audit"]), "{}", case.name);
        answers.push(results);
    }
    answers
}

/// Builds a script and names its steps, so later steps can refer to them.
#[derive(Default)]
pub struct Builder(pub Vec<Value>);

impl Builder {
    pub fn step(&mut self, step: Value) -> usize {
        self.0.push(step);
        self.0.len() - 1
    }
}

pub fn id(step: usize) -> Value {
    json!({"$ref": [step, "id"]})
}

pub fn session(step: usize) -> Value {
    json!({"$ref": [step, "session"]})
}

pub fn entity(step: usize, index: usize) -> Value {
    json!({"$ref": [step, "entities", index, "id"]})
}
