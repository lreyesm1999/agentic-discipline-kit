//! Directed scripts: each service on its accepted and refused paths, with what v2 answered
//! asserted as well, so a script that stops reaching its case is noticed.

use crate::common::{Builder, Case, Scratch, compare, entity, id, session};
use serde_json::{Value, json};

pub fn project() -> Value {
    json!({
        "app.py": "value = 1\n",
        "test_app.py": "import app\nassert app.value == 1",
        "brief.md": "# Brief\r\nValue is one\r\n",
        "docs/guide.md": "Guide\n",
        "policies/quality.md": "Keep it simple\n",
        "empty.txt": "",
    })
}

pub const UNIT: [&str; 3] = ["python", "-B", "test_app.py"];

pub fn contract(scope: Value, requirements: Value, dependencies: Value) -> Value {
    json!({
        "objective": "Verify value",
        "scope": scope,
        "out_of_scope": ["deployment"],
        "requirements": requirements,
        "acceptance": ["Value is one"],
        "dependencies": dependencies,
        "boundaries": ["value API"],
        "context": [],
        "verification": [{"kind": "unit", "command": UNIT, "acceptance": [0]}],
        "required_evidence": ["unit"],
        "rollback": "Revert app.py",
        "definition_of_done": "Current proof and checkpoint",
        "risk": "LOW",
        "budget": {
            "max_runtime": 30, "max_retries": 2, "max_files": 2,
            "max_lines": 6, "max_external_calls": 0, "max_cost": 0,
        },
    })
}

pub fn knowledge_entity(graph: &str, name: &str, authority: &str) -> Value {
    json!({
        "graph": graph, "type": graph, "name": name, "source_ref": "brief.md",
        "authority": authority, "confidence": 1, "observation": "DECLARED",
    })
}

pub fn claim(subject: Value, value: Value, authority: &str) -> Value {
    json!({
        "subject": subject, "predicate": "retention_days", "value": value,
        "source_ref": "brief.md", "authority": authority, "confidence": 0.5,
        "observation": "DECLARED",
    })
}

pub fn progress(next: &str) -> Value {
    json!({
        "completed_work": ["measured"], "modified_files": ["app.py"], "commands_run": [],
        "tests_run": [], "test_results": [], "failures": [], "discoveries": [],
        "assumptions": [], "pending_issues": [], "current_hypothesis": "ñ",
        "next_action": next,
    })
}

pub fn run(name: &str, script: Builder) -> Vec<Value> {
    let scratch = Scratch::new(name);
    let case = Case {
        name: name.into(),
        root: scratch.0.join("project"),
        files: project(),
        script: script.0,
    };
    let steps = case.script.clone();
    let results = compare(&[case]).remove(0);
    for (index, (step, result)) in steps.iter().zip(&results).enumerate() {
        // Shown when the test fails: which steps were refused, and why.
        if !result["error"].is_null() {
            println!("{index} {}: {result}", step["do"]);
        }
    }
    results
}

pub fn code(result: &Value) -> &str {
    result["error"].as_str().unwrap_or("OK")
}

#[test]
fn a_task_goes_from_plan_to_proof_and_back() {
    let mut s = Builder::default();
    let applied = s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
            knowledge_entity("requirement", "Value", "human"),
            knowledge_entity("decision", "Keep it", "contract"),
            knowledge_entity("evidence", "Note", "verified"),
        ]}),
    );
    let requirement = entity(applied, 0);
    let task = s.step(json!({"do": "create_task", "contract":
        contract(json!(["app.py", "test_app.py"]), json!([requirement]), json!([]))}));
    let blocked = s.step(json!({"do": "ready", "task": id(task)}));
    s.step(json!({"do": "readiness", "task": id(task)}));
    s.step(json!({"do": "approve_command", "command": UNIT}));
    s.step(json!({"do": "approve_command", "command": UNIT}));
    s.step(json!({"do": "ready", "task": id(task)}));
    s.step(json!({"do": "ready_tasks"}));
    let agent = s.step(json!({"do": "join", "name": "Ada", "capabilities": ["code"]}));
    let lease =
        s.step(json!({"do": "claim", "task": id(task), "session": session(agent), "seconds": 60}));
    let twice =
        s.step(json!({"do": "claim", "task": id(task), "session": session(agent), "seconds": 60}));
    s.step(json!({"do": "heartbeat", "task": id(task), "session": session(agent), "seconds": 120}));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\r\nother = 2\rthird = 3"}));
    s.step(json!({"do": "changed_paths", "task": id(task)}));
    s.step(json!({"do": "check_changes", "task": id(task)}));
    s.step(json!({"do": "binding", "task": id(task)}));
    let unproven = s.step(json!({"do": "completion_proof", "task": id(task)}));
    s.step(json!({"do": "evidence", "task": id(task), "verifier": 0, "result": "FAIL", "exit_code": 1}));
    let failing = s.step(json!({"do": "context", "task": id(task), "budget": 200_000}));
    s.step(json!({"do": "advance", "seconds": 1}));
    let evidence = s.step(json!({"do": "evidence", "task": id(task), "verifier": 0, "result": "PASS", "exit_code": 0}));
    let proof = s.step(json!({"do": "completion_proof", "task": id(task)}));
    s.step(json!({"do": "checkpoint", "task": id(task), "session": session(agent), "data": progress("finish")}));
    s.step(json!({"do": "resume", "task": id(task), "session": session(agent), "budget": 200_000}));
    let cited = |index: usize| {
        let mut data = claim(entity(applied, 0), json!(30), "verified");
        data["observation"] = "VERIFIED".into();
        data["evidence_refs"] = json!([id(evidence)]);
        data["acceptance_index"] = json!(index);
        json!({"do": "record_claim", "data": data})
    };
    let verified = s.step(cited(0));
    let unrelated = s.step(cited(1));
    s.step(json!({"do": "put", "kind": "task", "merge": true, "data":
        {"id": id(task), "state": "COMPLETED", "proof": [id(evidence)]}}));
    let live = s.step(json!({"do": "proof_current", "task": id(task)}));
    s.step(json!({"do": "status"}));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 2\n"}));
    let stale = s.step(json!({"do": "proof_current", "task": id(task)}));
    let outdated = s.step(cited(0));
    s.step(json!({"do": "resume", "task": id(task), "session": session(agent), "budget": 200_000}));
    let invalidated = s.step(json!({"do": "invalidate"}));
    let status = s.step(json!({"do": "status"}));
    let after = s.step(cited(0));
    let results = run("life", s);

    assert_eq!(code(&results[blocked]), "NOT_READY");
    assert_eq!(code(&results[lease]), "OK");
    assert_eq!(code(&results[twice]), "NOT_READY");
    assert_eq!(code(&results[unproven]), "MISSING_EVIDENCE");
    let failures = &results[failing]["ok"]["mandatory"]["current_failures"];
    assert_eq!(failures[0]["output"]["exit_code"], 1);
    assert_eq!(results[proof]["ok"], json!([results[evidence]["ok"]["id"]]));
    assert_eq!(results[verified]["ok"]["disposition"], "CANONICAL");
    assert_eq!(code(&results[unrelated]), "UNRELATED_EVIDENCE");
    assert_eq!(code(&results[outdated]), "UNPROVEN_CLAIM");
    assert_eq!(results[live]["ok"], true);
    assert_eq!(results[stale]["ok"], false);
    assert_eq!(
        results[invalidated]["ok"]["invalidated"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        results[status]["ok"]["tasks"][0]["state"],
        "NEEDS_REVALIDATION"
    );
    assert_eq!(results[status]["ok"]["claims"][0]["disposition"], "STALE");
    assert_eq!(code(&results[after]), "UNPROVEN_CLAIM");
}

#[test]
fn leases_expire_except_under_a_running_verifier() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": UNIT}));
    let one = s.step(
        json!({"do": "create_task", "contract": contract(json!(["app.py"]), json!([]), json!([]))}),
    );
    let two = s.step(
        json!({"do": "create_task", "contract": contract(json!(["docs"]), json!([]), json!([]))}),
    );
    s.step(json!({"do": "ready", "task": id(one)}));
    s.step(json!({"do": "ready", "task": id(two)}));
    let ada = s.step(json!({"do": "join", "name": "Ada", "capabilities": ["code"]}));
    let bob = s.step(json!({"do": "join", "name": "Bob", "capabilities": ["testing"]}));
    for seconds in [0, 3601, -1] {
        s.step(
            json!({"do": "claim", "task": id(one), "session": session(ada), "seconds": seconds}),
        );
    }
    s.step(json!({"do": "claim", "task": id(one), "session": session(ada), "seconds": 10}));
    let stranger =
        s.step(json!({"do": "claim", "task": id(one), "session": "nobody", "seconds": 10}));
    let parallel =
        s.step(json!({"do": "claim", "task": id(two), "session": session(bob), "seconds": 10}));
    let not_owner =
        s.step(json!({"do": "heartbeat", "task": id(one), "session": session(bob), "seconds": 10}));
    s.step(json!({"do": "advance", "seconds": 9.75}));
    s.step(json!({"do": "heartbeat", "task": id(one), "session": session(ada), "seconds": 10}));
    s.step(json!({"do": "advance", "seconds": 10}));
    let lost =
        s.step(json!({"do": "heartbeat", "task": id(one), "session": session(ada), "seconds": 10}));
    s.step(json!({"do": "status"}));
    let taken =
        s.step(json!({"do": "claim", "task": id(one), "session": session(bob), "seconds": 5}));
    s.step(json!({"do": "put", "kind": "task", "merge": true, "data":
        {"id": id(one), "state": "VERIFYING", "active_run": "RUN-1", "active_run_deadline": 1_700_000_100.5}}));
    let busy =
        s.step(json!({"do": "release", "task": id(one), "session": session(bob), "blocker": null}));
    let running =
        s.step(json!({"do": "transition", "task": id(one), "to": "CANCELLED", "reason": "stop"}));
    s.step(json!({"do": "advance", "seconds": 30}));
    let held = s.step(json!({"do": "status"}));
    s.step(json!({"do": "advance", "seconds": 100}));
    let freed = s.step(json!({"do": "status"}));
    s.step(json!({"do": "claim", "task": id(one), "session": session(ada), "seconds": 60}));
    let blocked = s.step(json!({"do": "release", "task": id(one), "session": session(ada), "blocker": "Which value?"}));
    s.step(json!({"do": "ready", "task": id(one)}));
    s.step(json!({"do": "resolve_blocker", "task": id(one), "decision": " "}));
    s.step(json!({"do": "resolve_blocker", "task": id(one), "decision": "One"}));
    s.step(json!({"do": "resolve_blocker", "task": id(one), "decision": "One"}));
    s.step(json!({"do": "ready", "task": id(one)}));
    s.step(json!({"do": "context", "task": id(one), "budget": 200_000}));
    s.step(json!({"do": "claim", "task": id(one), "session": session(ada), "seconds": 60}));
    s.step(json!({"do": "transition", "task": id(one), "to": "SUPERSEDED", "reason": "replaced"}));
    s.step(json!({"do": "transition", "task": id(one), "to": "CANCELLED", "reason": "again"}));
    s.step(json!({"do": "transition", "task": "missing", "to": "READY", "reason": "x"}));
    s.step(json!({"do": "transition", "task": "missing", "to": "CANCELLED", "reason": "x"}));
    s.step(json!({"do": "status"}));
    let results = run("leases", s);

    assert_eq!(code(&results[stranger]), "UNAUTHORIZED");
    assert_eq!(code(&results[parallel]), "PARALLEL_CONFLICT");
    assert_eq!(code(&results[not_owner]), "LEASE_LOST");
    assert_eq!(code(&results[lost]), "LEASE_LOST");
    assert_eq!(code(&results[taken]), "OK");
    assert_eq!(code(&results[busy]), "VERIFICATION_BUSY");
    assert_eq!(code(&results[running]), "INVALID_TRANSITION");
    assert_eq!(results[held]["ok"]["task_counts"]["VERIFYING"], 1);
    assert_eq!(results[freed]["ok"]["task_counts"]["READY"], 2);
    assert_eq!(results[blocked]["ok"]["state"], "BLOCKED");
}

#[test]
fn isolated_workspaces_allow_parallel_claims() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": UNIT}));
    let mut tasks = Vec::new();
    for (scope, boundary) in [("app.py", "a"), ("docs", "b"), ("test_app.py", "a")] {
        let mut data = contract(json!([scope]), json!([]), json!([]));
        data["boundaries"] = json!([boundary]);
        let task = s.step(json!({"do": "create_task", "contract": data}));
        s.step(json!({"do": "ready", "task": id(task)}));
        tasks.push(task);
    }
    let ada = s.step(json!({"do": "join", "name": "Ada", "capabilities": ["code"]}));
    s.step(
        json!({"do": "put", "kind": "workspace", "merge": false, "data":
        {"id": "WSP-lost", "path": "/nowhere/else", "status": "ACTIVE"}}),
    );
    s.step(json!({"do": "put", "kind": "task", "merge": true, "data": {"id": id(tasks[0]), "workspace_id": "WSP-lost"}}));
    let lost = s
        .step(json!({"do": "claim", "task": id(tasks[0]), "session": session(ada), "seconds": 60}));
    s.step(json!({"do": "changed_paths", "task": id(tasks[0])}));
    s.step(json!({"do": "proof_current", "task": id(tasks[0])}));
    s.step(json!({"do": "put", "kind": "workspace", "merge": true, "data": {"id": "WSP-lost", "status": "REMOVED"}}));
    s.step(json!({"do": "put", "kind": "task", "merge": true, "data":
        {"id": id(tasks[0]), "integration": {"merge_performed": true, "merged_files": {"a": "b"}, "status": "MERGED"}}}));
    let first = s
        .step(json!({"do": "claim", "task": id(tasks[0]), "session": session(ada), "seconds": 60}));
    s.step(json!({"do": "context", "task": id(tasks[0]), "budget": 200_000}));
    // The other two borrow the same removed-and-merged workspace, so only the contracts decide.
    for task in &tasks[1..] {
        s.step(json!({"do": "put", "kind": "task", "merge": true, "data":
            {"id": id(*task), "workspace_id": "WSP-lost", "integration": {"merge_performed": true}}}));
    }
    let safe = s
        .step(json!({"do": "claim", "task": id(tasks[1]), "session": session(ada), "seconds": 60}));
    let shared = s
        .step(json!({"do": "claim", "task": id(tasks[2]), "session": session(ada), "seconds": 60}));
    let results = run("workspaces", s);
    assert_eq!(code(&results[lost]), "WORKSPACE_LOST");
    assert_eq!(code(&results[first]), "OK");
    assert_eq!(code(&results[safe]), "OK");
    assert_eq!(code(&results[shared]), "PARALLEL_CONFLICT");
}

#[test]
fn knowledge_is_versioned_linked_and_retired() {
    let mut s = Builder::default();
    let stale = s.step(json!({"do": "apply", "behind": -1, "reason": "late", "changes": [knowledge_entity("requirement", "A", "human")]}));
    s.step(json!({"do": "apply", "behind": 0, "reason": "\u{1c}", "changes": [knowledge_entity("requirement", "A", "human")]}));
    s.step(json!({"do": "apply", "behind": 0, "reason": "none", "changes": []}));
    let seed = s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
            knowledge_entity("requirement", "Straße \"quoted\"", "human"),
            knowledge_entity("requirement", "Second-part", "contract"),
            knowledge_entity("evidence", "Third", "verified"),
            knowledge_entity("code", "Fourth", "inference"),
        ]}),
    );
    let node = |index| entity(seed, index);
    let mut last = 0;
    for (source, target, relation) in [
        (node(0), node(1), "depends_on"),
        (node(0), node(1), "depends_on"),
        (node(1), node(2), "depends_on"),
        (node(2), node(0), "depends_on"),
        (node(0), node(0), "affects"),
        (node(0), node(1), "likes"),
        (node(0), node(3), "implemented_by"),
        (node(0), node(3), "verified_by"),
        (node(3), node(2), "evidenced_by"),
        (node(0), node(1), "implemented_by"),
        (node(0), node(1), "claimed_by"),
        (node(0), node(1), "blocked_by"),
        (json!("missing"), node(2), "affects"),
    ] {
        last =
            s.step(json!({"do": "link", "source": source, "target": target, "relation": relation}));
    }
    let cycle = last - 9;
    for (direction, depth) in [
        ("in", 0),
        ("in", 1),
        ("in", 20),
        ("out", 2),
        ("out", 21),
        ("up", 1),
    ] {
        s.step(json!({"do": "impact", "id": node(2), "direction": direction, "depth": depth}));
        s.step(json!({"do": "impact", "id": node(0), "direction": direction, "depth": depth}));
    }
    let retired =
        s.step(json!({"do": "lifecycle", "id": node(1), "state": "DEPRECATED", "reason": "old"}));
    s.step(json!({"do": "lifecycle", "id": node(1), "state": "ACTIVE", "reason": "old"}));
    let gone =
        s.step(json!({"do": "lifecycle", "id": node(0), "state": "DEPRECATED", "reason": "old"}));
    let mut revived = knowledge_entity("requirement", "Again", "human");
    revived["id"] = node(0);
    revived["expected_version"] = json!(2);
    let resurrected =
        s.step(json!({"do": "apply", "behind": 0, "reason": "back", "changes": [revived]}));
    s.step(json!({"do": "link", "source": node(3), "target": node(0), "relation": "depends_on"}));
    let mut wrong = knowledge_entity("code", "Fourth again", "inference");
    wrong["id"] = node(3);
    for expected in [
        json!(null),
        json!(7),
        json!("1"),
        json!(1.5),
        json!(1.0),
        json!(1),
    ] {
        wrong["expected_version"] = expected;
        s.step(json!({"do": "apply", "behind": 0, "reason": "edit", "changes": [wrong]}));
    }
    for (text, graph, historical, limit, at) in [
        ("", json!(null), false, 50, json!(null)),
        ("", json!(null), true, 50, json!(null)),
        ("", json!("requirement"), true, 1, json!(null)),
        ("brief", json!("code"), true, 50, json!(null)),
        ("\"quoted\" OR", json!(null), true, 50, json!(null)),
        ("straße", json!(null), true, 50, json!(null)),
        ("STRASSE", json!(null), true, 50, json!(1)),
        ("second", json!(null), false, 50, json!(1)),
        ("second part", json!(null), true, 50, json!(null)),
        ("", json!(null), false, 500, json!(0)),
        ("", json!(null), false, 0, json!(null)),
        ("", json!(null), false, 501, json!(null)),
        ("", json!("nope"), false, 5, json!(null)),
        ("", json!(null), false, 5, json!(99)),
        ("", json!(null), false, 5, json!(-1)),
    ] {
        s.step(json!({"do": "query", "text": text, "graph": graph, "historical": historical, "limit": limit, "at_version": at}));
    }
    s.step(json!({"do": "status"}));
    let results = run("knowledge", s);
    assert_eq!(code(&results[stale]), "VERSION_CONFLICT");
    assert_eq!(code(&results[cycle]), "CYCLE");
    assert_eq!(code(&results[retired]), "RETIRED_DEPENDENCY");
    assert_eq!(code(&results[gone]), "OK");
    assert_eq!(code(&results[resurrected]), "RESURRECTION_BLOCKED");
}

#[test]
fn claims_follow_authority_and_the_owner_decides() {
    let mut s = Builder::default();
    let seed = s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
            knowledge_entity("requirement", "Retention", "human"),
        ]}),
    );
    let subject = entity(seed, 0);
    let mut claims = Vec::new();
    for (value, authority) in [
        (json!(30), "verified"),
        (json!(30.0), "verified"),
        (json!(45), "human"),
        (json!(60), "human"),
        (json!(60), "inference"),
        (json!("x"), "wrong"),
    ] {
        claims.push(
            s.step(json!({"do": "record_claim", "data": claim(subject.clone(), value, authority)})),
        );
    }
    s.step(json!({"do": "record_claim", "data": claim(json!("missing"), json!(1), "human")}));
    s.step(json!({"do": "record_claim", "data": {"subject": subject}}));
    // The id of a proof obligation follows from its task, so an agent could take it first.
    let mut taken = claim(json!("missing"), json!(1), "human");
    taken["id"] = "PO-0123456789abcdef".into();
    let taken = s.step(json!({"do": "record_claim", "data": taken}));
    let mut unproven = claim(subject.clone(), json!(30), "verified");
    unproven["observation"] = "VERIFIED".into();
    s.step(json!({"do": "record_claim", "data": unproven}));
    unproven["evidence_refs"] = json!(["EVD-none"]);
    s.step(json!({"do": "record_claim", "data": unproven}));
    let task = s.step(json!({"do": "create_task", "contract": contract(json!(["app.py"]), json!([subject]), json!([]))}));
    let conflicted = s.step(json!({"do": "readiness", "task": id(task)}));
    s.step(json!({"do": "resolve_claim", "id": id(claims[2]), "reason": ""}));
    let resolved =
        s.step(json!({"do": "resolve_claim", "id": id(claims[2]), "reason": "Owner says 45"}));
    s.step(json!({"do": "readiness", "task": id(task)}));
    s.step(json!({"do": "binding", "task": id(task)}));
    s.step(json!({"do": "lifecycle", "id": subject, "state": "ARCHIVED", "reason": "done"}));
    s.step(json!({"do": "invalidate"}));
    s.step(json!({"do": "resolve_claim", "id": id(claims[3]), "reason": "late"}));
    s.step(json!({"do": "record_claim", "data": claim(subject.clone(), json!(1), "human")}));
    s.step(json!({"do": "create_task", "contract": contract(json!(["app.py"]), json!([subject]), json!([]))}));
    let results = run("claims", s);
    assert_eq!(code(&results[taken]), "RESERVED_ID");
    assert_eq!(results[claims[2]]["ok"]["disposition"], "CANONICAL");
    assert_eq!(results[claims[3]]["ok"]["disposition"], "CONFLICTING");
    assert_eq!(results[conflicted]["ok"]["status"], "BLOCKED");
    assert_eq!(results[resolved]["ok"]["disposition"], "CANONICAL");
}

#[test]
fn proof_reaches_through_dependencies_and_notices_tampering() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": UNIT}));
    let base = s.step(
        json!({"do": "create_task", "contract": contract(json!(["app.py"]), json!([]), json!([]))}),
    );
    let evidence = s.step(json!({"do": "evidence", "task": id(base), "verifier": 0, "result": "PASS", "exit_code": 0}));
    s.step(json!({"do": "put", "kind": "task", "merge": true, "data": {"id": id(base), "state": "COMPLETED", "proof": [id(evidence)]}}));
    let next = s.step(json!({"do": "create_task", "contract": contract(json!(["docs"]), json!([]), json!([id(base)]))}));
    let open = s.step(json!({"do": "ready", "task": id(next)}));
    s.step(json!({"do": "binding", "task": id(next)}));
    s.step(json!({"do": "proof_current", "task": id(base)}));
    let forged = s.step(json!({"do": "put", "kind": "evidence", "merge": true, "data": {"id": id(evidence), "artifact_hash": "0"}}));
    let tampered = s.step(json!({"do": "proof_current", "task": id(base)}));
    let closed = s.step(json!({"do": "readiness", "task": id(next)}));
    s.step(json!({"do": "status"}));
    s.step(json!({"do": "create_task", "contract": contract(json!(["docs"]), json!([]), json!(["TASK-none"]))}));
    let results = run("proof", s);
    assert_eq!(code(&results[open]), "OK");
    assert_eq!(code(&results[forged]), "OK");
    assert_eq!(results[tampered]["ok"], false);
    assert_eq!(results[closed]["ok"]["status"], "BLOCKED");
}

#[test]
fn measurement_ignores_state_and_refuses_links() {
    let mut s = Builder::default();
    s.step(json!({"do": "measure", "scope": null}));
    for (path, text) in [
        (".env.local", "x"),
        ("a/.venv/b", "x"),
        ("deep/ID_RSA", "x"),
        ("k.pem", "x"),
        (".coverage.host", "x"),
        ("artifacts/out", "x"),
        ("deep/ünï code.txt", "a\rb\n\nc"),
        (".agentic/notes.md", "kept\n"),
        ("docs/x.egg-info/y", "x"),
        (".key", "kept"),
    ] {
        s.step(json!({"do": "write", "path": path, "text": text}));
    }
    s.step(json!({"do": "measure", "scope": null}));
    s.step(json!({"do": "measure", "scope": ["docs", "deep"]}));
    s.step(json!({"do": "measure", "scope": []}));
    s.step(json!({"do": "validate_inputs", "scope": ["docs", "."]}));
    s.step(json!({"do": "validate_inputs", "scope": [".env"]}));
    s.step(json!({"do": "validate_inputs", "scope": ["not/there"]}));
    s.step(json!({"do": "symlink", "path": "docs/link", "target": "../app.py"}));
    s.step(json!({"do": "symlink", "path": "linked", "target": "docs"}));
    s.step(json!({"do": "measure", "scope": null}));
    s.step(json!({"do": "validate_inputs", "scope": ["app.py"]}));
    let linked = s.step(json!({"do": "validate_inputs", "scope": ["docs"]}));
    let through = s.step(json!({"do": "validate_inputs", "scope": ["linked/guide.md"]}));
    let results = run("measure", s);
    assert_eq!(code(&results[linked]), "UNTRACKED_INPUT");
    assert_eq!(code(&results[through]), "UNTRACKED_INPUT");
}

#[test]
fn changes_outside_the_contract_are_refused() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": UNIT}));
    let ada = s.step(json!({"do": "join", "name": "Ada", "capabilities": ["code"]}));
    let mut data = contract(json!(["."]), json!([]), json!([]));
    data["capabilities"] = json!(["code"]);
    data["assumptions"] = json!(["offline"]);
    let task = s.step(json!({"do": "create_task", "contract": data}));
    s.step(json!({"do": "ready", "task": id(task)}));
    s.step(json!({"do": "claim", "task": id(task), "session": session(ada), "seconds": 60}));
    let mut expected = Vec::new();
    for (path, text, code) in [
        ("app.py", "1\n2\n3\n", "OK"),
        ("docs/new.md", "1\n2\n3\n4\n5\n6\n7\n", "BUDGET_EXCEEDED"),
        ("docs/new.md", "", "OK"),
        ("docs/third.md", "", "BUDGET_EXCEEDED"),
    ] {
        s.step(json!({"do": "write", "path": path, "text": text}));
        expected.push((
            s.step(json!({"do": "check_changes", "task": id(task)})),
            code,
        ));
    }
    s.step(json!({"do": "remove", "path": "docs/third.md"}));
    s.step(json!({"do": "remove", "path": "docs/new.md"}));
    s.step(json!({"do": "write", "path": "policies/quality.md", "text": "Weaker\n"}));
    expected.push((
        s.step(json!({"do": "check_changes", "task": id(task)})),
        "PROTECTED_CHANGE",
    ));
    s.step(json!({"do": "completion_proof", "task": id(task)}));
    let results = run("changes", s);
    for (step, wanted) in expected {
        assert_eq!(
            code(&results[step]) == "OK",
            wanted == "OK",
            "{}",
            results[step]
        );
    }
}

#[test]
fn the_intelligence_handoff_blocks_and_binds() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": UNIT}));
    let task = s.step(
        json!({"do": "create_task", "contract": contract(json!(["app.py"]), json!([]), json!([]))}),
    );
    // Ids are counted, so the handoff can name the task before v2 creates it.
    let results = {
        let mut probe = Builder::default();
        probe.0.clone_from(&s.0);
        run("handoff-probe", probe)
    };
    let name = results[task]["ok"]["id"].as_str().unwrap().to_owned();
    let folder = ".agentic/intelligence";
    let put = |s: &mut Builder, file: &str, text: String| {
        s.step(json!({"do": "write", "path": format!("{folder}/{file}"), "text": text}));
        s.step(json!({"do": "intelligence", "task": id(task)}));
        s.step(json!({"do": "readiness", "task": id(task)}))
    };
    put(
        &mut s,
        "readiness.json",
        json!({"ready": true, "blockers": [{"code": "x", "id": "y"}]}).to_string(),
    );
    put(
        &mut s,
        "readiness.json",
        json!({"ready": false, "blockers": [{"code": 1}]}).to_string(),
    );
    put(
        &mut s,
        "readiness.json",
        json!({"ready": false, "blockers": [
            {"code": "missing_research", "id": "elsewhere"}, {"code": "gap", "id": name},
            {"code": "pair", "id": "n9,n1"}, {"code": "other", "id": "n7"},
        ]})
        .to_string(),
    );
    put(
        &mut s,
        "latest-context.json",
        json!({"root_id": "other", "items": []}).to_string(),
    );
    put(
        &mut s,
        "latest-context.json",
        json!({"root_id": name, "items": [{"node": {"id": "n1"}}, {}]}).to_string(),
    );
    put(
        &mut s,
        "executable-constraints.jsonl",
        "{\"severity\": \"mandatory\"}\n".into(),
    );
    let bound = put(&mut s, "executable-constraints.jsonl", [
        r#"{"id": "n1", "severity": "mandatory", "normative": true, "weight": 1.50, "é": [1, {"b": 2, "a": null}]}"#,
        "",
        r#"{"id": "n1", "severity": "mandatory"}"#,
        r#"{"id": "n1", "severity": "advisory"}"#,
        r#"{"id": "n2", "severity": "mandatory"}"#,
    ].join("\r\n"));
    s.step(json!({"do": "binding", "task": id(task)}));
    s.step(json!({"do": "context", "task": id(task), "budget": 200_000}));
    let results = run("handoff", s);
    assert_eq!(results[bound]["ok"]["status"], "BLOCKED");
    assert_eq!(
        results[bound - 1]["ok"]["constraints"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn contracts_and_plans_are_refused_alike() {
    let mut s = Builder::default();
    let good = contract(json!(["app.py"]), json!([]), json!([]));
    let mut variants = vec![good.clone()];
    let mut change = |path: &[&str], value: Value| {
        let mut data = good.clone();
        let mut place = &mut data;
        for key in path {
            place = match key.parse::<usize>() {
                Ok(index) => &mut place[index],
                Err(_) => &mut place[*key],
            };
        }
        *place = value;
        variants.push(data);
    };
    for (key, value) in [
        ("objective", json!("\u{1c} ")),
        ("objective", json!(3)),
        ("scope", json!([])),
        ("scope", json!(["../x"])),
        ("scope", json!(["C:/x"])),
        ("scope", json!([""])),
        ("acceptance", json!(["a", "b"])),
        ("risk", json!("EXTREME")),
        ("risk", json!(null)),
        ("verification", json!([])),
        ("required_evidence", json!(["unit", "property"])),
        ("budget", json!([])),
        ("budget", json!({})),
        ("state", json!("COMPLETED")),
        ("assumptions", json!([""])),
        ("capabilities", json!("code")),
        ("priority", json!(5)),
        ("rollback", json!("password=hunter2")),
        ("dependencies", json!(["TASK-none"])),
        ("requirements", json!(["ENTI-none"])),
        ("context", json!(null)),
    ] {
        change(&[key], value);
    }
    for (key, value) in [
        ("kind", json!("other")),
        ("command", json!([])),
        ("command", json!(["a\u{0}b"])),
        ("command", json!([1])),
        ("acceptance", json!([1])),
        ("acceptance", json!([true])),
        ("acceptance", json!([])),
        ("acceptance", json!([0.0])),
        ("inputs", json!([])),
        ("inputs", json!(["../x"])),
        ("inputs", json!(["docs", "app.py"])),
        ("inputs", json!("docs")),
        ("extra", json!(1)),
    ] {
        change(&["verification", "0", key], value);
    }
    change(&["verification", "0"], json!("unit"));
    for (key, value) in [
        ("max_runtime", json!(0)),
        ("max_runtime", json!(3601)),
        ("max_runtime", json!(30.0)),
        ("max_files", json!(0)),
        ("max_lines", json!(-1)),
        ("max_cost", json!(true)),
        ("max_cost", json!(null)),
    ] {
        change(&["budget", key], value);
    }
    let mut missing = good.clone();
    missing
        .as_object_mut()
        .unwrap()
        .retain(|key, _| key != "risk" && key != "budget");
    variants.push(missing);
    let count = variants.len();
    for data in variants {
        s.step(json!({"do": "audit_plan", "contract": data}));
        s.step(json!({"do": "create_task", "contract": data}));
    }
    let entity = knowledge_entity("code", "x", "human");
    for (key, value) in [
        ("graph", json!("nope")),
        ("name", json!(" ")),
        ("type", json!(1)),
        ("authority", json!("me")),
        ("confidence", json!(1.5)),
        ("confidence", json!("1")),
        ("observation", json!("SEEN")),
        ("lifecycle", json!("ACTIVE")),
        ("lifecycle", json!("GONE")),
        ("note", json!({"secret": 1})),
        ("note", json!("api_key=abcdef")),
    ] {
        let mut data = entity.clone();
        data[key] = value;
        s.step(json!({"do": "apply", "behind": 0, "reason": "try", "changes": [data]}));
    }
    s.step(json!({"do": "apply", "behind": 0, "reason": "try", "changes": [{"name": "x"}]}));
    for command in [
        json!([]),
        json!([""]),
        json!(["curl", "password=abc"]),
        json!(["ok"]),
    ] {
        s.step(json!({"do": "approve_command", "command": command}));
    }
    for (name, capabilities) in [
        (" ", json!(["code"])),
        ("A", json!([])),
        ("A", json!(["fly"])),
    ] {
        s.step(json!({"do": "join", "name": name, "capabilities": capabilities}));
    }
    let side = |scope: Value, boundaries: Value, risk: &str| json!({"scope": scope, "boundaries": boundaries, "risk": risk});
    for (left, right) in [
        (
            side(json!(["a/", "b"]), json!([]), "LOW"),
            side(json!(["a/c", "."]), json!([]), "LOW"),
        ),
        (
            side(json!(["a"]), json!(["z", "y"]), "LOW"),
            side(json!(["ab"]), json!(["y", "z"]), "LOW"),
        ),
        (
            side(json!(["a"]), json!(["z"]), "HIGH"),
            side(json!(["b"]), json!([]), "LOW"),
        ),
        (
            side(json!(["a"]), json!([]), "LOW"),
            side(json!(["b"]), json!([]), "STANDARD"),
        ),
    ] {
        s.step(json!({"do": "parallel_safety", "left": left, "right": right}));
    }
    let results = run("contracts", s);
    let accepted = (0..count)
        .filter(|i| code(&results[2 * i + 1]) == "OK")
        .count();
    assert_eq!(accepted, 3, "the original, `priority` and `inputs`");
}

#[test]
fn context_is_whole_or_refused() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": UNIT}));
    let ada = s.step(json!({"do": "join", "name": "Ada", "capabilities": ["code"]}));
    let mut data = contract(json!(["app.py", "docs"]), json!([]), json!([]));
    data["context"] = json!(["app.py"]);
    let task = s.step(json!({"do": "create_task", "contract": data.clone()}));
    data["context"] = json!(["nowhere.md"]);
    let lost = s.step(json!({"do": "create_task", "contract": data}));
    s.step(json!({"do": "ready", "task": id(task)}));
    s.step(json!({"do": "claim", "task": id(task), "session": session(ada), "seconds": 60}));
    let saved = s.step(json!({"do": "checkpoint", "task": id(task), "session": session(ada), "data": progress("next")}));
    s.step(json!({"do": "checkpoint", "task": id(task), "session": session(ada), "data": progress("")}));
    s.step(json!({"do": "checkpoint", "task": id(task), "session": session(ada), "data": {"next_action": "x"}}));
    let mut secret = progress("go");
    secret["discoveries"] = json!(["token: password=abc123"]);
    s.step(json!({"do": "checkpoint", "task": id(task), "session": session(ada), "data": secret}));
    for budget in [0, 100, 4000, 6000, 8000, 16_000, 1_000_000, 1_000_001] {
        s.step(json!({"do": "context", "task": id(task), "budget": budget}));
    }
    let missing = s.step(json!({"do": "context", "task": id(lost), "budget": 16_000}));
    // What `work start` notes in a task is not knowledge that has to exist.
    let notes = json!(["request digest 758a2a53", "acceptance from the request"]);
    s.step(json!({"do": "put", "kind": "task", "merge": true, "data":
        {"id": id(lost), "context": notes.clone()}}));
    let noted = s.step(json!({"do": "context", "task": id(lost), "budget": 16_000}));
    s.step(json!({"do": "write", "path": "app.py", "text": "changed\n"}));
    let resumed = s.step(
        json!({"do": "resume", "task": id(task), "session": session(ada), "budget": 200_000}),
    );
    s.step(json!({"do": "put", "kind": "checkpoint", "merge": true, "data": {"id": id(saved), "content_hash": "0"}}));
    let corrupt = s.step(json!({"do": "context", "task": id(task), "budget": 200_000}));
    let results = run("context", s);
    assert_eq!(code(&results[missing]), "MISSING_CONTEXT");
    assert_eq!(results[noted]["ok"]["mandatory"]["task"]["context"], notes);
    assert_eq!(results[resumed]["ok"]["baseline_changed"], true);
    assert_eq!(code(&results[corrupt]), "CHECKPOINT_CORRUPT");
}
