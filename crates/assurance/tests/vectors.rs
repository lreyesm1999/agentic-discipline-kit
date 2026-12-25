//! Replays the language-neutral v2 vectors in `tests/vectors/` (format `adk-vectors/1`)
//! against the Rust core. The JSON files are the oracle and are read, never edited.
//!
//! Most kinds map one-to-one onto a pure function. Two need a model of the world v2
//! measures: `path_policy` change cases and `evidence_binding` lifecycle cases. The model
//! here stands in for the filesystem, the verifier run and the store; the verdicts still
//! come from the ported predicates (`check_changes`, `completion_proof`, `resolve`,
//! `complete`).

use adk_assurance::ControlError;
use adk_assurance::authority::{
    Authority, DOCUMENTED_AUTHORITY, Disposition, StoredClaim, apply_claim, decide_claim,
    may_override,
};
use adk_assurance::evidence::{
    Artifact, BindingParts, Checkpoint, CompletionInputs, Evidence, Obligation, ProofInputs,
    binding, complete, completion_proof, fresh, outstanding, resolve,
};
use adk_assurance::json::{digest, encode, sha256_hex};
use adk_assurance::ledger::{ArtifactCheck, Run, next_record, verify_records};
use adk_assurance::paths::{
    Change, DEFAULT_PROTECTED_PATHS, check_changes, is_protected, relative_path,
};
use adk_assurance::readiness::{ReadinessFacts, ReadinessStatus, Requirement, readiness};
use adk_assurance::transitions::{DOCUMENTED_WORKFLOW, TaskState, dispose, ready};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const FORMAT: &str = "adk-vectors/1";
const KINDS: [&str; 6] = [
    "documented_order",
    "claim_sequence",
    "path_policy",
    "evidence_binding",
    "ledger",
    "task_transitions",
];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn json_files(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("vector folder is readable") {
        let path = entry.expect("vector entry").path();
        if path.is_dir() {
            json_files(&path, found);
        } else if path.extension().is_some_and(|e| e == "json") {
            found.push(path);
        }
    }
}

fn suites() -> Vec<Value> {
    let root = repository().join("tests").join("vectors");
    let mut paths = Vec::new();
    json_files(&root, &mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "no vectors under {}", root.display());
    paths
        .iter()
        .map(|p| serde_json::from_slice(&fs::read(p).expect("vector file")).expect("vector JSON"))
        .collect()
}

fn suite_of(kind: &str) -> Vec<Value> {
    suites().into_iter().filter(|s| s["kind"] == kind).collect()
}

fn refusal(error: &ControlError) -> Value {
    json!({ "error": error.code })
}

/// Runs every case of one kind and fails with the full list of mismatches.
/// The closure receives the whole case, so that (as in the Python runner) it can see
/// which optional verdicts the case asks for; it must read only `input` otherwise.
fn replay(kind: &str, mut interpret: impl FnMut(&Value, &Value) -> Value) -> usize {
    let mut failures = Vec::new();
    let mut count = 0;
    for suite in suite_of(kind) {
        for case in suite["cases"].as_array().expect("cases") {
            count += 1;
            let observed = interpret(&suite, case);
            if observed != case["expected"] {
                failures.push(format!(
                    "{}::{}\n  expected {}\n  observed {}",
                    suite["suite"].as_str().unwrap_or("?"),
                    case["id"].as_str().unwrap_or("?"),
                    case["expected"],
                    observed
                ));
            }
        }
    }
    assert!(count > 0, "no {kind} vectors");
    assert!(
        failures.is_empty(),
        "{} of {count} {kind} vectors differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    count
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("array")
        .iter()
        .map(|v| v.as_str().expect("string").to_string())
        .collect()
}

fn unit() -> Vec<String> {
    vec!["python".into(), "-B".into(), "test_app.py".into()]
}

// --- corpus shape -------------------------------------------------------------------

#[test]
fn every_vector_file_is_well_formed() {
    let all = suites();
    let kinds: BTreeSet<&str> = all
        .iter()
        .map(|s| s["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(kinds, KINDS.into_iter().collect());
    for suite in &all {
        assert_eq!(suite["format"], FORMAT);
        for key in ["suite", "source", "description"] {
            assert!(
                suite[key].as_str().is_some_and(|s| !s.is_empty()),
                "{key} in {}",
                suite["suite"]
            );
        }
        let cases = suite["cases"].as_array().expect("cases");
        let ids: BTreeSet<&str> = cases
            .iter()
            .map(|c| c["id"].as_str().expect("id"))
            .collect();
        assert!(
            !cases.is_empty() && ids.len() == cases.len(),
            "{}",
            suite["suite"]
        );
        for case in cases {
            let keys: BTreeSet<&str> = case
                .as_object()
                .expect("case")
                .keys()
                .map(String::as_str)
                .collect();
            assert_eq!(keys, ["expected", "id", "input"].into_iter().collect());
        }
    }
}

// --- authority: documented order -----------------------------------------------------

fn documented_list(heading: &str) -> Vec<String> {
    let text = fs::read_to_string(repository().join("AGENTS.md")).expect("AGENTS.md");
    let text = text.replace("\r\n", "\n");
    let section = text.split_once(&format!("{heading}\n")).expect("heading").1;
    let section = section.split("\n## ").next().unwrap_or("");
    let numbered: Vec<String> = section
        .lines()
        .filter_map(|line| {
            let (number, rest) = line.split_once(". ")?;
            let numeric = !number.is_empty() && number.chars().all(|c| c.is_ascii_digit());
            numeric.then(|| rest.trim().to_string())
        })
        .filter(|item| !item.is_empty())
        .collect();
    if !numbered.is_empty() {
        return numbered;
    }
    let block = section.split_once("```text\n").expect("text block").1;
    let block = block.split("```").next().unwrap_or("");
    block
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().trim_start_matches('→').trim().to_string())
        .collect()
}

#[test]
fn documented_order_matches_agents_md_and_the_port() {
    let suites = suite_of("documented_order");
    assert_eq!(suites.len(), 1);
    let sections = &suites[0]["sections"];
    for (name, constant) in [
        ("authority", DOCUMENTED_AUTHORITY.to_vec()),
        ("workflow", DOCUMENTED_WORKFLOW.to_vec()),
    ] {
        let items = strings(&sections[name]["items"]);
        assert_eq!(
            documented_list(sections[name]["heading"].as_str().expect("heading")),
            items
        );
        assert_eq!(items, constant);
    }
}

#[test]
fn documented_order_vectors() {
    replay("documented_order", |_, case| {
        let input = &case["input"];
        assert_eq!(input["section"], "authority");
        let verdict = may_override(
            input["challenger"].as_str().expect("challenger"),
            input["incumbent"].as_str().expect("incumbent"),
        )
        .expect("documented levels");
        json!({ "may_override": verdict })
    });
}

// --- authority: claim disposition ----------------------------------------------------

#[test]
fn claim_ranks_match_the_vectors() {
    for suite in suite_of("claim_sequence") {
        let ranks: Map<String, Value> = Authority::ALL
            .iter()
            .map(|a| (a.as_str().to_string(), json!(a.rank())))
            .collect();
        assert_eq!(suite["authority_ranks"], Value::Object(ranks));
    }
}

#[test]
fn claim_sequence_vectors() {
    let no_evidence = |_: &Map<String, Value>| -> Result<(), ControlError> {
        panic!("vectors carry no evidence references")
    };
    replay("claim_sequence", |_, case| {
        let input = &case["input"];
        let subject = json!("ENT-subject");
        let lifecycle = input["subject_lifecycle"].as_str().expect("lifecycle");
        let mut stored: Vec<StoredClaim> = Vec::new();
        let mut created = Vec::new();
        let mut steps = Vec::new();
        for (index, claim) in input["claims"]
            .as_array()
            .expect("claims")
            .iter()
            .enumerate()
        {
            let mut data = Map::new();
            data.insert("subject".into(), subject.clone());
            data.insert("predicate".into(), json!("retention_days"));
            data.insert("value".into(), claim["value"].clone());
            data.insert("source_ref".into(), json!("brief.md"));
            data.insert("authority".into(), claim["authority"].clone());
            data.insert("confidence".into(), json!(1));
            data.insert("observation".into(), claim["observation"].clone());
            if let Some(id) = claim.get("id") {
                data.insert("id".into(), id.clone());
            }
            if let Some(omit) = claim.get("omit") {
                for key in strings(omit) {
                    data.remove(&key);
                }
            }
            match decide_claim(&data, Some(lifecycle), &stored, &no_evidence) {
                Ok(decision) => {
                    let id = format!("CLM-{index:04}");
                    steps.push(json!({ "disposition": decision.disposition.as_str() }));
                    apply_claim(&mut stored, id.clone(), &data, &decision);
                    created.push(id);
                }
                Err(error) => steps.push(refusal(&error)),
            }
        }
        let disposition = |id: &String| {
            stored
                .iter()
                .find(|c| &c.id == id)
                .map(|c| c.disposition.as_str())
                .expect("stored")
        };
        let mut observed = json!({
            "steps": steps,
            "final": created.iter().map(disposition).collect::<Vec<_>>(),
        });
        // Like the Python runner: readiness is measured only where the case asks for it.
        if case["expected"].get("readiness").is_some() {
            let facts = ReadinessFacts {
                requirements: vec![Requirement {
                    id: "ENT-subject".into(),
                    lifecycle: lifecycle.into(),
                    stale: false,
                }],
                verifier_commands: vec![unit()],
                allowed_commands: vec![unit()],
                conflicting_claims: stored
                    .iter()
                    .filter(|c| c.disposition == Disposition::Conflicting)
                    .map(|c| c.id.clone())
                    .collect(),
                ..ReadinessFacts::default()
            };
            observed["readiness"] = json!(readiness(&facts).status.as_str());
        }
        observed
    });
}

// --- authority: path policy ----------------------------------------------------------

fn line_count(text: &str) -> u64 {
    // `len(bytes.splitlines())`
    text.split_inclusive('\n').count() as u64
}

#[test]
fn default_protected_paths_match_the_vectors() {
    for suite in suite_of("path_policy") {
        assert_eq!(
            strings(&suite["default_protected_paths"]),
            DEFAULT_PROTECTED_PATHS.to_vec()
        );
    }
}

#[test]
fn path_policy_vectors() {
    let protected: Vec<String> = DEFAULT_PROTECTED_PATHS
        .iter()
        .map(|p| p.to_string())
        .collect();
    replay("path_policy", |_, case| {
        let input = &case["input"];
        if let Some(path) = input.get("relative_path") {
            return match relative_path(path.as_str().expect("path")) {
                Ok(normal) => json!({ "path": normal }),
                Err(error) => refusal(&error),
            };
        }
        // The task's `initial_files` is empty, so every file now present counts as
        // changed: the two fixture files and the one the case writes.
        let written = input["changed_path"].as_str().expect("changed_path");
        let mut files = BTreeMap::from([
            ("app.py", "value = 1\n"),
            ("test_app.py", "import app\nassert app.value == 1\n"),
        ]);
        files.insert(written, "changed\n");
        let changed: Vec<Change> = files
            .iter()
            .map(|(path, text)| Change {
                path: path.to_string(),
                initial_lines: 0,
                current_lines: line_count(text),
            })
            .collect();
        match check_changes(&changed, &[".".into()], &protected, 100, 10_000) {
            Ok(()) => json!({ "verdict": "ALLOWED" }),
            Err(error) => refusal(&error),
        }
    });
}

// --- freshness: evidence binding -----------------------------------------------------

fn predicate(given: &Value) -> Value {
    let recorded = given["recorded_artifact"]
        .as_str()
        .expect("recorded artifact");
    let stated = given["artifact_hash"].as_str().expect("artifact hash");
    let artifact_hash = if stated == "sha256(recorded_artifact)" {
        sha256_hex(recorded.as_bytes())
    } else {
        stated.to_string()
    };
    let evidence = Evidence {
        artifact_hash,
        binding: given["recorded_binding"].clone(),
        ..evidence_row()
    };
    let artifact = match given["current_artifact"].as_str() {
        Some(text) => Artifact::Present(text.as_bytes().to_vec()),
        None => Artifact::Missing,
    };
    json!({ "fresh": fresh(&evidence, &given["current_binding"], &artifact) })
}

fn evidence_row() -> Evidence {
    Evidence {
        id: "EVD-vector".into(),
        verifier: digest(&verifier_spec()),
        result: "PASS".into(),
        stale: false,
        run_consistent: Some(true),
        binding: Value::Null,
        artifact_hash: String::new(),
        exit_code: json!(0),
        finished_at: json!(2.0),
        acceptance: vec![0],
        obligation_ids: vec![],
        obligation_bindings: None,
        evidence_class: Some("DETERMINISTIC".into()),
    }
}

fn verifier_spec() -> Value {
    json!({ "kind": "unit", "command": unit(), "acceptance": [0] })
}

/// The adopted project of the lifecycle cases, reduced to what binding and change
/// checks read.
struct Project {
    files: BTreeMap<String, String>,
    acceptance: Vec<String>,
}

impl Project {
    fn binding(&self) -> Value {
        let protected: Vec<String> = DEFAULT_PROTECTED_PATHS
            .iter()
            .map(|p| p.to_string())
            .collect();
        let fingerprints: Map<String, Value> = self
            .files
            .iter()
            .map(|(path, text)| (path.clone(), json!(sha256_hex(text.as_bytes()))))
            .collect();
        binding(&BindingParts {
            // The verifier declares no `inputs`, so v2 fingerprints "." (finding 5).
            files: fingerprints.clone(),
            protected_files: fingerprints
                .into_iter()
                .filter(|(path, _)| is_protected(path, &protected))
                .collect(),
            verification: json!([verifier_spec()]),
            acceptance: json!(self.acceptance),
            policy: json!({ "allowed_commands": [unit()], "protected_paths": protected }),
            ..BindingParts::default()
        })
    }
}

fn lifecycle(given: &Value) -> Value {
    let passes = given["verifier_passes"].as_bool().expect("verifier_passes");
    let mut project = Project {
        files: BTreeMap::from([
            ("app.py".into(), "value = 1\n".into()),
            (
                "test_app.py".into(),
                "import app\nassert app.value == 1\n".into(),
            ),
        ]),
        acceptance: vec!["Value is one".into()],
    };
    let claimed = project.files.clone();
    // verify: one run of the unit verifier, recorded with the binding taken before it.
    let result = if passes { "PASS" } else { "FAIL" };
    let exit_code = i64::from(!passes);
    let mut artifact = Artifact::Present(
        encode(&json!({
            "tool": "python", "command": unit(), "exit_code": exit_code, "result": result,
            "started_at": 1.0, "finished_at": 2.0, "stdout": "", "stderr": "", "error": "",
        }))
        .into_bytes(),
    );
    let Artifact::Present(bytes) = &artifact else {
        unreachable!()
    };
    let mut row = Evidence {
        result: result.into(),
        exit_code: json!(exit_code),
        binding: project.binding(),
        artifact_hash: sha256_hex(bytes),
        ..evidence_row()
    };
    let verification = result;
    let mut state = if passes {
        TaskState::Verifying
    } else {
        TaskState::Failed
    };

    for mutation in given["mutations"].as_array().expect("mutations") {
        if let Some(path) = mutation.get("write") {
            project.files.insert(
                path.as_str().expect("path").into(),
                mutation["text"].as_str().expect("text").into(),
            );
        } else if mutation.get("tamper_artifact").is_some() {
            if let Artifact::Present(bytes) = &mut artifact {
                bytes.push(b' ');
            }
        } else if mutation.get("delete_artifact").is_some() {
            artifact = Artifact::Missing;
        } else if mutation.get("mark_stale").is_some() {
            row.stale = true;
        } else if let Some(result) = mutation.get("set_result") {
            row.result = result.as_str().expect("result").into();
        } else if let Some(acceptance) = mutation.get("set_task_acceptance") {
            project.acceptance = strings(acceptance);
        } else if let Some(name) = mutation.get("set_task_state") {
            state = TaskState::parse(name.as_str().expect("state")).expect("known state");
        } else {
            panic!("unknown mutation {mutation}");
        }
    }

    let current = project.binding();
    let changed: Vec<Change> = claimed
        .keys()
        .chain(project.files.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|path| claimed.get(*path) != project.files.get(*path))
        .map(|path| Change {
            path: path.clone(),
            initial_lines: claimed.get(path).map_or(0, |t| line_count(t)),
            current_lines: project.files.get(path).map_or(0, |t| line_count(t)),
        })
        .collect();
    let protected: Vec<String> = DEFAULT_PROTECTED_PATHS
        .iter()
        .map(|p| p.to_string())
        .collect();
    let scope = vec!["app.py".to_string(), "test_app.py".to_string()];
    let changes = check_changes(&changed, &scope, &protected, 2, 100);
    let verifiers = vec![digest(&verifier_spec())];
    let rows = vec![row];
    let artifacts = |_: &str| artifact.clone();
    let proof_inputs = || ProofInputs {
        readiness_blocked: false,
        binding: Ok(current.clone()),
        verifiers: &verifiers,
        evidence: &rows,
        artifacts: &artifacts,
        changes: changes.clone(),
    };
    let proof = match completion_proof(&proof_inputs()) {
        Ok(_) => json!("ACCEPTED"),
        Err(error) => refusal(&error),
    };

    // The contract obligation the assurance compiler derives for criterion 0.
    let obligation = Obligation {
        id: "OBL-0".into(),
        status: "UNRESOLVED".into(),
        derivation: "CONTRACT".into(),
        acceptance_ids: vec![0],
        required_verifiers: verifiers.clone(),
        deterministic_available: true,
        human_required: false,
        route: None,
        mandatory: true,
        enforced: true,
    };
    let resolution = resolve(&obligation, &rows, &current, &current, &artifacts);
    let debt = outstanding(&[(obligation, resolution)]);
    let payload = json!({ "timestamp": 1.5, "next_action": "Verify then finish" });
    let checkpoints = [Checkpoint {
        content_hash: digest(&payload),
        payload,
    }];
    let completion = match complete(&CompletionInputs {
        state,
        proof: proof_inputs(),
        outstanding: &debt,
        checkpoints: &checkpoints,
        integration_current: None,
    }) {
        Ok(_) => json!({ "state": "COMPLETED" }),
        Err(error) => refusal(&error),
    };
    json!({ "verification": verification, "completion_proof": proof, "completion": completion })
}

#[test]
fn evidence_binding_vectors() {
    replay("evidence_binding", |_, case| {
        let input = &case["input"];
        if let Some(given) = input.get("predicate") {
            predicate(given)
        } else {
            lifecycle(&input["lifecycle"])
        }
    });
}

// --- freshness: ledger ---------------------------------------------------------------

#[test]
fn ledger_vectors() {
    replay("ledger", |_, case| {
        let input = &case["input"];
        let mut records: Vec<Map<String, Value>> = Vec::new();
        let mut artifacts: Vec<Option<String>> = Vec::new();
        let mut statuses = Vec::new();
        for (offset, given) in input["records"]
            .as_array()
            .expect("records")
            .iter()
            .enumerate()
        {
            let text = given["artifact"].as_str().expect("artifact").to_string();
            let path = format!("<artifact {}>", offset + 1);
            let hash = sha256_hex(text.as_bytes());
            let record = next_record(
                &records,
                &Run {
                    timestamp_utc: "2026-12-05T00:00:00.000000+00:00",
                    tool: given["tool"].as_str().expect("tool"),
                    command: given["command"].as_str().expect("command"),
                    exit_code: given["exit_code"].as_i64().expect("exit code"),
                    artifact: &path,
                    artifact_sha256: &hash,
                },
            )
            .expect("append to a valid chain");
            statuses.push(record["status"].clone());
            records.push(record);
            artifacts.push(Some(text));
        }
        for mutation in input["mutations"].as_array().expect("mutations") {
            let index = |key: &str| mutation[key].as_u64().expect("index") as usize - 1;
            if mutation.get("rewrite_artifact").is_some() {
                artifacts[index("rewrite_artifact")] =
                    Some(mutation["text"].as_str().expect("text").into());
            } else if mutation.get("delete_artifact").is_some() {
                artifacts[index("delete_artifact")] = None;
            } else if mutation.get("edit_record").is_some() {
                let field = mutation["field"].as_str().expect("field").to_string();
                records[index("edit_record")].insert(field, mutation["value"].clone());
            } else if mutation.get("remove_field").is_some() {
                let field = mutation["field"].as_str().expect("field");
                records[index("remove_field")].remove(field);
            } else if mutation.get("drop_record").is_some() {
                records.remove(index("drop_record"));
            } else if let Some(pair) = mutation.get("swap_records") {
                let pair = pair.as_array().expect("pair");
                let left = pair[0].as_u64().expect("left") as usize - 1;
                let right = pair[1].as_u64().expect("right") as usize - 1;
                records.swap(left, right);
            } else {
                panic!("unknown mutation {mutation}");
            }
        }
        let check = |path: &str| {
            let index: usize = path
                .trim_start_matches("<artifact ")
                .trim_end_matches('>')
                .parse()
                .expect("placeholder path");
            match &artifacts[index - 1] {
                Some(text) => ArtifactCheck::Sha256(sha256_hex(text.as_bytes())),
                None => ArtifactCheck::NotFound,
            }
        };
        let check_artifacts = input["check_artifacts"].as_bool().expect("check_artifacts");
        let report = verify_records(
            &records,
            check_artifacts.then_some(&check as &dyn Fn(&str) -> ArtifactCheck),
        )
        .expect("v2 reports rather than raises");
        json!({
            "appended_statuses": statuses,
            "status": report.status,
            "records": report.records,
            "errors": report.errors,
        })
    });
}

// --- workflow: task transitions ------------------------------------------------------

#[test]
fn transition_table_matches_the_vectors() {
    for suite in suite_of("task_transitions") {
        let states = strings(&suite["states"]);
        let ported: Vec<String> = TaskState::ALL
            .iter()
            .map(|s| s.as_str().to_string())
            .collect();
        assert_eq!(states, ported);
        let table = suite["transitions"].as_object().expect("transitions");
        assert_eq!(table.len(), TaskState::ALL.len());
        for state in TaskState::ALL {
            let expected: BTreeSet<String> = strings(&table[state.as_str()]).into_iter().collect();
            let actual: BTreeSet<String> = state
                .successors()
                .iter()
                .map(|s| s.as_str().to_string())
                .collect();
            assert_eq!(expected, actual, "{}", state.as_str());
        }
        let terminal: Vec<String> = TaskState::ALL
            .iter()
            .filter(|s| s.is_terminal())
            .map(|s| s.as_str().to_string())
            .collect();
        assert_eq!(strings(&suite["terminal"]), terminal);
    }
}

#[test]
fn task_transition_vectors() {
    replay("task_transitions", |_, case| {
        let input = &case["input"];
        let from = TaskState::parse(input["from"].as_str().expect("from")).expect("known state");
        let outcome = if input["operation"] == "transition" {
            dispose(
                from,
                input["to"].as_str().expect("to"),
                input["reason"].as_str().expect("reason"),
                input
                    .get("active_run")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            )
        } else {
            let approved = input
                .get("approve_command")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let facts = ReadinessFacts {
                verifier_commands: vec![unit()],
                allowed_commands: if approved { vec![unit()] } else { vec![] },
                blocker: input.get("blocker").cloned(),
                ..ReadinessFacts::default()
            };
            ready(from, readiness(&facts).status == ReadinessStatus::Blocked)
        };
        match outcome {
            Ok(state) => json!({ "state": state.as_str() }),
            Err(error) => refusal(&error),
        }
    });
}
