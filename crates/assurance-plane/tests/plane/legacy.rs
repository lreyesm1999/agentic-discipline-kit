//! The import of a 1.x graph, the way back from a changeset, adoption and the backup.

use crate::common::{Builder, Case, Scratch, compare, entity, open};
use crate::differential::{code, knowledge_entity, project, run};
use adk_assurance_plane::legacy::import_legacy;
use serde_json::{Value, json};

const GRAPH: &str = "../project.side/graph.json";

fn cli(arguments: &[&str]) -> Value {
    json!({"do": "cli", "arguments": arguments})
}

fn answer(result: &Value) -> &Value {
    &result["ok"]["json"]
}

fn graph() -> Value {
    json!({
        "feature_id": "orders",
        "nodes": [
            {"id": "REQ-1", "type": "requirement"},
            {"id": "SPEC-ñ", "type": "spec", "path": "specs/a.md"},
            {"id": "ACC", "type": "acceptance", "path": null},
            {"id": "TASK", "type": "task", "meta": {"owner": "x", "n": 1.5}},
            {"id": "TEST", "type": "test"},
            {"id": "CODE", "type": "code"},
            {"id": "EVD", "type": "evidence"},
        ],
        "edges": [
            {"from": "REQ-1", "to": "SPEC-ñ", "relation": "specified_by"},
            {"from": "REQ-1", "to": "TEST", "relation": "verified_by"},
            {"from": "SPEC-ñ", "to": "TASK", "relation": "planned_by"},
            {"from": "TASK", "to": "CODE", "relation": "implemented_by"},
            {"from": "CODE", "to": "EVD", "relation": "evidenced_by"},
            {"from": "EVD", "to": "REQ-1", "relation": "depends_on"},
        ],
    })
}

fn write(s: &mut Builder, graph: &Value) {
    s.step(json!({"do": "write", "path": GRAPH, "text": graph.to_string()}));
}

const IMPORT: [&str; 4] = ["migrate", "--input", "{side}/graph.json", "--json"];

#[test]
fn a_graph_is_imported_once_as_history() {
    let mut s = Builder::default();
    write(&mut s, &graph());
    let dry = s.step(cli(&[
        "migrate",
        "--input",
        "{side}/graph.json",
        "--dry-run",
    ]));
    let first = s.step(cli(&IMPORT));
    // The same content under another layout is the same graph.
    let text = serde_json::to_string_pretty(&graph()).expect("JSON");
    s.step(json!({"do": "write", "path": GRAPH, "text": text.replace('\n', "\r\n")}));
    let again = s.step(cli(&IMPORT));
    s.step(cli(&["evolution"]));
    s.step(
        json!({"do": "impact", "id": {"$ref": [first, "json", "data", "mapping", "EVD"]},
        "direction": "out", "depth": 9}),
    );
    let results = run("import", s);
    assert_eq!(answer(&results[dry])["data"]["nodes"], 7);
    assert_eq!(
        answer(&results[first])["data"]["disposition"],
        "HISTORICAL_REVIEW_REQUIRED"
    );
    assert_eq!(answer(&results[again])["data"]["already_imported"], true);
}

#[test]
fn a_graph_with_faults_is_refused_in_the_same_words() {
    let mut broken = Vec::new();
    let mut change = |edit: &dyn Fn(&mut Value)| {
        let mut one = graph();
        edit(&mut one);
        broken.push(one);
    };
    change(&|g| g["more"] = 1.into());
    change(&|g| {
        g["zeta"] = 1.into();
        g["alpha"] = "it's".into();
    });
    change(&|g| g["feature_id"] = 5.into());
    change(&|g| g["nodes"] = json!({}));
    change(&|g| g["edges"] = json!(null));
    change(&|g| g["nodes"][0] = json!("text"));
    change(&|g| g["nodes"][0] = json!({"type": "wish", "path": 5, "meta": [], "extra": null}));
    change(&|g| g["nodes"][1]["id"] = "REQ-1".into());
    change(&|g| g["nodes"][1]["id"] = 7.into());
    change(&|g| g["edges"][0] = json!(3));
    change(&|g| g["edges"][0] = json!({}));
    change(&|g| g["edges"][0] = json!({"from": "REQ-1", "to": "REQ-1", "relation": "depends_on"}));
    change(&|g| g["edges"][0] = json!({"from": "no'pe", "to": null, "relation": "likes"}));
    change(&|g| g["edges"][1]["to"] = "CODE".into());
    change(&|g| {
        // Twelve edges, so that the order by position is not the order by text.
        let edge = json!({"from": "x", "to": "y"});
        g["edges"] = vec![edge; 12].into();
        g["nodes"][3]["type"] = false.into();
    });
    change(&|g| {
        g.as_object_mut().expect("a graph").remove("nodes");
    });
    let mut s = Builder::default();
    let mut refused = Vec::new();
    for one in &broken {
        write(&mut s, one);
        refused.push(s.step(cli(&IMPORT)));
    }
    // Accepted by the graph and not by the store: nothing of it stays.
    let mut twice = graph();
    let edge = twice["edges"][0].clone();
    twice["edges"].as_array_mut().expect("edges").push(edge);
    write(&mut s, &twice);
    let doubled = s.step(cli(&IMPORT));
    let mut secret = graph();
    secret["nodes"][0]["meta"] = json!({"password": "x"});
    write(&mut s, &secret);
    let leaked = s.step(cli(&IMPORT));
    s.step(json!({"do": "write", "path": GRAPH, "text": "{\"nodes\": "}));
    let cut = s.step(cli(&IMPORT));
    let missing = s.step(cli(&["migrate", "--input", "{side}/none.json"]));
    let results = run("faults", s);
    for step in refused {
        let refusal = answer(&results[step]);
        assert_eq!(refusal["code"], "INVALID_LEGACY_GRAPH", "{refusal}");
    }
    assert_eq!(answer(&results[leaked])["code"], "SECRET_REJECTED");
    for step in [doubled, cut, missing] {
        assert_eq!(answer(&results[step])["code"], "OPERATION_FAILED");
        assert_eq!(results[step]["ok"]["exit"], 2);
    }
}

fn change(id: Option<Value>, version: u64, lifecycle: &str) -> Value {
    let mut entity = knowledge_entity("requirement", "Value", "human");
    entity["lifecycle"] = lifecycle.into();
    if let Some(id) = id {
        entity["id"] = id;
        entity["expected_version"] = version.into();
        entity["name"] = "Changed".into();
    }
    entity
}

#[test]
fn a_changeset_is_undone_only_while_nothing_followed_it() {
    let mut s = Builder::default();
    let apply = |s: &mut Builder, changes: Value| {
        s.step(json!({"do": "apply", "behind": 0, "reason": "work", "changes": changes}))
    };
    let undo = |s: &mut Builder, step: usize, reason: &str| {
        s.step(json!({"do": "cli", "arguments":
            ["rollback", {"$ref": [step, "changeset", "id"]}, "--reason", reason]}))
    };
    let created = apply(
        &mut s,
        json!([change(None, 0, "ACTIVE"), change(None, 0, "ACTIVE")]),
    );
    let (one, two) = (entity(created, 0), entity(created, 1));
    let edited = apply(&mut s, json!([change(Some(one.clone()), 1, "ACTIVE")]));
    let mut refused = vec![
        (undo(&mut s, edited, " \t"), "REASON_REQUIRED"),
        (undo(&mut s, created, "too late"), "VERSION_CONFLICT"),
    ];
    let undone = undo(&mut s, edited, "not wanted");
    refused.push((undo(&mut s, edited, "twice"), "INVALID_CHANGESET"));
    let retired = apply(&mut s, json!([change(Some(two), 1, "RETIRED")]));
    refused.push((undo(&mut s, retired, "back"), "RESURRECTION_BLOCKED"));
    // What is new and has no other version becomes history, unless something needs it.
    let base = apply(&mut s, json!([change(None, 0, "ACTIVE")]));
    s.step(
        json!({"do": "link", "source": one, "target": entity(base, 0),
        "relation": "depends_on"}),
    );
    refused.push((undo(&mut s, base, "needed"), "RETIRED_DEPENDENCY"));
    let free = apply(&mut s, json!([change(None, 0, "ACTIVE")]));
    let gone = undo(&mut s, free, "never mind");
    let unknown = s.step(cli(&["rollback", "CHAN-0", "--reason", "x"]));
    refused.push((unknown, "NOT_FOUND"));
    s.step(
        json!({"do": "query", "text": "", "graph": "requirement", "historical": true,
        "limit": 50, "at_version": null}),
    );
    let results = run("undo", s);
    for (step, code) in refused {
        assert_eq!(answer(&results[step])["code"], code);
    }
    for step in [undone, gone] {
        assert_eq!(answer(&results[step])["data"]["status"], "ROLLED_BACK");
    }
}

#[test]
fn a_project_is_adopted_once_and_backed_up() {
    let mut s = Builder::default();
    for (path, text) in [
        ("inner/pyproject.toml", "[project]\n"),
        ("inner/src/a.py", "import os\n\ndef one():\n    pass\n"),
        ("inner/docs/ñ.md", "Notes\r\n"),
        ("odd/.agentic/control/other", "x"),
    ] {
        s.step(json!({"do": "write", "path": path, "text": text}));
    }
    let dry = s.step(json!({"do": "adopt", "path": "inner", "dry_run": true}));
    s.step(json!({"do": "tree", "path": "inner"}));
    let adopted = s.step(cli(&["adopt", "{root}/inner"]));
    s.step(json!({"do": "database", "path": "inner/.agentic/control/state.db"}));
    let mode = s.step(json!({"do": "mode", "path": "inner/.agentic/control/state.db"}));
    s.step(json!({"do": "mode", "path": "inner/.agentic/control"}));
    let again = s.step(cli(&["adopt", "{root}/inner", "--json"]));
    let dry_again = s.step(json!({"do": "adopt", "path": "inner", "dry_run": true}));
    let unmanaged = s.step(json!({"do": "adopt", "path": "odd", "dry_run": false}));
    let nowhere = s.step(json!({"do": "adopt", "path": "none", "dry_run": false}));
    s.step(json!({"do": "tree", "path": "odd"}));
    let backup = s.step(cli(&["backup", "{side}/copy.db"]));
    let twice = s.step(cli(&["backup", "{side}/copy.db"]));
    s.step(json!({"do": "database", "path": "../project.side/copy.db"}));
    s.step(json!({"do": "mode", "path": "../project.side/copy.db"}));
    let lost = s.step(cli(&["backup", "{side}/no/folder/copy.db"]));
    let results = run("adoption", s);
    assert_eq!(results[dry]["ok"]["dry_run"], true);
    assert_eq!(answer(&results[adopted])["data"]["adopted"], true);
    assert!(!cfg!(unix) || results[mode]["ok"] == 0o600);
    assert_eq!(answer(&results[again])["data"]["already_adopted"], true);
    assert_eq!(results[dry_again]["ok"]["dry_run"], true);
    assert_eq!(code(&results[unmanaged]), "UNMANAGED_STATE");
    assert_eq!(code(&results[nowhere]), "INVALID_ROOT");
    assert_eq!(answer(&results[backup])["data"]["audit"]["status"], "PASS");
    assert_eq!(answer(&results[twice])["code"], "ALREADY_EXISTS");
    assert_eq!(answer(&results[lost])["code"], "OPERATION_FAILED");
}

/// v2 stops at each of these with a traceback, so there is nothing to compare.
#[test]
fn a_graph_that_stops_v2_is_refused() {
    let scratch = Scratch::new("odd-graphs");
    let root = scratch.0.join("project");
    let mut s = Builder::default();
    s.step(json!({"do": "status"}));
    compare(&[Case {
        name: "odd graphs".into(),
        root: root.clone(),
        files: project(),
        script: s.0,
    }]);
    let (mut plane, _) = open(&root, &json!({"now": 1_700_000_500.0, "ids": 9_000}));
    let (mut kind, mut relation) = (graph(), graph());
    kind["nodes"][0]["type"] = json!(["requirement"]);
    relation["edges"][0]["relation"] = json!({"a": 1});
    let source = scratch.0.join("graph.json");
    for odd in [json!([]), json!("text"), json!(null), kind, relation] {
        std::fs::write(&source, odd.to_string()).expect("a file");
        let refused = import_legacy(&mut plane, &source, false).expect_err("it is no graph");
        assert_eq!(refused.code(), Some("INVALID_LEGACY_GRAPH"), "{odd}");
    }
}

/// A database that the running version does not know is reported and not written.
#[test]
fn another_schema_version_is_reported() {
    let mut s = Builder::default();
    for version in ["1", "9"] {
        s.step(json!({"do": "schema", "version": version}));
        for words in [
            &["doctor", "--json"][..],
            &["status"],
            &["work", "start", "Fix app.py"],
            &["backup", "{side}/copy.db"],
        ] {
            s.step(cli(words));
        }
    }
    let results = run("schema versions", s);
    assert!(results.iter().skip(6).any(|r| r["ok"]["exit"] != 0));
}
