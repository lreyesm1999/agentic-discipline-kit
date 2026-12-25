//! What happens when something goes away half way: files, folders, writes and the program
//! itself. Nothing may count as proven, and the work must be able to go on.

use crate::common::{Builder, Case, Scratch, compare, open};
use crate::differential::{code, progress, project, run};
use crate::engine::{HOLDS, Held, PASSES, shell, verifier, work};
use adk_assurance_plane::verification;
use adk_assurance_plane::{Plane, Record, Result};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Lines, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const EVIDENCE: &str = ".agentic/control/evidence";

/// Runs a line of shell in the project, on both sides.
fn outside(s: &mut Builder, line: &str) -> usize {
    let alias = format!("alias.x=!{line}");
    s.step(json!({"do": "git", "arguments": ["-c", alias, "x"]}))
}

fn after(name: &str, breaking: &str) -> (Vec<Value>, usize, usize) {
    let mut s = Builder::default();
    let data = work(
        json!(["app.py"]),
        "LOW",
        json!([
            verifier("unit", json!(HOLDS), json!([0])),
            verifier("static", shell(breaking), json!([0])),
        ]),
    );
    let held = Held::new(&mut s, data);
    let broken = held.call(&mut s, "verify");
    held.call(&mut s, "checkpoint");
    held.call(&mut s, "integrity");
    held.call(&mut s, "assurance_status");
    s.step(json!({"do": "completion_proof", "task": held.task}));
    let refused = held.call(&mut s, "complete");
    s.step(json!({"do": "status"}));
    s.step(json!({"do": "invalidate"}));
    (run(name, s), broken, refused)
}

#[test]
fn a_verifier_that_removes_what_it_stands_on_proves_nothing() {
    // The link leads to an empty folder: Git for Windows copies the target instead of linking it,
    // so a busy one would give each run another output.
    let elsewhere = "/tmp/adk-empty";
    for (name, breaking) in [
        // The artefact of the verifier before it, the whole folder, or something in its place.
        ("artefacts", format!("rm -f {EVIDENCE}/*")),
        ("folder", format!("rm -rf {EVIDENCE}")),
        ("file", format!("rm -rf {EVIDENCE}; printf x > {EVIDENCE}")),
        (
            "link",
            format!("rm -rf {EVIDENCE}; mkdir -p {elsewhere}; ln -s {elsewhere} {EVIDENCE}"),
        ),
        ("source", "rm -f app.py".into()),
    ] {
        let (results, _, refused) = after(name, &breaking);
        assert_ne!(code(&results[refused]), "OK", "{name}");
        let status = &results[refused + 1]["ok"];
        assert_eq!(status["task_counts"]["COMPLETED"], Value::Null, "{name}");
    }
}

#[test]
fn an_artefact_gone_after_the_proof_stops_the_completion() {
    for (name, damage) in [
        ("gone", format!("rm -f {EVIDENCE}/*")),
        (
            "cut",
            format!("for f in {EVIDENCE}/*; do printf '{{' > $f; done"),
        ),
        ("empty", format!("for f in {EVIDENCE}/*; do : > $f; done")),
    ] {
        let mut s = Builder::default();
        let unit = verifier("unit", json!(HOLDS), json!([0]));
        let held = Held::new(&mut s, work(json!(["app.py"]), "LOW", json!([unit])));
        held.call(&mut s, "verify");
        held.call(&mut s, "checkpoint");
        let proven = s.step(json!({"do": "completion_proof", "task": held.task}));
        outside(&mut s, &damage);
        let refused = held.call(&mut s, "complete");
        held.call(&mut s, "integrity");
        s.step(json!({"do": "invalidate"}));
        // Verifying again is all it takes.
        held.call(&mut s, "verify");
        held.call(&mut s, "checkpoint");
        let done = held.call(&mut s, "complete");
        outside(&mut s, &damage);
        let current = s.step(json!({"do": "proof_current", "task": held.task}));
        s.step(json!({"do": "invalidate"}));
        s.step(json!({"do": "status"}));
        let results = run(name, s);
        assert_eq!(code(&results[proven]), "OK", "{name}");
        assert_ne!(code(&results[refused]), "OK", "{name}");
        assert_eq!(results[done]["ok"]["state"], "COMPLETED", "{name}");
        assert_eq!(results[current]["ok"], false, "{name}");
    }
}

#[test]
fn a_workspace_that_disappears_under_its_verifier_proves_nothing() {
    let mut s = Builder::default();
    // `.git` is a file in a workspace only: nothing else may be removed.
    let vanishing = verifier("unit", shell("test -f .git && rm -rf \"$PWD\""), json!([0]));
    let data = work(json!(["app.py"]), "LOW", json!([vanishing]));
    let held = Held::planned(&mut s, data);
    let created = held.call(&mut s, "create_workspace");
    held.claim(&mut s);
    let broken = held.call(&mut s, "verify");
    let refused = held.call(&mut s, "complete");
    s.step(json!({"do": "status"}));
    held.call(&mut s, "cleanup");
    let results = run("vanishing", s);
    assert_eq!(code(&results[created]), "OK");
    assert_ne!(results[broken]["ok"]["status"], "PASS");
    assert_ne!(code(&results[refused]), "OK");
}

/// An adopted project with one task ready to be claimed, and its identifier.
pub fn ready(scratch: &Scratch, command: Value) -> (PathBuf, String) {
    let mut s = Builder::default();
    let unit = verifier("unit", command, json!([0]));
    Held::planned(&mut s, work(json!(["app.py"]), "LOW", json!([unit])));
    let root = scratch.0.join("project");
    let results = compare(&[Case {
        name: "ready".into(),
        root: root.clone(),
        files: project(),
        script: s.0,
    }]);
    let task = results[0][1]["ok"]["id"].as_str().expect("a task");
    (root, task.to_owned())
}

/// Claims, verifies, checkpoints and completes.
fn deliver(plane: &mut Plane, task: &str) -> Result<Record> {
    let agent = plane.join("Ada", &["code".into()])?;
    let session = agent["session"].as_str().expect("a session").to_owned();
    plane.claim(task, &session, 60)?;
    plane.verify(task, &session, None)?;
    let data = progress("go on");
    plane.checkpoint(task, &session, data.as_object().expect("a checkpoint"))?;
    plane.complete(task, &session)
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn count(plane: &Plane, table: &str) -> i64 {
    let query = format!("SELECT count(*) FROM {table}");
    let counted = plane
        .store
        .connection()
        .query_row(&query, [], |row| row.get(0));
    counted.expect("a count")
}

/// Every single write of a delivery fails once. Whatever was reached, the state is whole and
/// a later attempt delivers.
#[test]
fn any_write_can_fail_and_the_task_still_gets_done() {
    let scratch = Scratch::new("writes");
    let (root, task) = ready(&scratch, json!(PASSES));
    let saved = scratch.0.join("saved");
    let control = root.join(".agentic/control");
    let copy = |from: &Path, to: &Path| {
        let _ = std::fs::remove_dir_all(to);
        copy_folder(from, to).expect("a copy");
    };
    copy(&control, &saved);
    for table in ["records", "events"] {
        let mut failures = 0;
        for write in 0.. {
            copy(&saved, &control);
            let (mut plane, world) = open(&root, &json!({"now": 1_700_000_100.5, "ids": 1_000}));
            // Counts the writes to one table, updates included, and refuses one of them.
            plane
                .store
                .connection()
                .execute_batch(&format!(
                    "CREATE TEMP TABLE writes (n);
                     CREATE TEMP TRIGGER i BEFORE INSERT ON main.{table} BEGIN
                       SELECT RAISE(ABORT, 'disk gone') WHERE (SELECT count(*) FROM writes) = {write};
                       INSERT INTO writes VALUES (1); END;
                     CREATE TEMP TRIGGER u BEFORE UPDATE ON main.{table} BEGIN
                       SELECT RAISE(ABORT, 'disk gone') WHERE (SELECT count(*) FROM writes) = {write};
                       INSERT INTO writes VALUES (1); END;"
                ))
                .expect("the fault is armed");
            let first = deliver(&mut plane, &task);
            let audit = plane.store.audit().expect("audit").to_json();
            assert_eq!(audit["status"], "PASS", "{table} {write}");
            if let Ok(done) = first {
                assert_eq!(done["state"], "COMPLETED");
                break;
            }
            failures += 1;
            let left = plane.store.get(&task, Some("task")).expect("the task");
            assert_ne!(left["state"], "COMPLETED", "{table} {write}");
            drop(plane);
            // Another process comes later, when every deadline has passed.
            let later = world.advanced(100_000.0);
            let (mut plane, _) = open(&root, &later);
            plane.status().expect("a status");
            let done = deliver(&mut plane, &task)
                .unwrap_or_else(|error| panic!("{table} {write}: {error}"));
            assert_eq!(done["state"], "COMPLETED", "{table} {write}");
            let held = plane.store.get(&task, Some("task")).expect("the task");
            let current = verification::proof_current(&plane.env, &plane.store, &held);
            assert!(current.expect("measured"), "{table} {write}");
            assert!(count(&plane, "events") > 0);
        }
        assert!(failures > 8, "{table}: only {failures} writes failed");
    }
}

/// The program, over pipes, from the point of view of an agent.
struct Server {
    child: Child,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    asked: u64,
}

impl Server {
    fn start(root: &Path) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_adk-mcp"))
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the server starts");
        let input = child.stdin.take().expect("stdin");
        let lines = BufReader::new(child.stdout.take().expect("stdout")).lines();
        let mut server = Server {
            child,
            input,
            lines,
            asked: 0,
        };
        server.send(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test"}}),
        );
        server.answer();
        let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        writeln!(server.input, "{ready}").expect("the server reads");
        server
    }

    fn send(&mut self, method: &str, params: Value) {
        self.asked += 1;
        let line = json!({"jsonrpc": "2.0", "id": self.asked, "method": method, "params": params});
        writeln!(self.input, "{line}").expect("the server reads");
    }

    fn answer(&mut self) -> Value {
        let line = self.lines.next().expect("an answer").expect("text");
        let answer: Value = serde_json::from_str(&line).expect("JSON");
        assert_eq!(answer["id"], self.asked);
        answer["result"]["structuredContent"]["data"].clone()
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        self.send("tools/call", json!({"name": name, "arguments": arguments}));
        self.answer()
    }

    /// Joins and claims the task; what identifies the holder afterwards.
    fn hold(&mut self, task: &str) -> Value {
        let agent = self.tool(
            "agent_join",
            json!({"name": "Ada", "capabilities": ["code"]}),
        );
        let held = json!({"task_id": task, "session": agent["session"]});
        assert_eq!(self.tool("claim_task", held.clone())["state"], "ACTIVE");
        held
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The input of the server belongs to the agent: a verifier that reads finds nothing there.
#[test]
fn a_verifier_cannot_read_the_messages_of_the_agent() {
    let scratch = Scratch::new("stdin");
    let (root, task) = ready(&scratch, shell("test -z \"$(cat)\""));
    let mut server = Server::start(&root);
    let held = server.hold(&task);
    let verified = server.tool("work_verify", held);
    assert_eq!(verified["status"], "PASS", "{verified}");
    assert_eq!(server.tool("status", json!({}))["audit"]["status"], "PASS");
}

#[test]
fn a_server_killed_during_a_verification_leaves_the_task_recoverable() {
    let scratch = Scratch::new("killed");
    // Only the first run stays; the marker is where nothing is measured.
    let waiting = "test -e .git/begun || { touch .git/begun; sleep 3; }";
    let (root, task) = ready(&scratch, shell(waiting));
    let mut server = Server::start(&root);
    let held = server.hold(&task);
    server.send(
        "tools/call",
        json!({"name": "work_verify", "arguments": held}),
    );
    let started = Instant::now();
    while !root.join(".git/begun").exists() {
        assert!(started.elapsed() < Duration::from_secs(20), "never began");
        std::thread::sleep(Duration::from_millis(5));
    }
    server.child.kill().expect("killed");
    server.child.wait().expect("ended");

    // Another agent finds the state whole and the task still taken.
    let mut next = Server::start(&root);
    let status = next.tool("status", json!({}));
    assert_eq!(status["audit"]["status"], "PASS");
    assert_eq!(status["task_counts"]["RUNNING"], 1, "{status}");
    let other = next.tool(
        "agent_join",
        json!({"name": "Bob", "capabilities": ["code"]}),
    );
    let taken = next.tool(
        "claim_task",
        json!({"task_id": task, "session": other["session"]}),
    );
    assert_ne!(taken["state"], "ACTIVE", "{taken}");
    drop(next);

    // Once the deadline of the run has passed, the task is free and can be delivered.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock")
        .as_secs_f64();
    let (mut plane, _) = open(&root, &json!({"now": now + 100_000.0, "ids": 5_000}));
    plane.status().expect("a status");
    let freed = plane.store.get(&task, Some("task")).expect("the task");
    assert_eq!(freed["active_run"], Value::Null);
    assert_eq!(count(&plane, "records WHERE kind = 'evidence'"), 0);
    let done = deliver(&mut plane, &task).expect("delivered");
    assert_eq!(done["state"], "COMPLETED");
}
