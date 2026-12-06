//! Provider counters as the adapters store them (ADK3-111).

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

fn adk(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_adk"));
    command.arg("--data-dir").arg(directory);
    command
}

fn lines(output: Output) -> Vec<Value> {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn write(path: &Path, records: &[Value]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let text: String = records.iter().map(|record| format!("{record}\n")).collect();
    fs::write(path, text).unwrap();
}

/// The stored values of one metric, in store order.
fn values(directory: &Path, metric: &str) -> Vec<u64> {
    lines(adk(directory).args(["export", "--all"]).output().unwrap())
        .iter()
        .filter(|event| event["measurement"]["metric"] == metric)
        .map(|event| event["measurement"]["value"].as_u64().unwrap())
        .collect()
}

#[test]
fn codex_readings_at_one_instant_are_reported_as_an_identity_conflict() {
    let root = TempDir::new().unwrap();
    let sessions = root.path().join("sessions");
    let usage = |timestamp: &str, input: u64, output: u64| {
        json!({
            "type": "event_msg", "timestamp": timestamp,
            "payload": {"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": input, "output_tokens": output,
            }}},
        })
    };
    write(
        &sessions.join("rollout-tie.jsonl"),
        &[
            json!({
                "type": "session_meta", "timestamp": "2026-12-01T10:00:00Z",
                "payload": {"id": "12345678-1234-4321-9876-0123456789ab", "cli_version": "0.173.0"},
            }),
            usage("2026-12-01T10:00:01.000Z", 10, 1),
            // A second total at the same instant: the same output again, another input.
            usage("2026-12-01T10:00:01.000Z", 30, 1),
            usage("2026-12-01T10:00:02.000Z", 40, 2),
        ],
    );
    let report = lines(
        adk(root.path())
            .args(["observe-codex", "--sessions-dir"])
            .arg(&sessions)
            .output()
            .unwrap(),
    );
    assert_eq!(report.len(), 1, "{report:?}");
    assert_eq!(report[0]["conflicts"], 1, "{report:?}");
    assert_eq!(report[0]["duplicates"], 1, "{report:?}");
    // The first reading of the instant is kept, in file order; the later total carries on.
    assert_eq!(values(root.path(), "input_tokens"), [0, 10, 40]);
    assert_eq!(values(root.path(), "output_tokens"), [0, 1, 2]);

    // Reading the rollout again reports nothing new and changes nothing.
    let again = lines(
        adk(root.path())
            .args(["observe-codex", "--sessions-dir"])
            .arg(&sessions)
            .output()
            .unwrap(),
    );
    assert!(again.is_empty(), "{again:?}");
    assert_eq!(values(root.path(), "input_tokens"), [0, 10, 40]);
}

#[test]
fn a_lower_streamed_claude_code_record_is_not_a_reset() {
    let root = TempDir::new().unwrap();
    let projects = root.path().join("projects");
    let session = "11111111-2222-4333-8444-555555555555";
    let reply = |output: u64| {
        json!({
            "type": "assistant", "sessionId": session, "version": "2.1.335",
            "timestamp": "2026-12-05T10:00:00.000Z", "cwd": "/work/sample",
            "message": {
                "id": "msg_streamed", "model": "claude-opus-5-5", "role": "assistant",
                "content": [],
                "usage": {"input_tokens": 3, "output_tokens": output},
            },
        })
    };
    // A response's records report its usage so far; a lower one after a higher one is a
    // stale record of the same response, not a counter that started again.
    write(
        &projects.join("folder").join(format!("{session}.jsonl")),
        &[reply(5), reply(40), reply(7)],
    );
    let report = lines(
        adk(root.path())
            .args(["observe-claude", "--projects-dir"])
            .arg(&projects)
            .output()
            .unwrap(),
    );
    assert_eq!(
        report
            .iter()
            .map(|batch| &batch["conflicts"])
            .collect::<Vec<_>>(),
        [&json!(0)],
        "{report:?}"
    );
    assert_eq!(values(root.path(), "output_tokens"), [40]);
    assert_eq!(values(root.path(), "input_tokens"), [3]);
}
