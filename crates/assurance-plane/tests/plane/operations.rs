//! The operations of `api.py` by name, as the owner and as an MCP client reach them.

use crate::common::{Builder, entity, oracle};
use crate::differential::{claim, code, contract, knowledge_entity, progress, run};
use crate::engine::{FAILS, HOLDS, Held, PASSES, verifier, work};
use crate::random::Rng;
use adk_assurance::mcp::Tool;
use adk_assurance_plane::api::{ADDED, CATALOGUE, HOSTED};
use adk_knowledge::contract::ContextContract;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn call(name: &str, arguments: Value) -> Value {
    json!({"do": "call", "name": name, "arguments": arguments, "local": true})
}

fn remote(name: &str, arguments: Value) -> Value {
    json!({"do": "call", "name": name, "arguments": arguments, "local": false})
}

/// The operations both runtimes have.
fn shared() -> impl Iterator<Item = &'static Tool> {
    let added = |tool: &&Tool| ADDED.contains(&tool.name.as_str());
    CATALOGUE.iter().filter(move |tool| !added(tool))
}

#[test]
fn five_operations_are_added_to_those_of_v2() {
    let added: Vec<_> = CATALOGUE.iter().skip(shared().count()).collect();
    let expected = [
        ("compile_context", true, false),
        ("open_questions", true, false),
        ("propose_answer", false, false),
        ("confirm_answer", false, true),
        ("work_prove", false, false),
    ];
    assert_eq!(ADDED, expected.map(|(name, ..)| name));
    let shown = added
        .iter()
        .map(|t| (t.name.as_str(), t.read_only, t.local_only));
    assert_eq!(shown.collect::<Vec<_>>(), expected);
    for tool in &added {
        assert_eq!(tool.input_schema["additionalProperties"], false);
    }
    let tool = added[0];
    let properties = &tool.input_schema["properties"];
    let names: Vec<&String> = properties.as_object().expect("properties").keys().collect();
    assert_eq!(names, ["task_id", "role", "contract", "budget", "level"]);
    let roles = ContextContract::role_names().to_vec();
    assert_eq!(properties["role"]["enum"], json!(roles));
}

#[test]
fn the_catalogue_is_the_one_of_v2() {
    let answer = oracle(&[json!({"op": "mcp_catalogue"})]).remove(0);
    let ours: Vec<Value> = shared()
        .map(|tool| {
            json!({"name": tool.name, "schema": tool.input_schema,
                "read_only": tool.read_only, "local_only": tool.local_only})
        })
        .collect();
    assert_eq!(answer["tools"], Value::from(ours));
    for name in HOSTED {
        assert!(CATALOGUE.iter().any(|tool| tool.name == name), "{name}");
    }
}

/// Every operation with no arguments, with an unknown one and with each argument given
/// each kind of value, so every message of every schema is compared.
#[test]
fn arguments_are_refused_in_the_same_words() {
    let mut s = Builder::default();
    let odd = [
        json!(null),
        json!(true),
        json!(0),
        json!(-2.5),
        json!(""),
        json!("it's \"x\"\n"),
        json!([]),
        json!([1, ""]),
        json!([{}]),
        json!({}),
        json!({"a": [null, false]}),
    ];
    for tool in shared() {
        let properties = tool.input_schema["properties"]
            .as_object()
            .expect("properties");
        s.step(call(&tool.name, json!({"extra": 1, "Another": 2, "ñ": 3})));
        for name in properties.keys() {
            for value in &odd {
                s.step(call(&tool.name, json!({name: value, "unknown": value})));
            }
        }
    }
    for local in [true, false] {
        s.step(json!({"do": "call", "name": "no_such", "arguments": {}, "local": local}));
    }
    for tool in shared().filter(|tool| tool.local_only) {
        s.step(remote(&tool.name, json!({"unknown": 1})));
    }
    let results = run("arguments", s);
    let denied = shared().filter(|tool| tool.local_only).count();
    let count = |wanted: &str| results.iter().filter(|r| code(r) == wanted).count();
    assert_eq!(count("PERMISSION_DENIED"), denied);
    assert_eq!(count("UNKNOWN_OPERATION"), 2);
    assert_eq!(count("INVALID_INPUT"), results.len() - denied - 2);
}

#[test]
fn a_worker_goes_from_joining_to_completion() {
    let mut s = Builder::default();
    let unit = verifier("unit", HOLDS, json!([0]));
    s.step(call("approve_command", json!({"command": HOLDS})));
    let task = s.step(call(
        "task_create",
        json!({"contract": work(json!(["app.py"]), "LOW", json!([unit]))}),
    ));
    let task = json!({"$ref": [task, "data", "id"]});
    s.step(call(
        "assurance_compile",
        json!({"task_id": task, "phase": "INITIAL"}),
    ));
    s.step(remote("work_next", json!({})));
    s.step(call("task_ready", json!({"task_id": task})));
    let next = s.step(remote("work_next", json!({})));
    let agent = s.step(remote(
        "agent_join",
        json!({"name": "Ada", "capabilities": ["code"]}),
    ));
    let session = json!({"$ref": [agent, "data", "session"]});
    let held = json!({"task_id": task, "session": session});
    s.step(remote("claim_task", held.clone()));
    let with = |extra: Value| {
        let mut arguments = held.clone();
        for (key, value) in extra.as_object().expect("arguments") {
            arguments[key] = value.clone();
        }
        arguments
    };
    s.step(remote(
        "work_checkpoint",
        with(json!({"reason": "blocked"})),
    ));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 2\n"}));
    s.step(json!({"do": "advance", "seconds": 1}));
    // The verifier fails: the refusal says what is unproven.
    let refused = s.step(remote("work_finish", held.clone()));
    s.step(remote(
        "work_checkpoint",
        with(json!({"reason": "handoff", "next_action": "repair it"})),
    ));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\n# checked\n"}));
    s.step(json!({"do": "advance", "seconds": 1}));
    s.step(remote("work_verify", held.clone()));
    s.step(json!({"do": "advance", "seconds": 1}));
    s.step(remote(
        "work_checkpoint",
        with(json!({"reason": "slice_complete"})),
    ));
    s.step(json!({"do": "advance", "seconds": 1}));
    s.step(remote(
        "work_checkpoint",
        with(json!({"reason": "before_release", "summary": ["did it"]})),
    ));
    s.step(json!({"do": "advance", "seconds": 1}));
    let again = s.step(remote(
        "work_checkpoint",
        with(json!({"reason": "context_limit"})),
    ));
    let finished = s.step(remote(
        "work_finish",
        with(json!({"summary": ["all of it"]})),
    ));
    s.step(remote("work_finish", held.clone()));
    s.step(remote("work_next", json!({})));
    s.step(remote("task_list", json!({})));
    s.step(remote("timeline", json!({"identifier": task, "limit": 40})));
    let results = run("worker", s);
    assert_eq!(results[next]["ok"]["data"]["state"], "READY");
    assert_eq!(
        results[refused]["ok"]["data"]["code"],
        "VERIFICATION_FAILED"
    );
    assert_eq!(
        results[again]["ok"]["data"]["context"]["completed_work"],
        json!(["previously verified: unit"])
    );
    assert_eq!(results[finished]["ok"]["data"]["status"], "PASS");
}

/// A task derived from a request takes in its own new files; the rest needs a reason.
#[test]
fn the_scope_grows_on_the_record() {
    let mut s = Builder::default();
    let mut data = work(
        json!(["src/a.py"]),
        "LOW",
        json!([verifier("unit", PASSES, json!([0]))]),
    );
    data["context"] = json!(["request digest abc"]);
    s.step(json!({"do": "write", "path": "src/a.py", "text": "a = 1\n"}));
    s.step(json!({"do": "write", "path": "lib/old.py", "text": "old = 1\n"}));
    let held = Held::new(&mut s, data);
    let owner = json!({"task_id": held.task, "session": held.session});
    let widen = |paths: Value, reason: &str| {
        remote(
            "work_widen",
            json!({"task_id": held.task, "session": held.session, "paths": paths,
                "reason": reason}),
        )
    };
    let mut refused = Vec::new();
    for (code, paths, reason) in [
        ("REASON_REQUIRED", json!(["lib"]), " \u{1c}\t"),
        ("INVALID_PATH", json!([]), "why"),
        ("INVALID_PATH", json!(["."]), "why"),
        ("INVALID_PATH", json!(["../x.py"]), "why"),
        (
            "PROTECTED_CHANGE",
            json!(["lib", "policies/risk.md"]),
            "why",
        ),
    ] {
        refused.push((s.step(widen(paths, reason)), code));
    }
    for path in [
        "src/new.py",
        "Tests/deep/x.py",
        "web/test_a.py",
        "web/a_test.py",
        "web/a.test.js",
        "web/a.spec.ts",
    ] {
        s.step(json!({"do": "write", "path": path, "text": "x = 1\n"}));
    }
    s.step(json!({"do": "write", "path": "lib/old.py", "text": "old = 2\n"}));
    let outside = s.step(remote("work_verify", owner.clone()));
    let widened = s.step(widen(
        json!(["lib/old.py", "./lib/old.py", "src/a.py"]),
        " the cause is there\u{1f}",
    ));
    let again = s.step(widen(json!(["lib/old.py"]), "nothing new"));
    s.step(json!({"do": "advance", "seconds": 1}));
    let finished = s.step(remote("work_finish", owner));
    s.step(widen(json!(["other"]), "too late"));
    s.step(remote("task_list", json!({})));
    s.step(remote("assurance_status", json!({})));
    s.step(remote(
        "timeline",
        json!({"identifier": held.task, "limit": 60}),
    ));
    let results = run("widening", s);
    for (step, code) in refused {
        assert!(
            results[step].to_string().contains(code),
            "{}",
            results[step]
        );
    }
    let message = results[outside].to_string();
    assert!(
        message.contains("Changes outside task scope: lib/old.py. Undo"),
        "{message}"
    );
    assert_eq!(
        results[widened]["ok"]["data"]["added"],
        json!(["lib/old.py"])
    );
    assert_eq!(results[again]["ok"]["data"]["added"], json!([]));
    assert_eq!(results[finished]["ok"]["data"]["status"], "PASS");
}

/// A contract that somebody wrote keeps its scope, and other new files are never added.
#[test]
fn a_written_scope_does_not_grow_by_itself() {
    for (context, path) in [
        (json!([]), "src/new.py"),
        (json!(["request digest abc"]), "web/latest.py"),
        (json!(["request digest abc"]), "loose.py"),
        (json!(["request digest abc"]), "policies/test_rules.py"),
    ] {
        let mut s = Builder::default();
        s.step(json!({"do": "write", "path": "src/a.py", "text": "a = 1\n"}));
        let mut data = work(
            json!(["src/a.py", "app.py"]),
            "LOW",
            json!([verifier("unit", PASSES, json!([0]))]),
        );
        data["context"] = context;
        let held = Held::new(&mut s, data);
        s.step(json!({"do": "write", "path": path, "text": "x = 1\n"}));
        let refused = s.step(remote(
            "work_verify",
            json!({"task_id": held.task, "session": held.session}),
        ));
        s.step(remote("task_list", json!({})));
        let results = run("written", s);
        assert!(results[refused].to_string().contains(path));
        assert!(results[refused].to_string().contains("SCOPE_EXCEEDED"));
    }
}

#[test]
fn completion_explains_what_it_refuses() {
    let mut s = Builder::default();
    // Verified once, and then the tree moves: `finish` does not verify a second time.
    let held = Held::new(
        &mut s,
        work(
            json!(["app.py"]),
            "LOW",
            json!([verifier("unit", HOLDS, json!([0]))]),
        ),
    );
    let arguments = json!({"task_id": held.task, "session": held.session});
    s.step(remote("record_evidence", arguments.clone()));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmore = 2\n"}));
    let stale = s.step(remote("work_finish", arguments.clone()));
    // The same on a schema without obligations, where the criteria are what is unproven.
    s.step(json!({"do": "schema", "version": "1"}));
    s.step(remote(
        "work_checkpoint",
        json!({"task_id": held.task, "session": held.session, "reason": "blocked"}),
    ));
    s.step(remote("work_verify", arguments.clone()));
    s.step(remote("assurance_status", json!({})));
    s.step(remote("work_finish", arguments));
    s.step(remote(
        "work_finish",
        json!({"task_id": held.task, "session": "someone else"}),
    ));
    let results = run("refusals", s);
    let answer = &results[stale]["ok"]["data"];
    assert_eq!(answer["status"], "BLOCKED");
    assert_ne!(answer["code"], "VERIFICATION_FAILED");
}

#[test]
fn an_mcp_client_sees_a_worker_and_not_the_owner() {
    let mut s = Builder::default();
    let mut messages = Vec::new();
    let mut ask = |name: &str, arguments: Value| {
        let id = messages.len();
        messages.push(json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}}));
    };
    ask("status", json!({}));
    ask(
        "agent_join",
        json!({"name": "Ada", "capabilities": ["code"]}),
    );
    ask(
        "task_create",
        json!({"contract": contract(json!(["app.py"]), json!([]), json!([]))}),
    );
    ask(
        "claim_task",
        json!({"task_id": "TASK-1", "session": "nobody"}),
    );
    ask("claim_task", json!({"task_id": 5}));
    ask("query_knowledge", json!({"text": "app", "limit": 2}));
    ask("query_knowledge", json!({"limit": 501}));
    ask(
        "query_knowledge",
        json!({"at_version": 0, "historical": true, "graph": "code"}),
    );
    ask("knowledge_health", json!({}));
    ask("assurance_registry", json!({}));
    ask("assurance_integrity", json!({}));
    ask(
        "record_discovery",
        json!({"data": claim("app.py".into(), json!(5), "human")}),
    );
    ask(
        "plan_audit",
        json!({"plan": {"objective": "x", "assumptions": ["y"]}}),
    );
    ask("no_such_tool", json!({}));
    s.step(json!({"do": "mcp", "messages": messages}));
    let results = run("client", s);
    assert_eq!(results[0]["ok"][2]["error"]["code"], -32602);
    assert_eq!(results[0]["ok"][3]["result"]["isError"], true);
}

/// The real program over real pipes.
#[test]
fn the_server_answers_line_by_line_and_ends_with_its_input() {
    let mut s = Builder::default();
    s.step(json!({"do": "status"}));
    let scratch = crate::common::Scratch::new("server");
    let root = scratch.0.join("project");
    crate::common::compare(&[crate::common::Case {
        name: "server".into(),
        root: root.clone(),
        files: crate::differential::project(),
        script: s.0,
    }]);
    let program = env!("CARGO_BIN_EXE_adk-mcp");
    let mut server = Command::new(program)
        .arg(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the server starts");
    let mut input = server.stdin.take().expect("stdin");
    let mut lines = BufReader::new(server.stdout.take().expect("stdout")).lines();
    let mut ask = |line: &str| -> Value {
        writeln!(input, "{line}").expect("the server reads");
        let answer = lines.next().expect("an answer").expect("text");
        serde_json::from_str(&answer).expect("JSON")
    };
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params":
        {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test"}}});
    assert_eq!(
        ask(&hello.to_string())["result"]["protocolVersion"],
        "2025-06-18"
    );
    // A line beyond any limit is refused and the next one still answered.
    let endless = "é".repeat(5_000_000);
    assert_eq!(ask(&endless)["error"]["code"], -32600);
    // The longest line that is read whole ends where the next one starts.
    let longest = "x".repeat(4 * adk_assurance::mcp::MAX_MESSAGE);
    assert_eq!(ask(&longest)["error"]["code"], -32600);
    let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    let list = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    let listed = ask(&format!("{ready}\n{list}"));
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect();
    let offered = |tool: &&adk_assurance::mcp::Tool| {
        !tool.local_only && !HOSTED.contains(&tool.name.as_str())
    };
    let expected: Vec<&str> = CATALOGUE
        .iter()
        .filter(offered)
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(names, expected);
    let status = json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": {"name": "status", "arguments": {}}});
    let status = ask(&status.to_string());
    assert_eq!(
        status["result"]["structuredContent"]["data"]["audit"]["status"],
        "PASS"
    );
    drop(input);
    assert!(server.wait().expect("the server ends").success());

    let nowhere = Command::new(program)
        .arg(scratch.0.join("missing"))
        .output();
    assert_eq!(nowhere.expect("it runs").status.code(), Some(1));
    for wrong in [&["--help"][..], &[".", "."]] {
        let usage = Command::new(program).args(wrong).output();
        assert_eq!(usage.expect("it runs").status.code(), Some(2));
    }
    // Without a project it serves the folder it is started in.
    let here = Command::new(program)
        .current_dir(&root)
        .stdin(Stdio::null())
        .status();
    assert!(here.expect("it runs").success());
}

/// Two tasks and two sessions, driven only through operations.
pub fn script(seed: u64) -> Vec<Value> {
    let mut rng = Rng(seed);
    let mut s = Builder::default();
    let graph = s.step(json!({"do": "apply", "behind": 0, "reason": "seed",
        "changes": [knowledge_entity("requirement", "Value stays", "human")]}));
    let requirement = entity(graph, 0);
    let mut held = Vec::new();
    for scope in ["app.py", "docs/guide.md"] {
        let kind = rng.pick(&["unit", "integration", "security"]);
        let command = rng.pick(&[
            HOLDS.to_vec(),
            HOLDS.to_vec(),
            PASSES.to_vec(),
            FAILS.to_vec(),
        ]);
        let risk = rng.pick(&["LOW", "STANDARD", "HIGH"]);
        held.push(Held::planned(
            &mut s,
            work(
                json!([scope]),
                risk,
                json!([verifier(kind, command, json!([0]))]),
            ),
        ));
    }
    // Longer than the script: a lease that runs out is kept here and lost in v2 (`leases.rs`).
    s.step(call(
        "claim_task",
        json!({"task_id": held[0].task, "session": held[0].session, "seconds": 3_600}),
    ));
    let reasons = adk_assurance_plane::work::CHECKPOINT_REASONS;
    for _ in 0..35 {
        let one = &held[usize::from(rng.below(4) == 0)];
        let other = &held[usize::from(rng.below(12) == 0)];
        let (task, session) = (&one.task, &other.session);
        let owned = json!({"task_id": task, "session": session});
        let step = match rng.below(25) {
            0 | 1 => remote(
                "claim_task",
                json!({"task_id": task, "session": session, "seconds": 3_600}),
            ),
            2 | 3 => remote("work_verify", owned),
            4 | 5 => remote("work_finish", owned),
            6..=8 => {
                let reason = rng.pick(&reasons);
                let mut arguments = json!({"task_id": task, "session": session, "reason": reason});
                if rng.below(3) == 0 {
                    arguments["summary"] = json!(["wrote it"]);
                }
                if rng.below(3) == 0 {
                    arguments["next_action"] = "look again".into();
                }
                remote("work_checkpoint", arguments)
            }
            9 => remote("work_next", json!({})),
            10 => remote("assurance_verify", owned),
            11 => remote("assurance_debt", json!({"task_id": task})),
            12 => remote("get_context", json!({"task_id": task, "budget": 40_000})),
            13 => remote(
                "query_knowledge",
                json!({"text": rng.pick(&["value", "app", ""])}),
            ),
            14 => remote("impact_analysis", json!({"identifier": requirement})),
            15 => {
                let authority = rng.pick(&["inference", "human"]);
                let mut data = claim(requirement.clone(), json!(rng.below(3)), authority);
                data["observation"] = "INFERRED".into();
                remote("record_discovery", json!({"data": data}))
            }
            16 => remote("release_task", owned),
            17 => call("task_ready", json!({"task_id": task})),
            18 => call("assurance_compile", json!({"task_id": task})),
            19 => remote(
                "heartbeat",
                json!({"task_id": task, "session": session, "seconds": 3_600}),
            ),
            20 => remote(
                "checkpoint_task",
                json!({"task_id": task, "session": session, "data": progress("on")}),
            ),
            21 => remote("record_evidence", owned),
            22 => remote("reconcile", json!({})),
            _ => {
                let text = rng.pick(&["value = 1\n", "value = 1\n# a\n", "value = 2\n"]);
                json!({"do": "write", "path": "app.py", "text": text})
            }
        };
        s.step(step);
        s.step(json!({"do": "advance", "seconds": rng.pick(&[0, 1, 2, 30])}));
    }
    for name in ["status", "timeline", "get_ready_tasks", "assurance_status"] {
        s.step(remote(name, json!({})));
    }
    s.0
}
