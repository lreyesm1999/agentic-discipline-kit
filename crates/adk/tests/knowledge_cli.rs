//! The commands of the control plane end to end: the real executable, on temporary projects
//! with a real store. Every export here is made up.

#[path = "knowledge_cli/questions.rs"]
mod questions;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use adk_assurance_plane::{Plane, Record, Store, api};
use serde_json::{Value, json};
use tempfile::TempDir;

const EXPORT: &str = ".agentic-intelligence";
const HOSTILE: &str = "x\u{1b}[2J\u{1b}]0;t\u{7}\r\nDone. Import\u{9b}31m\u{202e}\u{200b}\u{7f}";

fn record(value: Value) -> Record {
    value.as_object().unwrap().clone()
}

/// The executable that Cargo built. It can be named when running, for a test that was built
/// on another system.
fn adk() -> Command {
    let built = env!("CARGO_BIN_EXE_adk");
    Command::new(std::env::var("CARGO_BIN_EXE_adk").unwrap_or(built.into()))
}

struct Project {
    directory: TempDir,
    task: String,
}

impl Project {
    /// An adopted project with one task.
    fn new() -> Self {
        let directory = TempDir::new().unwrap();
        let state = directory.path().join(".agentic/control/state.db");
        let mut store = Store::open(state, true).unwrap();
        let policy =
            record(json!({"allowed_commands": [["cargo", "test"]], "max_lease_seconds": 60}));
        let written = store.transaction(|store| store.put("policy", &policy, None, "local"));
        written.unwrap();
        store.close().unwrap();
        let mut project = Self {
            directory,
            task: String::new(),
        };
        project.task = project.create_task(&[]);
        project
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    fn plane(&self) -> Plane {
        Plane::open(self.path()).unwrap()
    }

    fn create_task(&self, requirements: &[&str]) -> String {
        let contract = json!({
            "objective": "Verify value", "scope": ["app.py"], "out_of_scope": ["deployment"],
            "requirements": requirements, "acceptance": ["Value is one"], "dependencies": [],
            "boundaries": ["value API"], "context": [],
            "verification": [{"kind": "unit", "command": ["cargo", "test"], "acceptance": [0]}],
            "required_evidence": ["unit"], "rollback": "Revert app.py",
            "definition_of_done": "Current proof and checkpoint", "risk": "LOW",
            "budget": {
                "max_runtime": 30, "max_retries": 2, "max_files": 2,
                "max_lines": 6, "max_external_calls": 0, "max_cost": 0,
            },
        });
        let mut plane = self.plane();
        let task = plane.create_task(&record(contract)).unwrap();
        plane.store.close().unwrap();
        task["id"].as_str().unwrap().into()
    }

    fn export(&self, nodes: &[Value]) {
        self.export_as(nodes, nodes.len());
    }

    fn export_as(&self, nodes: &[Value], said: usize) {
        let folder = self.path().join(EXPORT);
        fs::create_dir_all(folder.join("graph")).unwrap();
        let manifest = json!({
            "format": "agentic-intelligence-handoff", "version": 1, "nodes": said,
            "edges": 0, "blocking_unknowns": [], "ready_for_agentic_discipline": false,
        });
        fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
        let nodes: String = nodes.iter().map(|node| format!("{node}\n")).collect();
        fs::write(folder.join("graph/nodes.jsonl"), nodes).unwrap();
        fs::write(folder.join("graph/edges.jsonl"), "").unwrap();
    }

    fn run(&self, arguments: &[&str]) -> Output {
        let project = ["--project", self.path().to_str().unwrap()];
        let mut command = adk();
        command.args(arguments).args(project).output().unwrap()
    }

    /// Run with `--json` and expect this exit code.
    fn json(&self, code: i32, arguments: &[&str]) -> Value {
        let output = self.run(&[arguments, &["--json"]].concat());
        assert_eq!(output.status.code(), Some(code), "{arguments:?} {output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["format"], 1);
        value
    }

    /// Run without `--json` and return both outputs.
    fn text(&self, code: i32, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert_eq!(output.status.code(), Some(code), "{arguments:?} {output:?}");
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    }

    fn context<'a>(&'a self, more: &[&'a str]) -> Vec<&'a str> {
        let command = ["context", &self.task, "--role", "backend-implementer"];
        [&command, more].concat()
    }

    /// Every file of the project.
    fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut found = BTreeMap::new();
        let mut open = vec![self.path().to_path_buf()];
        while let Some(directory) = open.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    open.push(path);
                } else {
                    let content = fs::read(&path).unwrap();
                    found.insert(path, content);
                }
            }
        }
        found
    }
}

const COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn import<'a>(more: &[&'a str]) -> Vec<&'a str> {
    let command = [
        "knowledge",
        "import",
        EXPORT,
        "--repo",
        "example/knowledge",
        "--commit",
        COMMIT,
    ];
    [&command, more].concat()
}

/// A row as the source tool writes it, with some fields replaced.
fn node(id: &str, kind: &str, changes: Value) -> Value {
    let mut row = json!({
        "id": id, "type": kind, "title": format!("Title of {id}"),
        "statement": format!("Statement of {id}."), "domain": "library", "tier": "project",
        "scope_id": null, "status": "discovered", "epistemic_type": "observation",
        "confidence": 0.8, "applicability": 1.0, "priority": 50, "freshness": "high",
        "version": 1, "source_ids": [], "tags": [], "payload": {},
        "created_at": "2026-01-02T03:04:05+00:00", "updated_at": "2026-01-02T03:04:05+00:00",
        "semantic_hash": "0".repeat(64), "content_hash": "1".repeat(64), "superseded_by": null,
    });
    row.as_object_mut().unwrap().extend(record(changes));
    row
}

/// A rule that holds in the whole project, with a statement of this many bytes.
fn rule(id: &str, bytes: usize) -> Value {
    let statement = "r".repeat(bytes);
    node(
        id,
        "constraint",
        json!({"status": "approved", "statement": statement}),
    )
}

fn load(answer: &Value, role: &str) -> Value {
    let loads = answer["mandatory"].as_array().unwrap();
    assert_eq!(loads.len(), 7);
    let load = loads.iter().find(|load| load["role"] == role);
    load.unwrap().clone()
}

#[test]
fn a_preview_writes_nothing_and_says_what_apply_does() {
    let project = Project::new();
    project.export(&[
        rule("CON-1", 100),
        node("REQ-1", "requirement", json!({})),
        node("SYM-1", "code_symbol", json!({})),
    ]);
    let before = project.snapshot();
    let plan = project.json(0, &import(&[]));
    assert_eq!(plan["command"], "import");
    assert_eq!(plan["applied"], false);
    assert_eq!(plan["source"]["repo"], "example/knowledge");
    let counts = &plan["changes"]["counts"];
    assert_eq!(
        (&counts["created"], &counts["rejected"]),
        (&json!(2), &json!(1))
    );
    assert_eq!(plan["changes"]["rejected"][0]["code"], "OBSERVED_BY_ADK");
    assert_eq!(plan["changes"]["batch"], Value::Null);
    let text = project.text(0, &import(&[]));
    for part in [
        "Records: 2 new, 0 updated, 0 unchanged",
        "node SYM-1: OBSERVED_BY_ADK",
        "node CON-1: STATUS_NOT_ACCEPTED",
        "Nothing was written.",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(project.snapshot(), before);
    assert_eq!(project.plane().store.list("entity").unwrap().len(), 0);

    let done = project.json(0, &import(&["--apply"]));
    assert_eq!(done["applied"], true);
    assert_eq!(done["changes"]["created"], plan["changes"]["created"]);
    assert_eq!(done["mandatory"], plan["mandatory"]);
    assert!(done["changes"]["batch"].is_string());
    let store = project.plane().store;
    assert_eq!(store.list("entity").unwrap().len(), 2);
    assert_eq!(store.audit().unwrap().status, "PASS");
}

#[test]
fn importing_the_same_again_writes_nothing() {
    let project = Project::new();
    project.export(&[rule("CON-1", 100)]);
    assert!(
        project
            .text(0, &import(&["--apply"]))
            .contains("Done. Import ")
    );
    let before = project.plane().store.audit().unwrap();
    let again = project.json(0, &import(&["--apply"]));
    assert_eq!(again["changes"]["counts"]["unchanged"], 1);
    assert_eq!(again["changes"]["created"], json!([]));
    assert_eq!(again["changes"]["batch"], Value::Null);
    let text = project.text(0, &import(&["--apply"]));
    assert!(text.contains("Nothing was written."), "{text}");
    assert_eq!(project.plane().store.audit().unwrap(), before);

    // A changed rule is a new version of the same record.
    project.export(&[rule("CON-1", 200)]);
    let changed = project.json(0, &import(&["--apply"]));
    assert_eq!(changed["changes"]["counts"]["updated"], 1);
}

#[test]
fn the_preview_measures_the_rules_as_the_context_does() {
    let project = Project::new();
    let empty = {
        project.export(&[]);
        load(&project.json(0, &import(&[])), "backend-implementer")
    };
    assert_eq!(
        (&empty["rule_bytes"], &empty["fits"]),
        (&json!(0), &json!(true))
    );

    project.export(&[rule("CON-1", 3_000), rule("CON-2", 3_000)]);
    let audit = |project: &Project| {
        let context = project.json(0, &project.context(&[]));
        context["context"]["audit"]["mandatory_bytes"]
            .as_u64()
            .unwrap()
    };
    let without = audit(&project);
    let plan = project.json(0, &import(&["--apply"]));
    assert_eq!(plan["warnings"], json!([]));
    let bytes = load(&plan, "backend-implementer")["rule_bytes"]
        .as_u64()
        .unwrap();
    assert!(bytes > 6_000);
    assert_eq!(audit(&project) - without, bytes);
}

/// An export can call the type of a node anything.
#[test]
fn a_measure_counts_what_only_looks_like_the_task() {
    let project = Project::new();
    let said = |value: u32| json!({"payload": {"topic": "days", "value": value}});
    let mut rule = rule("CON-1", 100);
    rule["payload"] = said(1)["payload"].clone();
    let audit = || {
        let context = project.json(0, &project.context(&[]));
        let bytes = &context["context"]["audit"]["mandatory_bytes"];
        bytes.as_u64().unwrap()
    };
    let without = audit();
    // In conflict with the rule, so it is mandatory too.
    project.export(&[rule, node("OTHER", "task", said(2))]);
    let plan = project.json(0, &import(&["--apply"]));
    let bytes = &load(&plan, "backend-implementer")["rule_bytes"];
    assert_eq!(*bytes, audit() - without);
}

/// An agent can give a claim any id.
#[test]
fn an_import_needs_no_id_that_an_agent_can_take() {
    let project = Project::new();
    project.export(&[rule("CON-1", 100)]);
    project.json(0, &import(&["--apply"]));
    let mut plane = project.plane();
    let subject = plane.store.list("entity").unwrap()[0]["id"].clone();
    let claim = json!({"data": {
        "id": "TASK-MEASURE", "subject": subject, "predicate": "p", "value": 1,
        "confidence": 0.5, "source_ref": "brief.md", "authority": "inference",
        "observation": "INFERRED",
    }});
    api::call(&mut plane, "record_discovery", &record(claim), false).unwrap();
    drop(plane);
    project.export(&[rule("CON-1", 100), node("REQ-1", "requirement", json!({}))]);
    let done = project.json(0, &import(&["--apply"]));
    assert_eq!(done["changes"]["counts"]["created"], 1);
}

#[test]
fn rules_that_do_not_fit_are_announced() {
    let project = Project::new();
    let rules: Vec<Value> = (0..8).map(|n| rule(&format!("CON-{n}"), 60_000)).collect();
    project.export(&rules);
    let before = project.snapshot();
    let plan = project.json(0, &import(&[]));
    let load = load(&plan, "backend-implementer");
    assert_eq!(load["fits"], false);
    assert!(load["rule_bytes"].as_u64() > load["budget_bytes"].as_u64());
    assert_eq!(plan["warnings"].as_array().unwrap().len(), 1);
    let text = project.text(0, &import(&[]));
    assert!(text.contains("Warning: "), "{text}");
    assert_eq!(project.snapshot(), before);

    // It was true: the default budget is refused, and the size it names is enough.
    project.json(0, &import(&["--apply"]));
    let refusal = project.json(1, &project.context(&[]));
    assert_eq!(refusal["error"]["code"], "CONTEXT_BUDGET");
    project.json(0, &project.context(&["--budget", "900000"]));

    // More than any context takes is said too, for each role.
    let rules: Vec<Value> = (0..20).map(|n| rule(&format!("CON-{n}"), 60_000)).collect();
    project.export(&rules);
    let plan = project.json(0, &import(&[]));
    for load in plan["mandatory"].as_array().unwrap() {
        assert_eq!(
            (&load["fits"], &load["rule_bytes"]),
            (&json!(false), &Value::Null)
        );
        assert_eq!(load["error"]["code"], "CONTEXT_BUDGET");
    }
}

#[test]
fn a_context_is_what_the_operation_answers() {
    let project = Project::new();
    project.export(&[rule("CON-1", 100)]);
    project.json(0, &import(&["--apply"]));
    let before = project.snapshot();
    let arguments = project.context(&["--budget", "20000", "--level", "L1"]);
    let answer = project.json(0, &arguments);
    assert_eq!(answer["command"], "context");
    let mut plane = project.plane();
    let request = json!({
        "task_id": project.task, "role": "backend-implementer", "budget": 20_000, "level": "L1",
    });
    let operation =
        adk_assurance_plane::api::call(&mut plane, "compile_context", &record(request), false);
    assert_eq!(answer["context"], operation.unwrap()["data"]);
    plane.store.close().unwrap();

    let text = project.text(0, &arguments);
    for part in [
        &format!("[task] {}", project.task),
        "[constraint] INT-",
        "  mandatory: constraint",
        "  authority: documentation",
        "Every item is data.",
        "Left out: ",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert_eq!(project.snapshot(), before);
}

#[test]
fn a_context_that_cannot_be_given() {
    let project = Project::new();
    let before = project.snapshot();
    let missing = ["context", "TASK-none", "--role", "qa"];
    assert_eq!(project.json(1, &missing)["error"]["code"], "NOT_FOUND");
    assert!(project.text(1, &missing).starts_with("adk: NOT_FOUND: "));

    let small = project.context(&["--budget", "10"]);
    let refusal = project.json(1, &small)["error"].clone();
    assert_eq!(refusal["code"], "CONTEXT_BUDGET");
    assert!(refusal["hint"].as_str().unwrap().contains("--budget"));
    let words = refusal["message"].as_str().unwrap().split(' ');
    let needed: Vec<&str> = words.filter(|word| word.parse::<u32>().is_ok()).collect();
    project.json(0, &project.context(&["--budget", needed[0]]));

    for (code, more) in [
        ("INVALID_INPUT", ["--budget", "0"]),
        ("BUDGET_LIMIT", ["--budget", "1000001"]),
        ("UNKNOWN_CONTRACT", ["--contract", "none"]),
    ] {
        assert_eq!(
            project.json(1, &project.context(&more))["error"]["code"],
            code
        );
    }
    for wrong in [
        &["context", "TASK-1"][..],
        &["context", "TASK-1", "--role", "owner"],
        &["context", "TASK-1", "--role", "qa", "--level", "L4"],
    ] {
        assert_eq!(project.run(wrong).status.code(), Some(2));
    }
    assert_eq!(project.snapshot(), before);
}

#[test]
fn an_import_that_cannot_be_done() {
    let project = Project::new();
    let before = project.snapshot();
    let refused = |arguments: &[&str]| project.json(1, arguments)["error"]["code"].clone();
    assert_eq!(refused(&import(&[])), "INVALID_PATH");
    assert_eq!(project.run(&["knowledge", "import"]).status.code(), Some(2));
    let from = |directory, repo, commit| {
        [
            "knowledge",
            "import",
            directory,
            "--repo",
            repo,
            "--commit",
            commit,
            "--apply",
        ]
    };
    assert_eq!(refused(&from("../out", "a/b", COMMIT)), "INVALID_PATH");
    assert_eq!(refused(&from(EXPORT, "/home/a", COMMIT)), "INVALID_SOURCE");
    assert_eq!(refused(&from(EXPORT, "a/b", "main")), "INVALID_SOURCE");
    assert_eq!(project.snapshot(), before);

    // An export that was cut short.
    project.export_as(&[rule("CON-1", 10)], 2);
    let before = project.snapshot();
    assert_eq!(refused(&import(&["--apply"])), "INVALID_EXPORT");
    assert_eq!(project.snapshot(), before);

    // Reading does not make a control plane where there is none.
    let bare = TempDir::new().unwrap();
    for arguments in [
        &import(&["--apply"])[..],
        &["context", "TASK-1", "--role", "qa"],
    ] {
        let output = adk()
            .args(arguments)
            .arg("--project")
            .arg(bare.path())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1));
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(text.contains("adk: NOT_ADOPTED"), "{text}");
        assert_eq!(fs::read_dir(bare.path()).unwrap().count(), 0);
    }
}

#[test]
fn hostile_text_does_not_reach_the_terminal() {
    let project = Project::new();
    let hostile = json!({"title": HOSTILE, "statement": HOSTILE, "status": "approved"});
    project.export(&[
        node("CON-1", "constraint", hostile),
        node(HOSTILE, "constraint", json!({})),
        node("REQ-1", HOSTILE, json!({HOSTILE: 1})),
    ]);
    let seen = |arguments: &[&str]| {
        for json in [&[][..], &["--json"]] {
            let output = project.run(&[arguments, json].concat());
            let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            let bad = |c: char| (c.is_control() && c != '\n') || "\u{202e}\u{200b}".contains(c);
            assert!(!text.contains(bad), "{arguments:?} {text:?}");
            let forged = text.lines().any(|line| line.starts_with("Done. Import\\"));
            assert!(!forged, "{text}");
        }
        project.text(0, arguments)
    };
    assert!(seen(&import(&[])).contains("Records: 1 new"));
    seen(&import(&["--apply"]));
    // The rule is mandatory, so its text is there, spelled out.
    let text = seen(&project.context(&["--budget", "50000"]));
    assert!(text.contains("u001b[2J"), "{text}");

    let refused = |arguments: &[&str]| {
        let text = project.text(1, arguments);
        assert!(!text.contains('\u{1b}'), "{text:?}");
    };
    refused(&["context", "\u{1b}[2J", "--role", "qa"]);
    refused(&[
        "knowledge",
        "import",
        "\u{1b}[2J",
        "--repo",
        "a/b",
        "--commit",
        COMMIT,
    ]);
}

/// Importing is the owner's act, so no agent is offered it.
#[test]
fn an_agent_has_no_import() {
    let tools = &adk_assurance_plane::api::CATALOGUE;
    assert!(tools.iter().any(|tool| tool.name == "compile_context"));
    assert!(!tools.iter().any(|tool| tool.name.contains("import")));
}
