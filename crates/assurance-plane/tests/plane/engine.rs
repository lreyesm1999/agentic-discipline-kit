//! Directed scripts for obligations, verifier runs, completion and workspaces.
//!
//! The verifiers are git commands: git is needed anyway, and runs the same everywhere.

use crate::common::{Builder, entity, id, session};
use crate::differential::{UNIT, code, contract, knowledge_entity, progress, run};
use serde_json::{Value, json};

/// Passes while app.py says `value = 1`.
pub const HOLDS: [&str; 5] = ["git", "grep", "-q", "value = 1", "app.py"];
pub const PASSES: [&str; 2] = ["git", "--version"];
pub const FAILS: [&str; 4] = ["git", "rev-parse", "--verify", "no-such-ref"];

/// A git command that runs a line of shell.
pub fn shell(line: &str) -> Value {
    json!(["git", "-c", format!("alias.x=!{line}"), "x"])
}

pub fn verifier(kind: &str, command: impl Into<Value>, acceptance: Value) -> Value {
    json!({"kind": kind, "command": command.into(), "acceptance": acceptance})
}

pub fn work(scope: Value, risk: &str, verification: Value) -> Value {
    let mut data = contract(scope, json!([]), json!([]));
    data["risk"] = risk.into();
    data["budget"]["max_retries"] = 6.into();
    data["budget"]["max_files"] = 9.into();
    data["budget"]["max_lines"] = 90.into();
    let kinds = verification.as_array().expect("verifiers").iter();
    data["required_evidence"] = kinds.map(|verifier| verifier["kind"].clone()).collect();
    data["verification"] = verification;
    data
}

/// A claimed task and the session that holds it.
pub struct Held {
    pub task: Value,
    pub session: Value,
}

impl Held {
    pub fn new(s: &mut Builder, data: Value) -> Held {
        let held = Held::planned(s, data);
        held.claim(s);
        held
    }

    pub fn planned(s: &mut Builder, data: Value) -> Held {
        for verifier in data["verification"].as_array().expect("verifiers") {
            s.step(json!({"do": "approve_command", "command": verifier["command"]}));
        }
        let task = s.step(json!({"do": "create_task", "contract": data}));
        s.step(json!({"do": "ready", "task": id(task)}));
        let agent = s.step(json!({"do": "join", "name": "Ada", "capabilities": ["code"]}));
        Held {
            task: id(task),
            session: session(agent),
        }
    }

    pub fn claim(&self, s: &mut Builder) -> usize {
        s.step(json!({"do": "claim", "task": self.task, "session": self.session, "seconds": 600}))
    }

    /// A call that takes the task and the session.
    pub fn call(&self, s: &mut Builder, name: &str) -> usize {
        s.step(json!({
            "do": name, "task": self.task, "session": self.session, "rounds": 3,
            "verifiers": null, "phase": "RECONCILED", "id": self.task, "data": progress("go on"),
        }))
    }

    /// Everything that reports on the task and its obligations.
    pub fn views(&self, s: &mut Builder) {
        for view in [
            "assurance_status",
            "debt",
            "explain",
            "plan_view",
            "integrity",
        ] {
            self.call(s, view);
        }
        s.step(json!({"do": "assurance_status", "task": null}));
        s.step(json!({"do": "debt", "task": null}));
    }
}

/// The identifier of the obligation at a position of a compiled plan.
pub fn obligation(plan: usize, index: usize) -> Value {
    json!({"$ref": [plan, "obligations", index]})
}

pub fn explain_all(s: &mut Builder, plan: usize, count: usize) -> Vec<usize> {
    (0..count)
        .map(|index| s.step(json!({"do": "explain", "id": obligation(plan, index)})))
        .collect()
}

#[test]
fn a_simple_task_is_verified_and_completed() {
    let mut s = Builder::default();
    let data = work(
        json!(["app.py", "test_app.py"]),
        "LOW",
        json!([verifier("unit", json!(HOLDS), json!([0]))]),
    );
    let held = Held::new(&mut s, data);
    held.call(&mut s, "plan_view");
    let early = held.call(&mut s, "complete");
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmore = 2\n"}));
    let verified = held.call(&mut s, "verify");
    let unchecked = held.call(&mut s, "complete");
    held.call(&mut s, "checkpoint");
    held.views(&mut s);
    let done = held.call(&mut s, "complete");
    held.views(&mut s);
    s.step(json!({"do": "proof_current", "task": held.task}));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 2\n"}));
    held.views(&mut s);
    let drifted = held.call(&mut s, "integrity");
    s.step(json!({"do": "invalidate"}));
    held.views(&mut s);
    let results = run("simple", s);
    assert_eq!(code(&results[early]), "INVALID_TRANSITION");
    assert_eq!(results[verified]["ok"]["status"], "PASS");
    assert_eq!(code(&results[unchecked]), "CHECKPOINT_REQUIRED");
    assert_eq!(results[done]["ok"]["state"], "COMPLETED");
    assert_eq!(results[drifted]["ok"]["status"], "FAIL");
}

#[test]
fn a_critical_change_needs_every_kind_of_proof() {
    let mut s = Builder::default();
    let data = work(
        json!(["src"]),
        "CRITICAL",
        json!([
            verifier("unit", json!(PASSES), json!([0])),
            verifier("security", json!(PASSES), json!([0])),
            verifier(
                "migration",
                shell("printf '\\160assword=hunter2\\r\\nñ'"),
                json!([0])
            ),
            verifier("mutation", json!(PASSES), json!([0])),
            verifier("adversarial", json!(PASSES), json!([0])),
            verifier("schema", json!(FAILS), json!([0])),
        ]),
    );
    let held = Held::planned(&mut s, data);
    let initial = s.step(json!({"do": "compile", "task": held.task, "phase": "INITIAL"}));
    held.views(&mut s);
    held.claim(&mut s);
    for path in [
        "src/auth/login.py",
        "src/migrations/one.py",
        "src/pay/billing.py",
    ] {
        s.step(json!({"do": "write", "path": path, "text": "x = 1\n"}));
    }
    let plan = held.call(&mut s, "compile");
    let again = held.call(&mut s, "compile");
    explain_all(&mut s, plan, 8);
    let first = held.call(&mut s, "assure");
    let explained = explain_all(&mut s, plan, 8);
    held.views(&mut s);
    // Every obligation is waived or resolved by a person where that is allowed.
    for index in 0..8 {
        s.step(json!({"do": "resolve_human", "id": obligation(plan, index),
            "decision": "reviewed", "accepted": index % 2 == 0}));
        s.step(json!({"do": "advance", "seconds": 1}));
        s.step(json!({"do": "explain", "id": obligation(plan, index + 1)}));
        s.step(json!({"do": "waive", "id": obligation(plan, index),
            "reason": " ", "authorization": "owner"}));
        s.step(json!({"do": "waive", "id": obligation(plan, index),
            "reason": "agreed", "authorization": "owner"}));
    }
    explain_all(&mut s, plan, 8);
    held.views(&mut s);
    held.call(&mut s, "compile");
    held.call(&mut s, "assure");
    held.call(&mut s, "checkpoint");
    held.call(&mut s, "complete");
    let results = run("critical", s);
    assert_eq!(code(&results[initial]), "OK");
    assert!(results[plan]["ok"]["obligations"].as_array().unwrap().len() >= 6);
    assert_eq!(results[again]["ok"]["widened"], json!([]));
    assert_eq!(results[first]["ok"]["status"], "FAIL");
    let statuses: std::collections::BTreeSet<&str> = explained
        .iter()
        .filter_map(|step| results[*step]["ok"]["status"].as_str())
        .collect();
    assert!(
        statuses.contains("HUMAN_REQUIRED") && statuses.len() >= 3,
        "{statuses:?}"
    );
}

#[test]
fn a_person_accepts_what_no_verifier_can() {
    let mut s = Builder::default();
    let data = work(
        json!(["app.py"]),
        "CRITICAL",
        json!([
            verifier("unit", json!(HOLDS), json!([0])),
            verifier("mutation", json!(PASSES), json!([0])),
        ]),
    );
    let held = Held::new(&mut s, data);
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmore = 2\n"}));
    let plan = held.call(&mut s, "compile");
    let verified = held.call(&mut s, "assure");
    held.call(&mut s, "checkpoint");
    let owed = held.call(&mut s, "complete");
    for index in 0..3 {
        s.step(json!({"do": "resolve_human", "id": obligation(plan, index),
            "decision": " ", "accepted": true}));
        s.step(json!({"do": "resolve_human", "id": obligation(plan, index),
            "decision": "inspected", "accepted": true}));
    }
    explain_all(&mut s, plan, 3);
    held.views(&mut s);
    let done = held.call(&mut s, "complete");
    held.views(&mut s);
    let results = run("human", s);
    assert_eq!(
        results[verified]["ok"]["decision"]["decision"],
        "HUMAN_REQUIRED"
    );
    assert_eq!(code(&results[owed]), "PROOF_DEBT");
    assert_eq!(results[done]["ok"]["state"], "COMPLETED");
}

#[test]
fn failures_are_repaired_until_the_budget_ends() {
    let mut s = Builder::default();
    let mut data = work(
        json!(["app.py"]),
        "HIGH",
        json!([
            verifier("unit", json!(HOLDS), json!([0])),
            verifier("property", json!(HOLDS), json!([0])),
        ]),
    );
    data["budget"]["max_retries"] = 2.into();
    let held = Held::new(&mut s, data);
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 2\n"}));
    let broken = held.call(&mut s, "assure");
    held.views(&mut s);
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmore = 2\n"}));
    let stale = held.call(&mut s, "assurance_status");
    let repaired = s.step(
        json!({"do": "verify", "task": held.task, "session": held.session,
        "verifiers": [1]}),
    );
    s.step(json!({"do": "verify", "task": held.task, "session": held.session, "verifiers": []}));
    held.views(&mut s);
    let fixed = held.call(&mut s, "assure");
    held.call(&mut s, "assure");
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 3\n"}));
    let mut spent = 0;
    for _ in 0..4 {
        spent = held.call(&mut s, "verify");
    }
    held.views(&mut s);
    let results = run("repair", s);
    assert_eq!(results[broken]["ok"]["decision"]["decision"], "REPAIR");
    assert_eq!(code(&results[stale]), "OK");
    assert_eq!(results[repaired]["ok"]["status"], "PASS");
    assert_eq!(code(&results[fixed]), "OK");
    assert_eq!(code(&results[spent]), "BUDGET_EXCEEDED");
}

#[test]
fn a_run_that_breaks_the_rules_proves_nothing() {
    let mut s = Builder::default();
    let changing = shell("printf 'y = 2\\n' >> app.py");
    let data = work(
        json!(["app.py"]),
        "LOW",
        json!([verifier("unit", changing, json!([0]))]),
    );
    let held = Held::new(&mut s, data);
    let inconsistent = held.call(&mut s, "verify");
    held.views(&mut s);
    held.call(&mut s, "checkpoint");
    held.call(&mut s, "complete");
    let results = run("rules", s);
    assert_eq!(results[inconsistent]["ok"]["evidence"][0]["stale"], true);

    let mut s = Builder::default();
    let outside = shell("printf z > notes.txt");
    let data = work(
        json!(["docs"]),
        "LOW",
        json!([verifier("unit", outside, json!([0]))]),
    );
    let stray = Held::new(&mut s, data);
    let strayed = stray.call(&mut s, "verify");
    stray.views(&mut s);
    let results = run("stray", s);
    assert_eq!(code(&results[strayed]), "SCOPE_EXCEEDED");
}

#[test]
fn time_and_missing_tools_reach_no_verdict() {
    let mut s = Builder::default();
    let mut data = work(
        json!(["app.py"]),
        "LOW",
        json!([
            verifier("unit", json!(["adk-no-such-program"]), json!([0])),
            // Silent: how much it says before the end depends on how busy the machine is.
            verifier("static", shell("sleep 3"), json!([0])),
        ]),
    );
    data["budget"]["max_runtime"] = 1.into();
    let held = Held::new(&mut s, data);
    s.step(json!({"do": "verify", "task": held.task, "session": held.session, "verifiers": [0]}));
    let hung = s.step(
        json!({"do": "verify", "task": held.task, "session": held.session,
        "verifiers": [1]}),
    );
    held.views(&mut s);
    s.step(json!({"do": "verifier_seconds", "seconds": 0.75}));
    let spent = held.call(&mut s, "verify");
    held.views(&mut s);
    let results = run("time", s);
    let evidence = &results[hung]["ok"]["evidence"][0];
    assert_eq!(
        (&evidence["exit_code"], &evidence["result"]),
        (&json!(124), &json!("BLOCKED"))
    );
    assert_eq!(code(&results[spent]), "BUDGET_EXCEEDED");

    // The verifier outlives the lease it ran under.
    let mut s = Builder::default();
    let data = work(
        json!(["docs"]),
        "LOW",
        json!([verifier("unit", json!(PASSES), json!([0]))]),
    );
    let late = Held::new(&mut s, data);
    s.step(json!({"do": "verifier_seconds", "seconds": 5000.0}));
    let expired = late.call(&mut s, "verify");
    late.views(&mut s);
    late.call(&mut s, "complete");
    let results = run("late", s);
    assert_eq!(results[expired]["ok"]["status"], "FAIL");

    let mut s = Builder::default();

    let judged = work(
        json!(["policies"]),
        "LOW",
        json!([verifier(
            "adversarial",
            json!(["adk-no-such-program"]),
            json!([0])
        )]),
    );
    s.step(json!({"do": "verifier_seconds", "seconds": 0.5}));
    let judge = Held::new(&mut s, judged);
    let silent = judge.call(&mut s, "verify");
    judge.views(&mut s);
    let results = run("judge", s);
    assert_eq!(code(&results[silent]), "MALFORMED");
}

#[test]
fn changes_reach_the_requirements_linked_to_them() {
    let mut s = Builder::default();
    let mut file = knowledge_entity("code", "app.py", "verified");
    file["type"] = "file".into();
    file["source_ref"] = "app.py".into();
    let mut symbol = file.clone();
    symbol["type"] = "symbol".into();
    symbol["name"] = "value".into();
    let mut dependent = file.clone();
    dependent["name"] = "auth".into();
    dependent["source_ref"] = "src/auth.py".into();
    let graph = s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
            file, symbol, dependent,
            knowledge_entity("requirement", "Stays one", "human"),
            knowledge_entity("requirement", "Maybe", "inference"),
        ]}),
    );
    for source in 2..5 {
        for relation in ["depends_on", "implements"] {
            s.step(json!({"do": "link", "source": entity(graph, source),
                "target": entity(graph, 0), "relation": relation}));
        }
    }
    let data = work(
        json!(["app.py"]),
        "STANDARD",
        json!([
            verifier("unit", json!(HOLDS), json!([0])),
            verifier("regression", json!(HOLDS), json!([0])),
        ]),
    );
    let held = Held::new(&mut s, data);
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmore = 2\n"}));
    let plan = held.call(&mut s, "compile");
    explain_all(&mut s, plan, 5);
    held.call(&mut s, "assure");
    held.views(&mut s);
    s.step(
        json!({"do": "apply", "behind": 0, "reason": "revise", "changes": [
        knowledge_entity("requirement", "Another", "human")]}),
    );
    held.views(&mut s);
    let results = run("impact", s);
    let reach = &results[plan]["ok"]["impact"];
    assert_eq!(reach["observed_symbols"], json!(["app.py::value"]));
    assert_eq!(reach["dependent_paths"], json!(["src/auth.py"]));
    assert_eq!(reach["dependent_requirements"].as_array().unwrap().len(), 2);
}

#[test]
fn verifiers_are_registered_by_contract() {
    let mut s = Builder::default();
    s.step(json!({"do": "registry"}));
    let good = json!({"id": "fuzz", "capabilities": ["falsification", "authorization_boundary"],
        "evidence_class": "MEASURED", "cost": "medium", "level": 2});
    let added = s.step(json!({"do": "register_verifier", "data": good}));
    let mut refused = Vec::new();
    for (key, value) in [
        ("id", json!(" ")),
        ("capabilities", json!([])),
        ("capabilities", json!(["magic"])),
        ("capabilities", json!("unit")),
        ("evidence_class", json!("SURE")),
        ("cost", json!("free")),
        ("level", json!(9)),
        ("ecosystems", json!([""])),
        ("required_inputs", json!("x")),
    ] {
        let mut bad = good.clone();
        bad[key] = value;
        refused.push(s.step(json!({"do": "register_verifier", "data": bad})));
    }
    refused.push(s.step(json!({"do": "register_verifier", "data": {"id": "x"}})));
    let mut manual = good.clone();
    manual["evidence_class"] = "DETERMINISTIC".into();
    manual["cost"] = "manual".into();
    refused.push(s.step(json!({"do": "register_verifier", "data": manual})));
    let mut exact = good.clone();
    exact["id"] = "exact".into();
    exact["evidence_class"] = "DETERMINISTIC".into();
    let exact = s.step(json!({"do": "register_verifier", "data": exact}));
    let mut deeper = good;
    deeper["level"] = 3.into();
    deeper["ecosystems"] = json!(["python"]);
    deeper["supports_incremental"] = true.into();
    s.step(json!({"do": "register_verifier", "data": deeper}));
    s.step(json!({"do": "registry"}));
    let data = work(
        json!(["src"]),
        "HIGH",
        json!([
            verifier("fuzz", json!(PASSES), json!([0])),
            verifier("unheard-of", json!(PASSES), json!([0])),
        ]),
    );
    let held = Held::new(&mut s, data);
    s.step(json!({"do": "write", "path": "src/session.py", "text": "x = 1\n"}));
    held.call(&mut s, "assure");
    held.views(&mut s);
    let results = run("registry", s);
    assert_eq!(code(&results[added]), "OK");
    assert_eq!(code(&results[exact]), "OK");
    for step in refused {
        assert_eq!(code(&results[step]), "INVALID_CAPABILITY");
    }
}

#[test]
fn the_engine_is_turned_on_and_back_off() {
    let mut s = Builder::default();
    s.step(json!({"do": "schema", "version": "1"}));
    let data = work(
        json!(["app.py"]),
        "HIGH",
        json!([verifier("unit", json!(HOLDS), json!([0]))]),
    );
    let held = Held::new(&mut s, data);
    let disabled = held.call(&mut s, "compile");
    held.views(&mut s);
    held.call(&mut s, "verify");
    s.step(json!({"do": "migration_plan"}));
    let migrated = s.step(json!({"do": "migrate"}));
    held.views(&mut s);
    held.call(&mut s, "assure");
    held.call(&mut s, "checkpoint");
    let owed = held.call(&mut s, "complete");
    let migration = json!({"$ref": [migrated, "migration_id"]});
    s.step(json!({"do": "rollback", "id": migration, "reason": ""}));
    let back = s.step(json!({"do": "rollback", "id": migration, "reason": "too strict"}));
    let twice = s.step(json!({"do": "rollback", "id": migration, "reason": "again"}));
    held.views(&mut s);
    s.step(json!({"do": "migrate"}));
    held.views(&mut s);
    s.step(json!({"do": "schema", "version": "1"}));
    let done = held.call(&mut s, "complete");
    s.step(json!({"do": "migrate"}));
    let debt = held.call(&mut s, "integrity");
    let results = run("migration", s);
    assert_eq!(code(&results[disabled]), "ASSURANCE_DISABLED");
    assert_eq!(code(&results[owed]), "PROOF_DEBT");
    assert_eq!(results[back]["ok"]["schema_version"], "1");
    assert_eq!(code(&results[twice]), "INVALID_MIGRATION");
    assert_eq!(code(&results[done]), "OK");
    assert_eq!(code(&results[debt]), "OK");
}

#[test]
fn stored_state_that_lies_is_found() {
    let mut s = Builder::default();
    let data = work(
        json!(["app.py"]),
        "HIGH",
        json!([verifier("unit", json!(HOLDS), json!([0]))]),
    );
    let held = Held::new(&mut s, data);
    let plan = held.call(&mut s, "compile");
    held.call(&mut s, "assure");
    let put =
        |kind: &str, data: Value| json!({"do": "put", "kind": kind, "merge": true, "data": data});
    s.step(put(
        "obligation",
        json!({"id": obligation(plan, 0), "status": "VERIFIED"}),
    ));
    s.step(put(
        "obligation",
        json!({"id": obligation(plan, 1), "status": "WAIVED"}),
    ));
    s.step(
        json!({"do": "put", "kind": "evidence", "data": {"id": "EVD-odd", "task_id": "none",
        "evidence_class": "DETERMINISTIC", "judgment": "ACCEPTED", "obligation_ids": ["x"]}}),
    );
    s.step(
        json!({"do": "put", "kind": "assurance_plan", "data": {"id": "PLN-odd",
        "task_id": held.task, "obligations": ["PO-gone"], "created_at": 1}}),
    );
    s.step(put("task", json!({"id": held.task, "state": "COMPLETED"})));
    let found = held.call(&mut s, "integrity");
    let results = run("lies", s);
    let findings = results[found]["ok"]["findings"].as_array().unwrap();
    assert!(findings.len() >= 5, "{findings:?}");
}

pub const COMMIT: [&str; 4] = ["commit", "-qam", "work", "--allow-empty"];

#[test]
fn a_workspace_is_proven_merged_and_removed() {
    let mut s = Builder::default();
    let data = work(
        json!(["app.py"]),
        "LOW",
        json!([verifier("unit", json!(HOLDS), json!([0]))]),
    );
    let held = Held::planned(&mut s, data);
    s.step(json!({"do": "write", "path": "app.py", "text": "dirty\n"}));
    let dirty = held.call(&mut s, "create_workspace");
    s.step(json!({"do": "git", "arguments": ["checkout", "-q", "app.py"]}));
    let created = held.call(&mut s, "create_workspace");
    let twice = held.call(&mut s, "create_workspace");
    held.claim(&mut s);
    s.step(json!({"do": "write", "in": held.task, "path": "app.py",
        "text": "value = 1\nmore = 2\n"}));
    let unproven = held.call(&mut s, "integration_gate");
    held.call(&mut s, "refresh");
    held.call(&mut s, "assure");
    held.call(&mut s, "checkpoint");
    let separate = held.call(&mut s, "complete");
    let uncommitted = held.call(&mut s, "merge");
    s.step(json!({"do": "git", "in": held.task, "arguments": COMMIT}));
    held.call(&mut s, "integration_gate");
    let busy = held.call(&mut s, "cleanup");
    let merged = held.call(&mut s, "merge");
    let recovered = held.call(&mut s, "merge");
    held.views(&mut s);
    let done = held.call(&mut s, "complete");
    s.step(json!({"do": "proof_current", "task": held.task}));
    let removed = held.call(&mut s, "cleanup");
    held.views(&mut s);
    s.step(json!({"do": "status"}));
    let results = run("merge", s);
    assert_eq!(code(&results[dirty]), "DIRTY_BASELINE");
    assert_eq!(code(&results[created]), "OK");
    assert_eq!(code(&results[twice]), "WORKSPACE_EXISTS");
    assert_eq!(code(&results[unproven]), "MISSING_EVIDENCE");
    assert_eq!(code(&results[separate]), "INTEGRATION_REQUIRED");
    assert_eq!(code(&results[uncommitted]), "DIRTY_WORKSPACE");
    assert_eq!(code(&results[busy]), "WORKSPACE_BUSY");
    assert_eq!(results[merged]["ok"]["merge_performed"], true);
    assert_eq!(results[recovered]["ok"]["recovered"], true);
    assert_eq!(results[done]["ok"]["state"], "COMPLETED");
    assert_eq!(results[removed]["ok"]["status"], "REMOVED");
}

#[test]
fn a_workspace_follows_a_moving_baseline_or_stays_as_it_was() {
    let mut s = Builder::default();
    let data = work(
        json!(["app.py"]),
        "LOW",
        json!([verifier("unit", json!(HOLDS), json!([0]))]),
    );
    let held = Held::planned(&mut s, data);
    held.call(&mut s, "create_workspace");
    held.claim(&mut s);
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmain = 1\n"}));
    held.call(&mut s, "refresh");
    s.step(json!({"do": "git", "arguments": COMMIT}));
    let forward = held.call(&mut s, "refresh");
    held.call(&mut s, "changed_paths");
    s.step(json!({"do": "write", "in": held.task, "path": "app.py",
        "text": "value = 1\ntask = 1\n"}));
    let dirty = held.call(&mut s, "refresh");
    held.call(&mut s, "verify");
    s.step(json!({"do": "git", "in": held.task, "arguments": COMMIT}));
    s.step(json!({"do": "write", "path": "notes.txt", "text": "stray\n"}));
    let stray = held.call(&mut s, "merge");
    s.step(json!({"do": "remove", "path": "notes.txt"}));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmain = 2\n"}));
    s.step(json!({"do": "git", "arguments": COMMIT}));
    let moved = held.call(&mut s, "merge");
    let conflict = held.call(&mut s, "refresh");
    let clean = s.step(json!({"do": "git", "in": held.task,
        "arguments": ["diff", "--exit-code", "HEAD"]}));
    held.call(&mut s, "changed_paths");
    let results = run("refresh", s);
    assert_eq!(code(&results[forward]), "OK");
    assert_eq!(code(&results[dirty]), "DIRTY_WORKSPACE");
    assert_eq!(code(&results[stray]), "BASELINE_CHANGED");
    assert_eq!(code(&results[moved]), "BASELINE_CHANGED");
    assert_eq!(code(&results[conflict]), "OS");
    assert_eq!(code(&results[clean]), "OK");
}

#[test]
fn completion_checks_the_checkpoint_and_the_artefact() {
    let mut s = Builder::default();
    let data = work(
        json!(["app.py"]),
        "LOW",
        json!([
            verifier("unit", json!(UNIT), json!([0])),
            verifier("unit", HOLDS, json!([0]))
        ]),
    );
    let held = Held::new(&mut s, data);
    s.step(json!({"do": "verify", "task": held.task, "session": held.session, "verifiers": [1]}));
    let partial = held.call(&mut s, "complete");
    held.call(&mut s, "verify");
    let saved = held.call(&mut s, "checkpoint");
    s.step(json!({"do": "put", "kind": "checkpoint", "merge": true,
        "data": {"id": id(saved), "content_hash": "0"}}));
    held.call(&mut s, "complete");
    s.step(json!({"do": "symlink", "path": ".agentic/control/evidence-link", "target": "x"}));
    held.views(&mut s);
    let results = run("completion", s);
    assert_ne!(code(&results[partial]), "OK");
}
