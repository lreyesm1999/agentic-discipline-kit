//! From a request to a claimed task: `work.derive` and `work.start` against v2, over
//! projects with and without gates, requirements, tasks and protected paths.

use crate::common::{Builder, Case, Scratch, compare, entity, setting};
use crate::differential::{UNIT, code, contract, knowledge_entity};
use crate::engine::{FAILS, HOLDS};
use crate::random::Rng;
use serde_json::{Value, json};

fn project() -> Value {
    json!({
        "app.py": "value = 1\n",
        "src/billing/invoice.py": "def total_invoice(lines):\n    return sum(lines)\n",
        "src/billing/tax.py": "def invoice_tax(total):\n    return total * 0.21\n",
        "src/auth/session.py": "def open_session(user):\n    return user\n",
        "src/orders.py": "class Orders:\n    def filter_orders(self):\n        pass\n",
        "tests/test_orders.py": "import orders\nassert orders\n",
        "web/pedido-lista.ts": "export const pedidos = [];\n",
        "src/año.py": "calendario = 1\n",
        "docs/plan.md": "# Plan\nFilter the orders by status\n",
        "docs/pedidos.rst": "Los pedidos se filtran por estado\n",
        "docs/NOTES.TXT": "Remember the calendar\n",
        "specs/orders.md": "Orders are listed by date\n",
        "policies/quality.md": "Keep orders simple\n",
        "AGENTS.md": "orders and sessions\n",
        ".agentic/skills/orders/SKILL.md": "orders orders\n",
        ".claude/skills/agentic-orders/SKILL.md": "orders\n",
        "migrations/001_drop_password.sql": "drop table password;\n",
        "api/payment_role_lock.py": "token = 'x'\n",
    })
}

const REQUESTS: [&str; 26] = [
    "Add a filter to the orders list",
    "Añade un filtro por estado a la lista de pedidos",
    "Arregla el cálculo del total en src/billing/invoice.py",
    "Fix src/orders.py, and tests/test_orders.py.",
    "Haz lo que dice docs/plan.md",
    "Do what docs/plan.md and docs/pedidos.rst say: filter orders",
    "Read docs/NOTES.TXT",
    "Update specs/orders.md",
    "Cambia policies/quality.md y src/orders.py;",
    "Quiero que src/año.py tenga calendario",
    "please implement the",
    "o.. y-- -- // ..",
    "¿Qué tal?",
    "¡Mejora la sesión! open_session 会话",
    "Change api/payment_role_lock.py and migrations/001_drop_password.sql",
    "session orders invoice tax calendar value filter total",
    "zzz qqq www orders",
    "\u{1c}  ORDERS \t list\u{a0}\n",
    "orders list",
    "Change AGENTS.md about orders",
    "src/orders.py src/billing/tax.py src/billing/invoice.py",
    "work on ./src/orders.py, not SRC/ORDERS.PY",
    "invoice \"quoted\" 'text' \\ back\\slash \u{7f}",
    "   ",
    "the password = hunter2 of src/orders.py",
    "İstanbul Straße ΣΟΦΟΣ orders",
];

/// Configurations of the gates, by what a project may have written.
fn configurations() -> Vec<(&'static str, Option<Value>)> {
    let gate = |name: &str, command: Value| json!({"name": name, "command": command});
    let mut optional = gate("unit", json!(UNIT));
    optional["required"] = false.into();
    vec![
        ("none", None),
        (
            "behaviour",
            Some(json!({"project": "x", "gates": [
                gate("Unit tests", json!(HOLDS)), gate("lint", json!("git  --version")),
                gate("lint again", json!("git --version")), gate("coverage", json!(UNIT)),
            ]})),
        ),
        (
            "every kind",
            Some(json!({"project": "x", "gates": [
                gate("mutation-test", json!(["a"])), gate("Integration", json!(["b"])),
                gate("acceptance spec", json!(["c"])), gate("property", json!(["d"])),
                gate("security-test", json!(["e"])), gate("architecture", json!(["f"])),
                gate("migration", json!(["g"])), gate("regression", json!(["h"])),
                gate("specs", json!("i  j\u{a0}k")), optional.clone(),
            ]})),
        ),
        (
            "nothing about behaviour",
            Some(json!({"project": "x", "gates": [
                gate("typecheck", json!("t")), gate("coverage", json!("c")), optional.clone(),
            ]})),
        ),
        (
            "only optional",
            Some(json!({"project": "x", "gates": [optional]})),
        ),
        (
            "invalid",
            Some(json!({"project": "", "gates": [{"name": "x"}], "more": 1})),
        ),
        ("not JSON", Some("{\"project\": ".into())),
        ("a list", Some(json!([]))),
    ]
}

fn configure(s: &mut Builder, name: &str, configuration: &Value) {
    let text = match configuration {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    s.step(json!({"do": "write", "path": name, "text": text}));
}

fn call(name: &str, arguments: Value) -> Value {
    json!({"do": "call", "name": name, "arguments": arguments, "local": true})
}

fn derive(request: &str) -> Value {
    call("work_derive", json!({"request": request}))
}

fn start(request: &str) -> Value {
    call("work_start", json!({"request": request}))
}

fn run(name: &str, script: Builder) -> Vec<Value> {
    let scratch = Scratch::new("start");
    let case = Case {
        name: name.into(),
        root: scratch.0.join("project"),
        files: project(),
        script: script.0,
    };
    compare(&[case]).remove(0)
}

fn working(s: &mut Builder) {
    let gates = configurations().swap_remove(1).1.expect("gates");
    configure(s, "agentic.config.json", &gates);
}

fn requirement(name: &str, extra: Value) -> Value {
    let mut entity = knowledge_entity("requirement", name, "human");
    for (key, value) in extra.as_object().expect("fields") {
        entity[key] = value.clone();
    }
    entity
}

#[test]
fn every_request_is_derived_as_v2_derives_it() {
    let mut s = Builder::default();
    working(&mut s);
    let steps: Vec<usize> = REQUESTS.map(|request| s.step(derive(request))).to_vec();
    let results = run("requests", s);
    let of = |index: usize| &results[steps[index]]["ok"]["data"];
    let decisions = |index: usize| -> Vec<&str> {
        let all = of(index)["decisions"].as_array().expect("decisions");
        all.iter()
            .map(|d| d["decision"].as_str().unwrap())
            .collect()
    };
    // Something of each kind is reached, so that the comparison is about something.
    assert_eq!(of(3)["contract"]["scope"].as_array().unwrap().len(), 2);
    assert!(of(5)["contract"]["scope"].as_array().unwrap().len() > 2);
    assert_eq!(decisions(7), ["protected_contracts"]);
    assert_eq!(decisions(10), ["scope"]);
    assert_eq!(decisions(14), ["critical_risk"]);
    assert_eq!(code(&results[steps[23]]), "INVALID_REQUEST");
}

#[test]
fn the_gates_of_the_project_are_its_verifiers() {
    for (name, configuration) in configurations() {
        for file in ["agentic.config.json", "agentic.config.example.json"] {
            let mut s = Builder::default();
            if let Some(configuration) = &configuration {
                configure(&mut s, file, configuration);
            }
            let derived = s.step(derive(REQUESTS[3]));
            let started = s.step(start(REQUESTS[3]));
            s.step(call("status", json!({})));
            let results = run(name, s);
            let expected = if matches!(name, "behaviour" | "every kind") {
                Value::Null
            } else {
                "conflicting_requirements".into()
            };
            let decision = &results[derived]["ok"]["data"]["decisions"][0]["decision"];
            assert_eq!(decision, &expected, "{name}");
            let state = &results[started]["ok"]["data"]["state"];
            assert_eq!(state == "READY", expected.is_null(), "{name}: {state}");
        }
    }
}

#[test]
fn requirements_give_the_criteria() {
    let mut s = Builder::default();
    working(&mut s);
    s.step(json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
        requirement("Orders filter", json!({"acceptance": ["Filters by status", " ", "Keeps the rest"]})),
        requirement("Orders", json!({"statement": "The filter of the list", "acceptance": [7, null]})),
        requirement("Invoice total", json!({"excerpt": "orders", "acceptance": "ab c"})),
        requirement("Sessions", json!({"acceptance": {"k": 1}})),
        requirement("Old orders", json!({"lifecycle": "RETIRED"})),
        requirement("Stale orders", json!({"stale": true})),
        knowledge_entity("decision", "Orders", "human"),
    ]}));
    for request in REQUESTS {
        s.step(derive(request));
    }
    let started = s.step(start("Filter the orders and the invoice in src/orders.py"));
    let results = run("requirements", s);
    let started = &results[started]["ok"]["data"];
    let matched = started["provenance"]["requirements_matched"].as_array();
    assert_eq!(matched.expect("requirements").len(), 3);
    assert_eq!(started["state"], "READY");
    // A field with a value that cannot be read stops both.
    let mut s = Builder::default();
    s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
        requirement("Orders", json!({"acceptance": 5}))]}),
    );
    let mut odd = derive(REQUESTS[0]);
    odd["odd"] = true.into();
    let refused = s.step(odd);
    assert!(run("odd", s)[refused]["error"].is_string());
}

/// A requirement that mentions a file is not a part of that file.
#[test]
fn only_what_the_code_says_gives_the_scope() {
    let mut s = Builder::default();
    working(&mut s);
    let elsewhere = json!({"source_ref": "src/auth/session.py"});
    s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
        requirement("The calendario", elsewhere)]}),
    );
    let derived = s.step(derive("Change the calendario"));
    let results = run("scope", s);
    let scope = &results[derived]["ok"]["data"]["contract"]["scope"];
    assert_eq!(scope, &json!(["src/año.py"]));
}

#[test]
fn a_request_becomes_a_claimed_task_and_ends() {
    let mut s = Builder::default();
    working(&mut s);
    let first = s.step(call(
        "work_start",
        json!({"request": "Fix app.py", "agent": "Ada", "capabilities": ["code", "testing"]}),
    ));
    let task = json!({"$ref": [first, "data", "task", "id"]});
    let session = json!({"$ref": [first, "data", "session"]});
    let same = s.step(start(" fix   APP.py\n"));
    let inside = s.step(start("Something else for app.py"));
    let waiting = s.step(start("Fix src/orders.py"));
    let overlap = s.step(start("Fix src/orders.py and tests/test_orders.py"));
    s.step(json!({"do": "write", "path": "app.py", "text": "value = 1\nmore = 2\n"}));
    s.step(json!({"do": "write", "path": "tests/test_app.py", "text": "import app\n"}));
    s.step(json!({"do": "advance", "seconds": 1}));
    let held = json!({"task_id": task, "session": session});
    s.step(call("work_verify", held.clone()));
    s.step(call("work_finish", held));
    let again = s.step(start("Fix app.py"));
    s.step(call("status", json!({})));
    s.step(call("timeline", json!({"limit": 200})));
    let results = run("life", s);
    let of = |step: usize| &results[step]["ok"]["data"];
    assert_eq!(of(first)["lease"]["state"], "ACTIVE");
    assert_eq!(of(first)["approved_commands"].as_array().unwrap().len(), 3);
    assert_eq!(of(same)["matched_by"], "the same request was made before");
    let covered = of(inside)["matched_by"].as_str().expect("text");
    assert!(covered.starts_with("an open task already covers"));
    assert_eq!(
        of(waiting)["readiness"]["reasons"][0]["type"],
        "working_tree_claimed"
    );
    assert_eq!(
        of(overlap)["task"]["dependencies"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(of(overlap)["state"], "WAITING");
    assert!(of(again)["state"].is_string());
}

#[test]
fn what_stops_a_request_is_said() {
    let mut s = Builder::default();
    working(&mut s);
    let unclaimed = s.step(call(
        "work_start",
        json!({"request": "Fix app.py", "claim": false}),
    ));
    let unable = s.step(call(
        "work_start",
        json!({"request": "Fix app.py", "capabilities": ["juggling"]}),
    ));
    let nobody = s.step(call(
        "work_start",
        json!({"request": "Fix app.py", "agent": " "}),
    ));
    // The task of somebody else over the same files, whose verifier nobody approved.
    let mut theirs = contract(
        json!(["src/orders.py", "docs/plan.md"]),
        json!([]),
        json!([]),
    );
    theirs["verification"][0]["command"] = json!(FAILS);
    let written = s.step(json!({"do": "create_task", "contract": theirs}));
    let blocked = s.step(start("Fix src/orders.py"));
    s.step(
        json!({"do": "transition", "task": {"$ref": [written, "id"]}, "to": "CANCELLED",
        "reason": "not wanted"}),
    );
    let secret = s.step(start(REQUESTS[24]));
    let protected = s.step(start(REQUESTS[7]));
    for mode in ["DEGRADED", "BLOCKED"] {
        s.step(
            json!({"do": "flight", "flight": {"mode": mode, "reason": "no control plane",
            "requirements": [], "status": "FAIL"}}),
        );
        s.step(start("Fix app.py"));
        s.step(call("preflight", json!({})));
        s.step(call("preflight", json!({"repair": false, "deep": false})));
    }
    let (degraded, stopped) = (s.0.len() - 7, s.0.len() - 3);
    let results = run("stops", s);
    let of = |step: usize| &results[step]["ok"]["data"];
    assert_eq!(of(unclaimed)["session"], Value::Null);
    assert_eq!(code(&results[unable]), "INVALID_AGENT");
    assert_eq!(code(&results[nobody]), "INVALID_AGENT");
    assert_eq!(of(blocked)["state"], "BLOCKED");
    assert_eq!(code(&results[secret]), "SECRET_REJECTED");
    assert_eq!(
        of(protected)["decisions"][0]["decision"],
        "protected_contracts"
    );
    assert_eq!(code(&results[degraded + 1]), "OK");
    assert_eq!(code(&results[degraded]), "DEGRADED_MODE");
    assert_eq!(code(&results[stopped]), "NOT_READY");
}

/// A policy may name a folder with its last bar; `work._protected` compares the name whole.
#[test]
fn protected_paths_are_compared_as_v2_compares_them() {
    let mut s = Builder::default();
    working(&mut s);
    let status = s.step(
        json!({"do": "query", "text": "", "graph": null, "historical": true,
        "limit": 500, "at_version": null}),
    );
    s.step(json!({"do": "policy", "protected_paths": ["src/", "app.py/", "docs"]}));
    for request in [
        "Fix app.py",
        "Fix src/orders.py",
        "Fix docs/plan.md tests/test_orders.py",
    ] {
        s.step(derive(request));
    }
    let results = run("policy", s);
    assert!(results[status]["ok"].is_array());
    let decided = |step: usize| &results[step]["ok"]["data"]["decisions"];
    assert_eq!(decided(3), &json!([]));
    assert_eq!(decided(4)[0]["decision"], "protected_contracts");
}

/// Random projects: some requirements, tasks and gates, and then requests.
fn script(seed: u64) -> Vec<Value> {
    let mut rng = Rng(seed);
    let mut s = Builder::default();
    let mut gates = configurations();
    let chosen = if rng.below(4) == 0 {
        rng.below(gates.len() as u64) as usize
    } else {
        1
    };
    if let Some(gates) = gates.swap_remove(chosen).1 {
        configure(&mut s, "agentic.config.json", &gates);
    }
    let words = [
        "orders", "invoice", "pedidos", "session", "filter", "total", "lista",
    ];
    let mut changes = Vec::new();
    for _ in 0..=rng.below(4) {
        let name = format!("{} {}", rng.pick(&words), rng.pick(&words));
        let criteria: Vec<String> = (0..rng.below(3))
            .map(|n| format!("criterion {n}"))
            .collect();
        changes.push(requirement(
            &name,
            json!({"acceptance": criteria,
            "statement": format!("the {} must work", rng.pick(&words))}),
        ));
    }
    let graph = s.step(json!({"do": "apply", "behind": 0, "reason": "seed", "changes": changes}));
    let mut held: Option<Value> = None;
    for _ in 0..12 {
        let mut request = (*rng.pick(&REQUESTS)).to_owned();
        if rng.below(2) == 0 {
            request = format!("{} {} {request}", rng.pick(&words), rng.pick(&words));
        }
        match rng.below(8) {
            0 => {
                s.step(derive(&request));
            }
            1 => {
                s.step(
                    json!({"do": "lifecycle", "id": entity(graph, 0), "state": "RETIRED",
                    "reason": "over"}),
                );
            }
            2 => {
                let path = rng.pick(&["src/orders.py", "app.py", "src/new_orders.py"]);
                s.step(json!({"do": "write", "path": path,
                    "text": format!("value = 1\norders = {}\n", rng.below(9))}));
                s.step(call("reconcile", json!({})));
            }
            3 => {
                if let Some(held) = &held {
                    let name = rng.pick(&["work_finish", "work_verify", "release_task"]);
                    s.step(call(name, held.clone()));
                }
            }
            4 => {
                s.step(json!({"do": "approve_command", "command": FAILS}));
                // Not so much that a lease has to be extended, which v2 does not do.
                s.step(json!({"do": "advance", "seconds": 10}));
            }
            _ => {
                let claim = rng.below(4) > 0;
                let step = s.step(call(
                    "work_start",
                    json!({"request": request, "claim": claim}),
                ));
                held = Some(json!({"task_id": {"$ref": [step, "data", "task", "id"]},
                    "session": {"$ref": [step, "data", "session"]}}));
            }
        }
    }
    s.step(call("work_next", json!({})));
    s.step(call("status", json!({})));
    s.0
}

#[test]
fn random_projects_are_worked_on_alike() {
    let scratch = Scratch::new("start-random");
    let seed = setting("ADK_PLANE_SEED", 210);
    let cases: Vec<Case> = (0..setting("ADK_PLANE_CASES", 12))
        .map(|index| Case {
            name: format!("start seed {}", seed + index),
            root: scratch.0.join(format!("case-{index}")),
            files: project(),
            script: script(seed + index),
        })
        .collect();
    let results = compare(&cases);
    let claimed = |r: &&Value| r["ok"]["data"]["lease"].is_object();
    assert!(results.iter().flatten().filter(claimed).count() > 0);
}
