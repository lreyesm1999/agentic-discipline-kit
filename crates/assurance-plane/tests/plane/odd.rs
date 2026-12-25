//! Values of the wrong type inside the objects an agent sends. The schemas only look at the
//! top level, so below it each runtime applies the rules of its own language.

use crate::common::{Builder, entity, id, session};
use crate::differential::{claim, contract, knowledge_entity, progress, run};
use serde_json::{Value, json};

fn odd() -> Vec<Value> {
    vec![
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(-2.5),
        json!(""),
        json!("anything"),
        json!([]),
        json!([1]),
        json!([null]),
        json!([["x"]]),
        json!([{}]),
        json!({}),
        json!({"a": 1}),
    ]
}

/// The path of every value below `data`, the first item of each list included.
fn places(data: &Value, at: &str, found: &mut Vec<String>) {
    let below: Vec<(String, &Value)> = match data {
        Value::Object(map) => map.iter().map(|(key, item)| (key.clone(), item)).collect(),
        Value::Array(items) => items.iter().take(1).map(|i| ("0".into(), i)).collect(),
        _ => return,
    };
    for (key, item) in below {
        let path = format!("{at}/{key}");
        found.push(path.clone());
        // A reference to an earlier step is one value.
        if item.get("$ref").is_none() {
            places(item, &path, found);
        }
    }
}

/// `data` once for every place in it and every odd value there.
fn variants(data: &Value) -> Vec<Value> {
    let mut paths = Vec::new();
    places(data, "", &mut paths);
    let mut all = Vec::new();
    for path in paths {
        for value in odd() {
            let mut changed = data.clone();
            *changed.pointer_mut(&path).expect("a place") = value;
            all.push(changed);
        }
    }
    all
}

/// How many of `steps` v2 accepted and refused: a test that only sees one is no test.
fn both_happened(results: &[Value], steps: &[usize]) {
    let accepted = steps
        .iter()
        .filter(|s| results[**s].get("ok").is_some())
        .count();
    assert!(
        accepted > 0 && accepted < steps.len(),
        "{accepted} of {}",
        steps.len()
    );
}

#[test]
fn a_contract_with_odd_values() {
    let mut data = contract(json!(["app.py"]), json!([]), json!([]));
    data["verification"][0]["inputs"] = json!(["app.py"]);
    data["assumptions"] = json!(["one"]);
    data["capabilities"] = json!(["code"]);
    data["priority"] = json!(5);
    let mut s = Builder::default();
    let mut steps = Vec::new();
    for contract in variants(&data) {
        s.step(json!({"do": "audit_plan", "contract": contract, "odd": true}));
        steps.push(s.step(json!({"do": "create_task", "contract": contract, "odd": true})));
    }
    both_happened(&run("odd-contract", s), &steps);
}

#[test]
fn a_claim_with_odd_values() {
    let mut s = Builder::default();
    let seed = s.step(
        json!({"do": "apply", "behind": 0, "reason": "seed", "changes": [
            knowledge_entity("requirement", "Retention", "human"),
        ]}),
    );
    let mut steps = Vec::new();
    for (authority, observation) in [("verified", "VERIFIED"), ("inference", "INFERRED")] {
        let mut data = claim(entity(seed, 0), json!(30), authority);
        data["observation"] = observation.into();
        for refs in odd() {
            let mut cited = data.clone();
            cited["evidence_refs"] = refs;
            steps.push(s.step(json!({"do": "record_claim", "data": cited, "odd": true})));
        }
        for changed in variants(&data) {
            steps.push(s.step(json!({"do": "record_claim", "data": changed, "odd": true})));
        }
    }
    // Whatever was stored, the project can still be read and measured.
    let after = [
        s.step(json!({"do": "invalidate"})),
        s.step(json!({"do": "status"})),
    ];
    let results = run("odd-claim", s);
    both_happened(&results, &steps);
    for step in after {
        assert!(results[step].get("ok").is_some(), "{}", results[step]);
    }
}

#[test]
fn a_change_of_knowledge_with_odd_values() {
    let mut data = knowledge_entity("code", "total", "verified");
    data["lifecycle"] = "ACTIVE".into();
    data["attributes"] = json!({"language": "python"});
    let mut s = Builder::default();
    let mut steps = Vec::new();
    for change in variants(&data) {
        steps.push(s.step(json!(
            {"do": "apply", "behind": 0, "reason": "odd", "changes": [change], "odd": true}
        )));
    }
    both_happened(&run("odd-change", s), &steps);
}

#[test]
fn a_checkpoint_with_odd_values() {
    let mut s = Builder::default();
    s.step(json!({"do": "approve_command", "command": crate::differential::UNIT}));
    let task = s.step(
        json!({"do": "create_task", "contract": contract(json!(["app.py"]), json!([]), json!([]))}),
    );
    s.step(json!({"do": "ready", "task": id(task)}));
    let agent = s.step(json!({"do": "join", "name": "Ada", "capabilities": ["code"]}));
    s.step(json!({"do": "claim", "task": id(task), "session": session(agent), "seconds": 3000}));
    let mut steps = Vec::new();
    for data in variants(&progress("finish")) {
        steps.push(s.step(json!({"do": "checkpoint", "task": id(task),
            "session": session(agent), "data": data, "odd": true})));
    }
    both_happened(&run("odd-checkpoint", s), &steps);
}

#[test]
fn a_verifier_descriptor_with_odd_values() {
    let data = json!({"id": "fuzz", "capabilities": ["falsification"], "cost": "medium",
        "evidence_class": "MEASURED", "level": 2, "command": ["x"], "description": "d"});
    let mut s = Builder::default();
    let mut steps = Vec::new();
    for descriptor in variants(&data) {
        steps.push(s.step(json!({"do": "register_verifier", "data": descriptor, "odd": true})));
    }
    s.step(json!({"do": "registry"}));
    both_happened(&run("odd-verifier", s), &steps);
}

/// A node of the handoff whose id is not text decides nothing, or makes the file invalid.
#[test]
fn a_handoff_with_odd_ids() {
    const FOLDER: &str = ".agentic/intelligence";
    let create = json!(
        {"do": "create_task", "contract": contract(json!(["app.py"]), json!([]), json!([]))}
    );
    let mut probe = Builder::default();
    probe.step(create.clone());
    let name = run("odd-handoff-id", probe)[0]["ok"]["id"].clone();
    let mut s = Builder::default();
    s.step(create);
    let file = |s: &mut Builder, name: &str, text: String| {
        s.step(json!({"do": "write", "path": format!("{FOLDER}/{name}"), "text": text}))
    };
    let blocked = json!({"ready": false, "blockers": [{"code": "gap", "id": "N1"}]});
    file(&mut s, "readiness.json", blocked.to_string());
    file(&mut s, "executable-constraints.jsonl", String::new());
    let mut asked = Vec::new();
    for id in odd().into_iter().chain([json!(["N1"]), json!("N1")]) {
        let context = json!({"root_id": name, "items": [{"node": {"id": id}}]});
        file(&mut s, "latest-context.json", context.to_string());
        asked.push(s.step(json!({"do": "intelligence", "task": name})));
    }
    let results = run("odd-handoff", s);
    let kind = |step: usize| results[step]["ok"]["reasons"][0]["type"].clone();
    let last = asked.len() - 1;
    assert_eq!(kind(asked[last]), "intelligence_blocker");
    assert_eq!(kind(asked[last - 1]), "intelligence_invalid");
}
