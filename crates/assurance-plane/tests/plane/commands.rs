//! Every subcommand of the command line: its text, its JSON, its exit code and its files.

use crate::common::{Builder, open};
use crate::differential::{knowledge_entity, progress, run};
use crate::engine::HOLDS;
use adk_assurance::mcp::ToolBackend;
use adk_assurance_plane::api::{CATALOGUE, HOSTED, call};
use adk_assurance_plane::{Record, server};
use serde_json::{Value, json};

fn cli(arguments: Value) -> Value {
    json!({"do": "cli", "arguments": arguments})
}

fn output(result: &Value) -> &str {
    result["ok"]["output"].as_str().expect("text")
}

fn gates(s: &mut Builder) {
    let gates = json!({"project": "x", "gates": [
        {"name": "unit-tests", "command": HOLDS}, {"name": "lint", "command": "git --version"}]});
    s.step(json!({"do": "write", "path": "agentic.config.json", "text": gates.to_string()}));
}

/// The same command as text and as JSON.
fn both(s: &mut Builder, arguments: Value) -> usize {
    let step = s.step(cli(arguments.clone()));
    let mut words = arguments.as_array().expect("words").clone();
    words.push("--json".into());
    s.step(cli(words.into()));
    step
}

#[test]
fn a_task_is_done_from_the_command_line() {
    let mut s = Builder::default();
    gates(&mut s);
    let session = "{side}/new/folder/session.json";
    let empty = s.step(cli(json!(["work", "start", " "])));
    both(&mut s, json!(["work", "next"]));
    both(&mut s, json!(["work", "derive", "Arregla app.py ñ"]));
    let open = s.step(cli(json!(["work", "start", "zzz"])));
    let started = s.step(cli(json!([
        "work",
        "start",
        "Arregla app.py ñ",
        "--session-out",
        session,
        "--agent",
        "Ada",
        "--capability",
        "code",
        "--capability",
        "terminal"
    ])));
    s.step(json!({"do": "mode", "path": "../project.side/new/folder/session.json"}));
    s.step(json!({"do": "tree", "path": "../project.side"}));
    let again = s.step(cli(json!(["work", "start", "Arregla app.py ñ", "--json"])));
    let id = json!({"$ref": [again, "json", "data", "task", "id"]});
    let waits = s.step(cli(json!([
        "work",
        "start",
        "Fix docs/guide.md",
        "--no-claim"
    ])));
    both(&mut s, json!(["status"]));
    for action in ["status", "debt", "plan", "registry", "integrity", "migrate"] {
        both(&mut s, json!(["assurance", action]));
        both(&mut s, json!(["assurance", action, id]));
    }
    both(&mut s, json!(["assurance", "migrate", "--dry-run"]));
    let plan = s.step(cli(json!(["assurance", "plan", id, "--compile", "--json"])));
    let obligation = json!({"$ref": [plan, "json", "data", "obligations", 0]});
    both(&mut s, json!(["assurance", "explain", id]));
    let explained = both(&mut s, json!(["assurance", "explain", obligation]));
    let owned = |words: &[&str]| {
        let mut words: Vec<Value> = words.iter().map(|word| (*word).into()).collect();
        words.extend([json!("--task"), id.clone()]);
        words.extend([json!("--session-file"), json!(session)]);
        Value::from(words)
    };
    s.step(cli(json!(["work", "verify"])));
    s.step(cli(json!(["work", "verify", "--task", id])));
    s.step(cli(owned(&[
        "work",
        "checkpoint",
        "--reason",
        "handoff",
        "--summary",
        "did it",
    ])));
    s.step(cli(owned(&["work", "checkpoint", "--next-action", ""])));
    s.step(cli(owned(&[
        "work",
        "widen",
        "--path",
        "docs",
        "--why",
        "the guide",
    ])));
    s.step(cli(owned(&["work", "widen", "--path", "policies"])));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmore = 2\n"}));
    s.step(json!({"do": "advance", "seconds": 1}));
    s.step(cli(json!([
        "assurance",
        "verify",
        id,
        "--session-file",
        session
    ])));
    both(&mut s, json!(["assurance", "status"]));
    both(&mut s, json!(["assurance", "explain", id]));
    both(&mut s, json!(["assurance", "explain", obligation]));
    s.step(json!({"do": "advance", "seconds": 1}));
    // `assurance verify` ran what the obligations need, not every verifier of the task, and
    // left it VERIFYING: v2 then finishes it only after `work verify`.
    let early = s.step(cli(owned(&["work", "finish", "--summary", "all"])));
    s.step(json!({"do": "advance", "seconds": 1}));
    s.step(cli(owned(&["work", "verify"])));
    s.step(json!({"do": "advance", "seconds": 1}));
    let finished = s.step(cli(owned(&["work", "finish", "--summary", "all"])));
    let twice = s.step(cli(owned(&["work", "finish"])));
    for name in ["discovery", "evidence", "evolution", "reconcile", "status"] {
        both(&mut s, json!([name]));
    }
    let results = run("cli-work", s);
    assert_eq!(results[empty]["ok"]["exit"], 2);
    assert_eq!(results[open]["ok"]["exit"], 2);
    assert!(output(&results[open]).contains("Waiting on a decision that is yours"));
    assert!(
        output(&results[started]).contains("  Claimed    yes, with a lease"),
        "{}",
        output(&results[started])
    );
    assert!(output(&results[waits]).contains("Not ready because:"));
    assert!(output(&results[explained]).contains("Claim:"));
    assert_eq!(
        results[early]["ok"]["json"]["data"]["code"],
        "MISSING_EVIDENCE"
    );
    assert_eq!(results[finished]["ok"]["exit"], 0, "{}", results[finished]);
    assert_eq!(results[twice]["ok"]["exit"], 2, "{}", results[twice]);
}

#[test]
fn tasks_agents_and_knowledge_from_the_command_line() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": HOLDS}));
    let mut contract = crate::differential::contract(json!(["app.py"]), json!([]), json!([]));
    contract["verification"][0]["command"] = json!(HOLDS);
    let side = |s: &mut Builder, name: &str, text: String| {
        let path = format!("../project.side/{name}");
        s.step(json!({"do": "write", "path": path, "text": text}));
    };
    side(&mut s, "task.json", contract.to_string());
    side(&mut s, "progress.json", progress("go on").to_string());
    side(&mut s, "list.json", "[]".into());
    side(&mut s, "cut.json", "{".into());
    side(&mut s, "empty.json", "{}".into());
    side(&mut s, "number.json", "{\"session\": 5}".into());
    side(
        &mut s,
        "large.json",
        format!("{{}}{}", " ".repeat(1_048_575)),
    );
    let file = "{side}/agent.json";
    both(&mut s, json!(["agent", "status"]));
    let joined = s.step(cli(json!(["agent", "join", "--session-file", file])));
    s.step(json!({"do": "mode", "path": "../project.side/agent.json"}));
    s.step(json!({"do": "tree", "path": "../project.side"}));
    let mut codes = vec![
        (cli(json!(["agent", "join"])), "SESSION_DESTINATION"),
        (
            cli(json!(["agent", "join", "--session-file", file])),
            "SESSION_DESTINATION",
        ),
        (
            cli(json!([
                "agent",
                "join",
                "--session-file",
                "{side}/x/../../project/docs/s.json"
            ])),
            "SECRET_PATH",
        ),
        (
            cli(json!(["agent", "join", "--session-file", "{root}/s.json"])),
            "SECRET_PATH",
        ),
        (
            cli(json!([
                "agent",
                "join",
                "--session-file",
                "{side}/b.json",
                "--capabilities",
                "code, x"
            ])),
            "INVALID_AGENT",
        ),
        (
            cli(json!([
                "agent",
                "join",
                "--session-file",
                "{side}/no/b.json"
            ])),
            "OPERATION_FAILED",
        ),
        (cli(json!(["task", "create"])), "INVALID_TASK"),
        (
            cli(json!(["task", "create", "--input", "{side}/list.json"])),
            "INVALID_INPUT",
        ),
        (
            cli(json!(["task", "create", "--input", "{side}/cut.json"])),
            "OPERATION_FAILED",
        ),
        (
            cli(json!(["task", "create", "--input", "{side}/none.json"])),
            "OPERATION_FAILED",
        ),
        (
            cli(json!(["task", "create", "--input", "{side}/large.json"])),
            "INPUT_TOO_LARGE",
        ),
        (cli(json!(["task", "claim"])), "SESSION_REQUIRED"),
        (
            cli(json!(["task", "claim", "--session-file", file])),
            "INVALID_INPUT",
        ),
        (
            cli(json!([
                "task",
                "claim",
                "TASK-0",
                "--session-file",
                "{side}/number.json"
            ])),
            "UNAUTHORIZED",
        ),
        (cli(json!(["task", "context"])), "INVALID_INPUT"),
        (
            cli(json!(["agent", "heartbeat", "--session-file", file])),
            "INVALID_INPUT",
        ),
        (cli(json!(["readiness", "TASK-0"])), "NOT_FOUND"),
        (cli(json!(["knowledge", "show"])), "INVALID_INPUT"),
        (
            cli(json!(["knowledge", "query", "x", "--graph", "none"])),
            "INVALID_QUERY",
        ),
        (cli(json!(["assurance", "explain"])), "INVALID_INPUT"),
        (
            cli(json!(["assurance", "verify", "TASK-0"])),
            "SESSION_REQUIRED",
        ),
        (
            cli(json!(["assurance", "waive", "PO-0", "--reason", "x"])),
            "DECISION_REQUIRED",
        ),
        (
            cli(json!([
                "assurance",
                "waive",
                "PO-0",
                "--reason",
                "x",
                "--authorization",
                "y"
            ])),
            "NOT_FOUND",
        ),
        (
            cli(json!(["assurance", "resolve", "PO-0"])),
            "DECISION_REQUIRED",
        ),
        (
            cli(json!([
                "assurance",
                "resolve",
                "PO-0",
                "--decision",
                "x",
                "--rejected"
            ])),
            "NOT_FOUND",
        ),
        (
            cli(json!(["assurance", "rollback", "x"])),
            "REASON_REQUIRED",
        ),
        (
            cli(json!(["assurance", "rollback", "x", "--reason", "y"])),
            "NOT_FOUND",
        ),
        (
            cli(json!(["assurance", "rollback", "--reason", "y"])),
            "INVALID_INPUT",
        ),
    ];
    // A session without its field is a `KeyError` there.
    codes.push((
        cli(json!([
            "task",
            "claim",
            "TASK-0",
            "--session-file",
            "{side}/empty.json"
        ])),
        "OPERATION_FAILED",
    ));
    let codes: Vec<(usize, &str)> = codes
        .into_iter()
        .map(|(c, code)| (s.step(c), code))
        .collect();
    let created = s.step(cli(json!([
        "task",
        "create",
        "--input",
        "{side}/task.json",
        "--json"
    ])));
    let id = json!({"$ref": [created, "json", "data", "id"]});
    for words in [json!(["task", "list"]), json!(["task", "ready"])] {
        both(&mut s, words);
    }
    s.step(cli(json!(["task", "ready", id])));
    s.step(cli(json!(["readiness", id])));
    for action in [
        "claim",
        "heartbeat",
        "checkpoint",
        "context",
        "resume",
        "verify",
        "release",
        "claim",
        "block",
        "complete",
    ] {
        let words = json!([
            "task",
            action,
            id,
            "--session-file",
            file,
            "--input",
            "{side}/progress.json",
            "--budget",
            "50000",
            "--reason",
            "somebody decides"
        ]);
        s.step(cli(words));
        s.step(json!({"do": "advance", "seconds": 1}));
    }
    let blind = s.step(cli(json!(["task", "block", id, "--session-file", file])));
    s.step(cli(json!([
        "agent",
        "heartbeat",
        "--task",
        id,
        "--session-file",
        file
    ])));
    s.step(cli(json!(["context", "audit", id, "--budget", "9"])));
    s.step(cli(json!(["context", "audit", id])));
    both(
        &mut s,
        json!(["plan", "audit", "--input", "{side}/task.json"]),
    );
    let applied = s.step(json!({"do": "apply", "behind": 0, "reason": "seed",
        "changes": [knowledge_entity("requirement", "Value", "human")]}));
    let entity = crate::common::entity(applied, 0);
    for action in ["show", "history", "impact"] {
        both(&mut s, json!(["knowledge", action, entity]));
    }
    both(&mut s, json!(["knowledge", "query", "value"]));
    both(
        &mut s,
        json!([
            "knowledge",
            "query",
            "--graph",
            "requirement",
            "--historical"
        ]),
    );
    side(&mut s, "claim.json", json!({"task_id": id}).to_string());
    s.step(cli(json!([
        "api",
        "readiness",
        "--input",
        "{side}/claim.json"
    ])));
    s.step(cli(json!([
        "api",
        "release_task",
        "--input",
        "{side}/claim.json",
        "--session-file",
        file
    ])));
    s.step(cli(json!(["api", "status"])));
    s.step(cli(json!(["api", "confirm"])));
    s.0.pop();
    let results = run("cli-tasks", s);
    assert!(!output(&results[joined]).contains("session-1"));
    for (step, code) in codes {
        assert_eq!(
            results[step]["ok"]["json"]["code"], code,
            "{}",
            results[step]
        );
        assert_eq!(results[step]["ok"]["exit"], 2);
    }
    assert_eq!(results[blind]["ok"]["json"]["code"], "INVALID_INPUT");
}

/// The preflight, the repairs it makes and the diagnosis are those of the real project.
#[test]
fn a_real_preflight_comes_before_the_work() {
    let mut s = Builder::default();
    s.step(json!({"do": "flight", "flight": null}));
    let sick = both(&mut s, json!(["doctor"]));
    let report = s.step(cli(json!(["preflight", "--no-repair", "--fast"])));
    let started = s.step(cli(json!(["work", "start", "Fix app.py"])));
    s.step(json!({"do": "tree", "path": "."}));
    gates(&mut s);
    let ready = s.step(cli(json!(["work", "start", "Fix app.py", "--json"])));
    both(&mut s, json!(["preflight"]));
    both(&mut s, json!(["doctor"]));
    s.step(json!({"do": "call", "name": "doctor", "arguments": {}, "local": false}));
    s.step(json!({"do": "tree", "path": "."}));
    // A project that chose the rules alone, and one that cannot be worked on.
    for (mode, reason) in [
        ("DEGRADED", "rules only"),
        ("BLOCKED", "the history was altered"),
    ] {
        s.step(
            json!({"do": "flight", "flight": {"mode": mode, "reason": reason, "status": "FAIL",
            "requirements": [{"requirement": "control_plane", "status": "FAIL", "detail": "x",
                "repair": null, "advisory": false, "caused_by": null}],
            "repaired": [], "failed": [], "unavailable": ["leases"],
            "safe_to_proceed": mode == "DEGRADED"}}),
        );
        both(&mut s, json!(["work", "start", "Fix app.py"]));
        both(&mut s, json!(["work", "derive", "Fix app.py"]));
        both(&mut s, json!(["preflight"]));
    }
    let blocked = s.0.len() - 6;
    let results = run("cli-preflight", s);
    assert_eq!(results[sick]["ok"]["exit"], 1);
    assert_eq!(results[report]["ok"]["exit"], 1);
    assert!(
        output(&results[started]).starts_with("Work state: "),
        "{}",
        output(&results[started])
    );
    assert_eq!(results[ready]["ok"]["json"]["data"]["state"], "READY");
    assert_eq!(results[blocked]["ok"]["exit"], 2);
    assert!(output(&results[blocked]).starts_with("Execution mode: BLOCKED"));
}

#[test]
fn an_mcp_client_is_offered_what_v2_offers_when_there_is_a_host() {
    let mut s = Builder::default();
    let list = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    s.step(json!({"do": "status"}));
    let scratch = crate::common::Scratch::new("hosted");
    let root = scratch.0.join("project");
    crate::common::compare(&[crate::common::Case {
        name: "hosted".into(),
        root: root.clone(),
        files: crate::differential::project(),
        script: s.0,
    }]);
    let (mut plane, _) = open(&root, &json!({"now": 1_700_000_500.0, "ids": 9_000}));
    let hello = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params":
        {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {}}});
    let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let doctor = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": "doctor", "arguments": {}}});
    let lines = format!("{hello}\n{ready}\n{list}\n{doctor}\n");
    let mut written = Vec::new();
    server::serve(&mut plane, lines.as_bytes(), &mut written).expect("it serves");
    let written = String::from_utf8(written).expect("text");
    let answers: Vec<Value> = written
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSON"))
        .collect();
    let offered: Vec<&str> = answers[1]["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect();
    let expected: Vec<&str> = CATALOGUE
        .iter()
        .filter(|tool| !tool.local_only)
        .map(|tool| tool.name.as_str())
        .collect();
    assert_eq!(offered, expected);
    assert!(offered.contains(&"doctor"));
    assert_eq!(answers[2]["result"]["isError"], false);
    // Without a host none of the four is offered, and each is refused.
    plane.host = None;
    assert!(
        plane
            .tools()
            .iter()
            .all(|t| !HOSTED.contains(&t.name.as_str()))
    );
    for name in HOSTED {
        let mut arguments = Record::new();
        if name.starts_with("work_") {
            arguments.insert("request".into(), "Fix app.py".into());
        }
        let refused = call(&mut plane, name, &arguments, true).expect_err("no host");
        assert_eq!(refused.code(), Some("HOST_REQUIRED"));
    }
}
