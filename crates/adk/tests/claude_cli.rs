use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

const SESSION: &str = "11111111-2222-4333-8444-555555555555";
const RESUMED: &str = "21111111-2222-4333-8444-555555555555";

fn adk(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_adk"));
    command.arg("--data-dir").arg(directory);
    command
}

fn record(session: &str, version: &str, extra: Value) -> Value {
    let mut record = json!({
        "sessionId": session, "version": version, "timestamp": "2026-12-05T10:00:00.000Z",
        "cwd": r"C:\Users\private-user\Work\Sample-Repo\.claude\worktrees\busy-tree",
    });
    for (key, value) in extra.as_object().unwrap() {
        record[key] = value.clone();
    }
    record
}

fn reply(session: &str, message: &str, output: u64, extra: Value) -> Value {
    let mut base = json!({
        "type": "assistant", "requestId": "req_1",
        "message": {
            "id": message, "model": "claude-opus-5-5", "role": "assistant",
            "content": [{"type": "text", "text": "private-reply-text"}],
            "usage": {"input_tokens": 10, "cache_creation_input_tokens": 100,
                      "cache_read_input_tokens": 1000, "output_tokens": output},
        },
    });
    for (key, value) in extra.as_object().unwrap() {
        base[key] = value.clone();
    }
    record(session, "2.1.335", base)
}

fn write(path: &Path, records: &[Value]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text: String = records.iter().map(|record| format!("{record}\n")).collect();
    fs::write(path, text).unwrap();
}

fn import(directory: &Path, projects: &Path) -> Output {
    adk(directory)
        .arg("observe-claude")
        .arg("--projects-dir")
        .arg(projects)
        .output()
        .unwrap()
}

fn batches(output: &Output) -> Vec<Value> {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn sum(batches: &[Value], field: &str) -> u64 {
    batches
        .iter()
        .map(|batch| batch[field].as_u64().unwrap())
        .sum()
}

fn exported(directory: &Path) -> (String, Vec<Value>) {
    let output = adk(directory).args(["export", "--all"]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let events = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (text, events)
}

fn totals(events: &[Value]) -> BTreeMap<String, u64> {
    let mut totals = BTreeMap::new();
    for event in events {
        let measurement = &event["measurement"];
        if let Some(metric) = measurement["metric"].as_str() {
            *totals.entry(metric.to_owned()).or_default() += measurement["value"].as_u64().unwrap();
        }
    }
    totals
}

#[test]
fn claude_code_usage_is_counted_once_per_api_response() {
    let root = TempDir::new().unwrap();
    let projects = root.path().join("projects");
    let folder = projects.join("C--Users-private-user-Work-Sample-Repo");
    let prompt =
        json!({"type": "user", "message": {"role": "user", "content": "private-prompt-text"}});
    write(
        &folder.join(format!("{SESSION}.jsonl")),
        &[
            json!({"type": "queue-operation", "operation": "enqueue"}),
            record(SESSION, "2.1.335", prompt.clone()),
            // One response streamed into two records: the later one holds the final count.
            reply(SESSION, "msg_one", 1, json!({})),
            reply(SESSION, "msg_one", 50, json!({})),
            // The agent changed directory; the session still belongs to its project.
            reply(
                SESSION,
                "msg_two",
                7,
                json!({"cwd": r"C:\Users\private-user\Work\Sample-Repo\crates\inner"}),
            ),
            record(
                SESSION,
                "2.1.335",
                json!({"type": "assistant", "message": {
                    "id": "synthetic", "model": "<synthetic>",
                    "usage": {"input_tokens": 0, "output_tokens": 0}
                }}),
            ),
        ],
    );
    // A resumed session copies an earlier response before adding its own.
    write(
        &folder.join(format!("{RESUMED}.jsonl")),
        &[
            reply(RESUMED, "msg_one", 50, json!({})),
            reply(RESUMED, "msg_three", 3, json!({})),
        ],
    );
    write(
        &folder.join(SESSION).join("subagents/agent-a1b2c3.jsonl"),
        &[reply(
            SESSION,
            "msg_four",
            4,
            json!({"isSidechain": true, "agentId": "a1b2c3"}),
        )],
    );
    write(
        &folder.join("31111111-2222-4333-8444-555555555555.jsonl"),
        &[record(
            "31111111-2222-4333-8444-555555555555",
            "2.0.10",
            prompt,
        )],
    );

    let first = import(root.path(), &projects);
    let report = batches(&first);
    assert_eq!(sum(&report, "conflicts"), 0, "{report:?}");
    let warnings = String::from_utf8_lossy(&first.stderr);
    assert!(
        warnings.contains("unsupported Claude Code transcript version"),
        "{warnings}"
    );
    assert!(!warnings.contains("private-user"), "{warnings}");

    let (text, events) = exported(root.path());
    for private in [
        "private-prompt-text",
        "private-reply-text",
        "private-user",
        SESSION,
    ] {
        assert!(!text.contains(private), "{private} leaked: {text}");
    }
    // Four responses, each with total input, output, cache reads and cache writes.
    assert_eq!(
        totals(&events),
        BTreeMap::from([
            ("cache_creation_tokens".to_owned(), 400),
            ("cache_read_tokens".to_owned(), 4000),
            ("input_tokens".to_owned(), 4440),
            ("output_tokens".to_owned(), 50 + 7 + 3 + 4),
        ])
    );
    let sessions: Vec<_> = events
        .iter()
        .filter(|event| event["event_type"] == "agent.session.observed")
        .collect();
    assert_eq!(sessions.len(), 2);
    assert!(
        events
            .iter()
            .all(|event| event["project_id"] == "sample-repo"),
        "{text}"
    );
    assert!(
        events
            .iter()
            .all(|event| event["source"]["adapter"] == "claude-code")
    );
    let agents: Vec<_> = events
        .iter()
        .filter_map(|event| event["agent_id"].as_str())
        .collect();
    assert_eq!(agents, ["a1b2c3"; 4]);

    // Nothing new is read twice.
    assert!(batches(&import(root.path(), &projects)).is_empty());
}

#[test]
fn a_response_split_across_batches_keeps_its_final_count() {
    let root = TempDir::new().unwrap();
    let projects = root.path().join("projects");
    let mut records: Vec<Value> = (0..126)
        .map(|_| record(SESSION, "2.1.335", json!({"type": "attachment"})))
        .collect();
    // Records 127 to 130 report one response; a batch ends after the 128th line.
    for output in [1, 2, 3, 99] {
        records.push(reply(SESSION, "msg_long", output, json!({})));
    }
    write(
        &projects.join("folder").join(format!("{SESSION}.jsonl")),
        &records,
    );

    let report = batches(&import(root.path(), &projects));
    assert!(report.len() >= 2, "{report:?}");
    assert_eq!(sum(&report, "conflicts"), 0, "{report:?}");
    let (_, events) = exported(root.path());
    assert_eq!(totals(&events)["output_tokens"], 99);
}

#[test]
fn an_import_killed_midway_resumes_without_loss_or_double_counting() {
    let root = TempDir::new().unwrap();
    let projects = root.path().join("projects");
    for file in 0..40 {
        let session = format!("{file:08}-2222-4333-8444-555555555555");
        let records: Vec<Value> = (0..300)
            .map(|line| reply(&session, &format!("msg_{file}_{line}"), line, json!({})))
            .collect();
        write(
            &projects.join("folder").join(format!("{session}.jsonl")),
            &records,
        );
    }
    let clean = root.path().join("clean");
    let interrupted = root.path().join("interrupted");
    fs::create_dir_all(&clean).unwrap();
    fs::create_dir_all(&interrupted).unwrap();
    batches(&import(&clean, &projects));

    let mut child = adk(&interrupted)
        .arg("observe-claude")
        .arg("--projects-dir")
        .arg(&projects)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // Stop it once it has stored some, but not all, of the events.
    let stored = || {
        let output = adk(&interrupted).arg("status").output().unwrap();
        serde_json::from_slice::<Value>(&output.stdout)
            .ok()
            .and_then(|status| status["events"].as_u64())
            .unwrap_or(0)
    };
    while stored() == 0 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    let (_, partial) = exported(&interrupted);
    assert!(
        partial.len() < 40 * (300 * 4 + 1),
        "the import finished before it was killed"
    );
    let resumed = batches(&import(&interrupted, &projects));
    assert_eq!(sum(&resumed, "conflicts"), 0, "{resumed:?}");

    let (_, expected) = exported(&clean);
    let (_, observed) = exported(&interrupted);
    assert_eq!(expected.len(), 40 * (300 * 4 + 1));
    assert_eq!(observed.len(), expected.len());
    assert_eq!(totals(&observed), totals(&expected));
}
