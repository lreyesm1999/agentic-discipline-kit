//! Scripts that isolate one condition each, written from what mutation testing showed the
//! wider scripts let through.

use crate::common::{Builder, entity, id};
use crate::differential::{claim, code, contract, knowledge_entity, progress, run};
use crate::engine::{COMMIT, FAILS, HOLDS, Held, PASSES, obligation, verifier, work};
use serde_json::{Value, json};

fn unit(scope: &str) -> Value {
    work(
        json!([scope]),
        "LOW",
        json!([verifier("unit", HOLDS, json!([0]))]),
    )
}

fn write(s: &mut Builder, path: &str, text: &str) {
    s.step(json!({"do": "write", "path": path, "text": text}));
}

fn put(s: &mut Builder, kind: &str, data: Value) -> usize {
    s.step(json!({"do": "put", "kind": kind, "merge": true, "data": data}))
}

/// What a step answered, below the envelope of an operation.
fn data(step: usize, path: &[Value]) -> Value {
    let mut whole = vec![json!(step), json!("data")];
    whole.extend_from_slice(path);
    json!({"$ref": whole})
}

/// Each operation of the owner once, by name: every one has to reach its own service.
#[test]
fn every_operation_reaches_its_service() {
    let mut s = Builder::default();
    let mut called = Vec::new();
    let mut call = |s: &mut Builder, name: &str, arguments: Value| {
        let step = json!({"do": "call", "name": name, "arguments": arguments, "local": true});
        called.push((s.step(step), name.to_owned()));
        called.last().expect("a call").0
    };
    let status = call(&mut s, "status", json!({}));
    let version = data(status, &[json!("knowledge_version")]);
    let seed = call(
        &mut s,
        "knowledge_apply",
        json!({"base_version": version, "reason": "seed", "changes": [
            knowledge_entity("requirement", "Kept", "human"),
            knowledge_entity("code", "Used", "human"),
            knowledge_entity("requirement", "Old", "human"),
        ]}),
    );
    let node = |index: usize| data(seed, &[json!("entities"), json!(index), json!("id")]);
    call(
        &mut s,
        "knowledge_link",
        json!({"source": node(0), "target": node(1), "relation": "implemented_by"}),
    );
    let old = json!({"identifier": node(2), "state": "DEPRECATED", "reason": "old"});
    call(&mut s, "lifecycle", old);
    call(&mut s, "knowledge_show", json!({"identifier": node(2)}));
    call(&mut s, "knowledge_history", json!({"identifier": node(2)}));
    call(&mut s, "query_knowledge", json!({}));
    let mut claims = Vec::new();
    for days in [30, 45] {
        let data = claim(node(0), json!(days), "human");
        claims.push(call(&mut s, "record_discovery", json!({"data": data})));
    }
    let chosen = json!({"identifier": data(claims[0], &[json!("id")]), "reason": "Owner"});
    call(&mut s, "resolve_claim", chosen);

    let held = Held::planned(
        &mut s,
        work(
            json!(["app.py"]),
            "CRITICAL",
            json!([
                verifier("unit", HOLDS, json!([0])),
                verifier("mutation", PASSES, json!([0]))
            ]),
        ),
    );
    let other = Held::planned(&mut s, unit("docs"));
    let task = json!({"task_id": held.task});
    let owned = json!({"task_id": held.task, "session": held.session});
    call(&mut s, "readiness", task.clone());
    call(
        &mut s,
        "parallel_safety",
        json!({"left": held.task, "right": other.task}),
    );
    call(&mut s, "workspace_create", task.clone());
    call(&mut s, "workspace_refresh", task.clone());
    call(&mut s, "claim_task", owned.clone());
    s.step(json!({"do": "write", "in": held.task, "path": "app.py",
        "text": "value = 1\nmore = 2\n"}));
    let plan = call(&mut s, "assurance_compile", task.clone());
    let proof = |index: usize| data(plan, &[json!("obligations"), json!(index)]);
    call(&mut s, "assurance_plan", task.clone());
    call(
        &mut s,
        "assurance_explain",
        json!({"obligation_id": proof(0)}),
    );
    call(&mut s, "assurance_verify", owned.clone());
    for index in 0..5 {
        // Without `accepted` the decision is a yes.
        call(
            &mut s,
            "assurance_resolve_human",
            json!({"obligation_id": proof(index), "decision": "seen"}),
        );
        call(
            &mut s,
            "assurance_waive",
            json!({"obligation_id": proof(index), "reason": "agreed", "authorization": "owner"}),
        );
    }
    let mut saved = owned.clone();
    saved["data"] = progress("go on");
    call(&mut s, "checkpoint_task", saved);
    let mut resumed = owned.clone();
    resumed["budget"] = 200_000.into();
    call(&mut s, "resume_task", resumed);
    call(&mut s, "integration_gate", owned.clone());
    s.step(json!({"do": "git", "in": held.task, "arguments": COMMIT}));
    call(&mut s, "workspace_merge", owned.clone());
    call(&mut s, "complete_task", owned.clone());
    call(&mut s, "workspace_cleanup", task);

    let theirs = json!({"task_id": other.task, "session": other.session});
    call(&mut s, "claim_task", theirs.clone());
    let mut blocked = theirs;
    blocked["blocker"] = "needs an answer".into();
    call(&mut s, "release_task", blocked);
    let decided = json!({"task_id": other.task, "decision": "go"});
    call(&mut s, "resolve_blocker", decided);
    let dropped = json!({"task_id": other.task, "state": "CANCELLED", "reason": "not needed"});
    call(&mut s, "task_transition", dropped);

    call(
        &mut s,
        "assurance_register_verifier",
        json!({"descriptor": {"id": "fuzz", "capabilities": ["falsification"],
            "evidence_class": "MEASURED", "cost": "medium", "level": 2}}),
    );
    s.step(json!({"do": "schema", "version": "1"}));
    call(&mut s, "assurance_migrate", json!({"dry_run": true}));
    let migrated = call(&mut s, "assurance_migrate", json!({}));
    call(
        &mut s,
        "assurance_rollback",
        json!({"identifier": data(migrated, &[json!("migration_id")]), "reason": "too strict"}),
    );
    let results = run("operations", s);
    let names: std::collections::BTreeSet<&str> =
        called.iter().map(|(_, name)| name.as_str()).collect();
    for name in names {
        let worked = called
            .iter()
            .any(|(step, called)| called == name && code(&results[*step]) == "OK");
        assert!(worked, "{name} never succeeded");
    }
}

#[test]
fn the_decision_follows_what_is_left_to_prove() {
    // Two required verifiers disagree, and nothing else is open.
    let mut s = Builder::default();
    let held = Held::new(
        &mut s,
        work(
            json!(["app.py"]),
            "LOW",
            json!([
                verifier("unit", HOLDS, json!([0])),
                verifier("static", FAILS, json!([0]))
            ]),
        ),
    );
    let disagree = held.call(&mut s, "assure");
    held.views(&mut s);
    let results = run("disagree", s);
    let decision = &results[disagree]["ok"]["decision"];
    assert_eq!(decision["decision"], "BLOCK");
    let next = decision["next_actions"][0].as_str().expect("an action");
    assert!(next.starts_with("Reconcile"), "{next}");

    // The same failure inside the task's files, outside them, and with no attempts left.
    let mut s = Builder::default();
    let mut limited = unit("app.py");
    limited["budget"]["max_retries"] = 3.into();
    let held = Held::new(&mut s, limited);
    write(&mut s, "app.py", "value = 2\n");
    let plan = held.call(&mut s, "compile");
    let mut seen = Vec::new();
    for path in ["app.py", "docs/guide.md", "policies/quality.md"] {
        put(
            &mut s,
            "obligation",
            json!({"id": obligation(plan, 0), "affected_paths": [path]}),
        );
        held.call(&mut s, "verify");
        seen.push(held.call(&mut s, "explain"));
    }
    put(
        &mut s,
        "obligation",
        json!({"id": obligation(plan, 0), "affected_paths": ["app.py"]}),
    );
    held.call(&mut s, "verify");
    seen.push(held.call(&mut s, "explain"));
    let results = run("repairable", s);
    let decisions: Vec<&Value> = seen
        .iter()
        .map(|step| &results[*step]["ok"]["decision"])
        .collect();
    assert_eq!(decisions, ["REPAIR", "BLOCK", "BLOCK", "BLOCK"]);

    // A verifier that answered, but with no verdict: running it again would say the same.
    let mut s = Builder::default();
    let held = Held::new(&mut s, unit("app.py"));
    held.call(&mut s, "compile");
    s.step(json!({"do": "evidence", "task": held.task, "verifier": 0,
        "result": "UNKNOWN", "exit_code": 0}));
    let open = held.call(&mut s, "explain");
    let results = run("no-verdict", s);
    assert_eq!(results[open]["ok"]["decision"], "ESCALATE");

    // A contract obligation that is blocked stays at the depth its contract gave it.
    let mut s = Builder::default();
    let held = Held::new(
        &mut s,
        work(
            json!(["app.py"]),
            "LOW",
            json!([verifier("unit", json!(["adk-no-such-program"]), json!([0]))]),
        ),
    );
    let blocked = held.call(&mut s, "assure");
    held.views(&mut s);
    // And a cancelled task owes nothing.
    s.step(json!({"do": "release", "task": held.task, "session": held.session, "blocker": null}));
    s.step(json!({"do": "transition", "task": held.task, "to": "CANCELLED", "reason": "no"}));
    let none = s.step(json!({"do": "assurance_status", "task": null}));
    let results = run("blocked", s);
    assert_eq!(results[blocked]["ok"]["decision"]["decision"], "ESCALATE");
    assert_eq!(results[none]["ok"]["tasks"], json!([]));
}

#[test]
fn a_stale_dependent_is_not_reached() {
    let mut s = Builder::default();
    let mut file = knowledge_entity("code", "app.py", "verified");
    file["type"] = "file".into();
    file["source_ref"] = "app.py".into();
    let graph = s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes":
        [file, knowledge_entity("requirement", "Stays one", "human")]}),
    );
    s.step(
        json!({"do": "link", "source": entity(graph, 1), "target": entity(graph, 0),
        "relation": "depends_on"}),
    );
    put(
        &mut s,
        "entity",
        json!({"id": entity(graph, 1), "stale": true}),
    );
    let held = Held::new(&mut s, unit("app.py"));
    write(&mut s, "app.py", "value = 1\nmore = 2\n");
    let plan = held.call(&mut s, "compile");
    let results = run("stale-dependent", s);
    let reach = &results[plan]["ok"]["impact"]["dependent_requirements"];
    assert_eq!(*reach, json!([]));
}

#[test]
fn a_handoff_that_cannot_be_read_is_reported() {
    const FOLDER: &str = ".agentic/intelligence";
    const LIMIT: usize = 2_000_000;
    let ask = |s: &mut Builder, task: &Value| {
        s.step(json!({"do": "readiness", "task": task}));
        s.step(json!({"do": "binding", "task": task}));
        s.step(json!({"do": "context", "task": task, "budget": 200_000}));
        s.step(json!({"do": "intelligence", "task": task}))
    };
    for (name, link) in [("handoff-file", false), ("handoff-link", true)] {
        let mut s = Builder::default();
        let task = s.step(json!({"do": "create_task", "contract": unit("app.py")}));
        if link {
            s.step(json!({"do": "symlink", "path": FOLDER, "target": "../docs"}));
        } else {
            write(&mut s, FOLDER, "x");
        }
        let seen = ask(&mut s, &id(task));
        let results = run(name, s);
        assert_eq!(
            results[seen]["ok"]["reasons"][0]["type"],
            "intelligence_invalid"
        );
    }

    let mut s = Builder::default();
    let task = s.step(json!({"do": "create_task", "contract": unit("app.py")}));
    let name = {
        let mut probe = Builder::default();
        probe.0.clone_from(&s.0);
        run("handoff-id", probe)[task]["ok"]["id"].clone()
    };
    let task = id(task);
    let file =
        |s: &mut Builder, name: &str, text: &str| write(s, &format!("{FOLDER}/{name}"), text);
    let half = json!({"ready": false, "blockers": [{"code": "gap", "id": 5}]});
    file(&mut s, "readiness.json", &half.to_string());
    ask(&mut s, &task);
    let context = json!({"root_id": name, "items": [{"node": {"id": "n1"}}]});
    file(&mut s, "latest-context.json", &context.to_string());
    let approved = json!({"id": "n1", "severity": "mandatory", "normative": true});
    file(
        &mut s,
        "executable-constraints.jsonl",
        &approved.to_string(),
    );
    let ready = json!({"ready": true, "blockers": []}).to_string();
    let padded = |size: usize| format!("{ready}{}", " ".repeat(size - ready.len()));
    file(&mut s, "readiness.json", &padded(LIMIT));
    let whole = ask(&mut s, &task);
    file(&mut s, "readiness.json", &padded(LIMIT + 1));
    let long = ask(&mut s, &task);
    let results = run("handoff-limits", s);
    assert_eq!(results[whole]["ok"]["reasons"], json!([]));
    assert_eq!(
        results[long]["ok"]["reasons"][0]["type"],
        "intelligence_invalid"
    );
}

#[test]
fn context_leaves_out_what_does_not_fit_and_refuses_what_is_stale() {
    let mut s = Builder::default();
    let mut changes = vec![knowledge_entity("requirement", "Kept", "human")];
    for name in ["one", "two", "three", "four"] {
        let mut code = knowledge_entity("code", name, "verified");
        code["source_ref"] = "app.py".into();
        changes.push(code);
    }
    let graph = s.step(json!({"do": "apply", "behind": 0, "reason": "seed", "changes": changes}));
    let task = s.step(json!({"do": "create_task", "contract":
        contract(json!(["app.py"]), json!([entity(graph, 0)]), json!([]))}));
    let mut sizes = Vec::new();
    for budget in (2000..12_000).step_by(200) {
        sizes.push(s.step(json!({"do": "context", "task": id(task), "budget": budget})));
    }
    // A source that is only stale, or only retired, is not offered.
    for change in [
        json!({"id": entity(graph, 1), "stale": true}),
        json!({"id": entity(graph, 2), "lifecycle": "SUPERSEDED"}),
    ] {
        put(&mut s, "entity", change);
    }
    let fewer = s.step(json!({"do": "context", "task": id(task), "budget": 200_000}));
    let failure = s.step(json!({"do": "evidence", "task": id(task), "verifier": 0,
        "result": "FAIL", "exit_code": 1}));
    put(
        &mut s,
        "evidence",
        json!({"id": id(failure), "artifact_hash": "0"}),
    );
    let forged = s.step(json!({"do": "context", "task": id(task), "budget": 200_000}));
    put(
        &mut s,
        "entity",
        json!({"id": entity(graph, 0), "stale": true}),
    );
    let stale = s.step(json!({"do": "context", "task": id(task), "budget": 200_000}));
    let results = run("fitting", s);
    let counts: std::collections::BTreeSet<usize> = sizes
        .iter()
        .filter_map(|step| Some(results[*step]["ok"]["sources"].as_array()?.len()))
        .collect();
    assert!(counts.len() >= 4, "{counts:?}");
    let offered = results[fewer]["ok"]["sources"].as_array();
    let names: Vec<&Value> = offered.into_iter().flatten().map(|e| &e["name"]).collect();
    assert_eq!(names, ["app.py", "three", "four"]);
    assert_eq!(code(&results[forged]), "EVIDENCE_CORRUPT");
    assert_ne!(code(&results[stale]), "OK");
}

#[test]
fn limits_are_reached_exactly() {
    // A run ends in the very instant its lease does.
    let mut s = Builder::default();
    let held = Held::new(&mut s, unit("docs"));
    s.step(json!({"do": "verifier_seconds", "seconds": 600.0}));
    let expired = held.call(&mut s, "verify");
    held.views(&mut s);
    let results = run("instant", s);
    assert_eq!(results[expired]["ok"]["status"], "FAIL");

    // The first verifier spends the whole budget and leaves nothing for the second.
    let mut s = Builder::default();
    let mut data = work(
        json!(["docs"]),
        "LOW",
        json!([
            verifier("unit", PASSES, json!([0])),
            verifier("static", PASSES, json!([0]))
        ]),
    );
    data["budget"]["max_runtime"] = 1.into();
    let held = Held::new(&mut s, data);
    s.step(json!({"do": "verifier_seconds", "seconds": 1.0}));
    let spent = held.call(&mut s, "verify");
    let results = run("spent", s);
    assert_eq!(code(&results[spent]), "BUDGET_EXCEEDED");

    // A verifier's own deadline protects a lease only until it arrives.
    let mut s = Builder::default();
    let held = Held::planned(&mut s, unit("docs"));
    let lease = held.claim(&mut s);
    put(
        &mut s,
        "task",
        json!({"id": held.task, "active_run": "RUN-x",
            "active_run_deadline": {"$ref": [lease, "expires_at"]}}),
    );
    s.step(json!({"do": "advance", "seconds": 600}));
    s.step(json!({"do": "ready_tasks"}));
    let again = held.claim(&mut s);
    s.step(json!({"do": "status"}));
    let results = run("deadline", s);
    assert_eq!(code(&results[again]), "OK");
}

#[test]
fn a_completed_proof_needs_all_of_its_parts() {
    let mut s = Builder::default();
    let graph = s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes":
        [knowledge_entity("requirement", "Kept", "human")]}),
    );
    let requirement = entity(graph, 0);
    let proven = |s: &mut Builder, requirements: Value, dependencies: Value| {
        let task = s.step(json!({"do": "create_task", "contract":
            contract(json!(["app.py"]), requirements, dependencies)}));
        let evidence = s.step(json!({"do": "evidence", "task": id(task), "verifier": 0,
            "result": "PASS", "exit_code": 0}));
        put(s, "task", json!({"id": id(task), "proof": [id(evidence)]}));
        (id(task), id(evidence))
    };
    let current =
        |s: &mut Builder, task: &Value| s.step(json!({"do": "proof_current", "task": task}));
    let complete = |s: &mut Builder, task: &Value| {
        put(s, "task", json!({"id": task, "state": "COMPLETED"}));
    };
    let (base, evidence) = proven(&mut s, json!([]), json!([]));
    let open = current(&mut s, &base);
    complete(&mut s, &base);
    let (next, _) = proven(&mut s, json!([]), json!([base]));
    complete(&mut s, &next);
    let through = current(&mut s, &next);
    put(&mut s, "evidence", json!({"id": evidence, "stale": true}));
    let stale = current(&mut s, &base);
    let broken = current(&mut s, &next);
    let (doubtful, _) = proven(&mut s, json!([requirement]), json!([]));
    put(&mut s, "entity", json!({"id": requirement, "stale": true}));
    // Proven after the requirement became doubtful, so only the doubt is left.
    let later = s.step(json!({"do": "evidence", "task": doubtful, "verifier": 0,
        "result": "PASS", "exit_code": 0}));
    put(
        &mut s,
        "task",
        json!({"id": doubtful, "proof": [id(later)]}),
    );

    complete(&mut s, &doubtful);
    let doubt = current(&mut s, &doubtful);
    let results = run("parts", s);
    assert_eq!(results[through]["ok"], true);
    for step in [open, stale, broken, doubt] {
        assert_eq!(results[step]["ok"], false, "{step}");
    }
}

/// Git for Windows checks out with CRLF what an agent wrote with LF.
#[test]
fn a_merge_keeps_the_reviewed_line_endings() {
    let mut s = Builder::default();
    let held = Held::planned(&mut s, unit("app.py"));
    s.step(json!({"do": "git", "arguments": ["config", "core.autocrlf", "true"]}));
    held.call(&mut s, "create_workspace");
    held.claim(&mut s);
    s.step(json!({"do": "write", "in": held.task, "path": "app.py",
        "text": "value = 1\nmore = 2\r\nlone = '\r'\n"}));
    held.call(&mut s, "assure");
    held.call(&mut s, "checkpoint");
    held.call(&mut s, "integration_gate");
    s.step(json!({"do": "git", "in": held.task, "arguments": COMMIT}));
    let merged = held.call(&mut s, "merge");
    let files = s.step(json!({"do": "measure", "scope": null}));
    // As if the record of the merge had been lost, with the files as git leaves them.
    let integration = json!({"status": "PASS", "binding": {"$ref": [merged, "binding"]}});
    put(
        &mut s,
        "task",
        json!({"id": held.task, "integration": integration}),
    );
    write(&mut s, "app.py", "value = 1\r\nmore = 2\r\nlone = '\r'\r\n");
    let recovered = held.call(&mut s, "merge");
    // A difference that is not a line ending is not repaired.
    put(
        &mut s,
        "task",
        json!({"id": held.task, "integration": integration}),
    );
    write(&mut s, "app.py", "value = 1\r\nmore = 2\r\nlone = ''\r\n");
    let refused = held.call(&mut s, "merge");
    write(&mut s, "app.py", "value = 1\nmore = 2\r\nlone = '\r'\n");
    held.call(&mut s, "merge");
    let done = held.call(&mut s, "complete");

    let results = run("endings", s);
    assert_eq!(results[merged]["ok"]["merge_performed"], true);
    assert_eq!(
        results[merged]["ok"]["merged_files"],
        results[files]["ok"]["files"]
    );
    assert_eq!(results[recovered]["ok"]["recovered"], true);
    assert_eq!(results[refused]["error"], "INTEGRATION_MISMATCH");
    assert_eq!(results[done]["ok"]["state"], "COMPLETED");
}

#[test]
fn a_merge_counts_only_while_all_of_it_holds() {
    let mut s = Builder::default();
    let held = Held::planned(&mut s, unit("app.py"));
    let mut separate = unit("docs");
    separate["boundaries"] = json!(["guide"]);
    let second = Held::planned(&mut s, separate);
    let third = Held::planned(&mut s, unit("app.py"));
    let without = held.call(&mut s, "refresh");
    held.call(&mut s, "create_workspace");
    let beside = second.call(&mut s, "create_workspace");
    held.claim(&mut s);
    s.step(json!({"do": "write", "in": held.task, "path": "app.py",
        "text": "value = 1\nmore = 2\n"}));
    held.call(&mut s, "assure");
    held.call(&mut s, "checkpoint");
    // Another task that is being worked on: apart from this one, and then on the same file.
    put(
        &mut s,
        "task",
        json!({"id": second.task, "state": "CLAIMED"}),
    );
    let apart = held.call(&mut s, "integration_gate");
    put(
        &mut s,
        "task",
        json!({"id": third.task, "state": "RUNNING"}),
    );
    let clash = held.call(&mut s, "integration_gate");
    put(&mut s, "task", json!({"id": third.task, "state": "READY"}));
    // A link among the protected files is refused before anything else is compared.
    s.step(json!({"do": "symlink", "path": "policies/link", "target": "../app.py"}));
    let linked = held.call(&mut s, "integration_gate");
    s.step(json!({"do": "remove", "path": "policies/link"}));
    held.call(&mut s, "integration_gate");
    s.step(json!({"do": "git", "in": held.task, "arguments": COMMIT}));
    let merged = held.call(&mut s, "merge");

    let part = |key: &str| json!({"$ref": [merged, key]});
    let whole = json!({
        "status": "PASS", "binding": part("binding"), "merge_performed": true,
        "merged_files": part("merged_files"), "target_commit": part("target_commit"),
    });
    let mut refused = Vec::new();
    for (key, value) in [
        ("status", json!("FAIL")),
        ("merge_performed", json!(false)),
        ("merged_files", json!({"app.py": "0"})),
        ("binding", json!("0")),
    ] {
        let mut wrong = whole.clone();
        wrong[key] = value;
        put(
            &mut s,
            "task",
            json!({"id": held.task, "integration": wrong}),
        );
        refused.push(held.call(&mut s, "complete"));
        if key == "status" || key == "binding" {
            refused.push(held.call(&mut s, "merge"));
        }
    }
    put(
        &mut s,
        "task",
        json!({"id": held.task, "integration": whole}),
    );
    // Until it is completed the task is still measured in its workspace.
    write(&mut s, "docs/guide.md", "Moved\n");
    held.call(&mut s, "changed_paths");
    write(&mut s, "docs/guide.md", "Guide\n");
    let done = held.call(&mut s, "complete");
    // And once completed, in the project.
    write(&mut s, "app.py", "value = 1\nmore = 3\n");
    s.step(json!({"do": "binding", "task": held.task}));
    let moved = s.step(json!({"do": "proof_current", "task": held.task}));
    held.call(&mut s, "changed_paths");
    held.call(&mut s, "refresh");
    let place = s.step(json!({"do": "status"}));
    // A workspace that is somewhere else, or gone without a merge, is not used.
    let workspace = json!({"$ref": [beside, "id"]});
    put(
        &mut s,
        "workspace",
        json!({"id": workspace, "status": "REMOVED"}),
    );
    second.call(&mut s, "changed_paths");
    put(
        &mut s,
        "workspace",
        json!({"id": workspace, "path": "elsewhere"}),
    );
    let gone = second.call(&mut s, "changed_paths");
    put(
        &mut s,
        "task",
        json!({"id": second.task, "state": "CANCELLED"}),
    );
    let unmanaged = second.call(&mut s, "cleanup");
    let results = run("whole-merge", s);
    assert_eq!(code(&results[without]), "WORKSPACE_BUSY");
    assert_eq!(code(&results[beside]), "OK");
    assert_eq!(code(&results[apart]), "OK");
    assert_eq!(code(&results[clash]), "SEMANTIC_CONFLICT");
    assert_eq!(code(&results[linked]), "UNTRACKED_INPUT");
    assert_eq!(code(&results[merged]), "OK");
    for step in refused {
        assert_ne!(code(&results[step]), "OK", "{step}");
    }
    assert_eq!(code(&results[done]), "OK");
    assert_eq!(results[moved]["ok"], false);
    assert_eq!(code(&results[place]), "OK");
    assert_eq!(code(&results[gone]), "WORKSPACE_LOST");
    assert_eq!(code(&results[unmanaged]), "INVALID_PATH");
}
