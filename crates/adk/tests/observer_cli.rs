use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

fn command(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_adk"));
    command.arg("--data-dir").arg(directory);
    command
}

fn json_output(output: Output) -> Value {
    assert!(output.status.success(), "{:?}", output);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn write_events(file: &Path, events: &[Value]) {
    let contents = events
        .iter()
        .map(|event| format!("{event}\n"))
        .collect::<String>();
    fs::write(file, contents).unwrap();
}

fn observe(directory: &Path, file: &Path) -> Command {
    let mut cmd = command(directory);
    cmd.args(["observe", "--input"]).arg(file);
    cmd
}

fn event(id: &str) -> Value {
    json!({
        "schema_version": 1,
        "event_id": id,
        "event_type": "agent.usage.reported",
        "timestamp": "2026-12-01T10:00:00Z",
        "received_at": "2026-12-01T10:00:01Z",
        "source": {"adapter": "fixture", "adapter_version": "1"},
        "attributes": {},
        "measurement": {
            "provenance": "REPORTED",
            "metric": "input_tokens",
            "value": 9_007_199_254_740_993_u64,
            "unit": "tokens",
            "method": "fixture-counter",
            "coverage": "complete"
        },
    })
}

#[test]
fn setup_replay_and_export_preserve_numeric_value() {
    let root = TempDir::new().unwrap();
    let directory = root.path().join("observer");
    let input = root.path().join("events.jsonl");
    let observations = [event("event-1"), event("event-2")];
    write_events(&input, &observations);

    json_output(command(&directory).arg("setup").output().unwrap());
    assert_eq!(
        json_output(observe(&directory, &input).output().unwrap()),
        json!({"inserted": 2, "duplicates": 0})
    );
    json_output(command(&directory).arg("setup").output().unwrap());
    let mut replay = observations.clone();
    replay[0]["received_at"] = json!("2026-12-02T17:00:00Z");
    write_events(&input, &replay);
    assert_eq!(
        json_output(observe(&directory, &input).output().unwrap()),
        json!({"inserted": 0, "duplicates": 2})
    );
    assert_eq!(
        json_output(command(&directory).arg("status").output().unwrap())["events"],
        2
    );

    let exported = command(&directory)
        .args(["export", "--limit", "1"])
        .output()
        .unwrap();
    assert_eq!(json_output(exported), observations[0]);
}

#[test]
fn codex_resume_commits_only_complete_lines_and_filters_private_source_data() {
    use std::io::Write;

    let root = TempDir::new().unwrap();
    let input = root.path().join("rollout.jsonl");
    let meta = json!({
        "type": "session_meta", "timestamp": "2026-12-01T10:00:00Z",
        "payload": {"id": "12345678-1234-4321-9876-0123456789ab", "cli_version": "0.151.0",
                    "cwd": "/private-check/path", "instructions": "private-check-message"},
    });
    let usage = json!({
        "type": "event_msg", "timestamp": "2026-12-01T10:00:01Z",
        "payload": {"type": "token_count", "info": {
            "total_token_usage": {"input_tokens": 100, "output_tokens": 25, "cached_input_tokens": 40},
            "last_token_usage": {"input_tokens": 100, "output_tokens": 25},
            "private": "private-check-usage"
        }},
    });
    fs::write(&input, format!("{meta}\n{usage}")).unwrap();
    let read = |path: &Path| {
        command(root.path())
            .args(["observe-codex", "--rollout"])
            .arg(path)
            .output()
            .unwrap()
    };
    // The session record and the four zero baselines of a new thread.
    assert_eq!(json_output(read(&input))["inserted"], 5);
    assert!(read(&input).stdout.is_empty());
    let mut append = fs::OpenOptions::new().append(true).open(&input).unwrap();
    writeln!(&mut append).unwrap();
    writeln!(&mut append, "private-check-invalid").unwrap();
    let run = json_output(read(&input));
    assert_eq!(run["inserted"], 3);
    assert_eq!(run["invalid"], 1);
    let copied = root.path().join("another-rollout.jsonl");
    fs::copy(&input, &copied).unwrap();
    let replay = json_output(read(&copied));
    assert_eq!(replay["inserted"], 0);
    assert_eq!(replay["duplicates"], 8);

    write_events(&input, std::slice::from_ref(&meta));
    let truncated = json_output(read(&input));
    assert_eq!(truncated["restarted"], true);
    assert_eq!(truncated["duplicates"], 5);

    let mut conflict = usage.clone();
    conflict["payload"]["info"]["total_token_usage"]["input_tokens"] = json!(901);
    write_events(&copied, &[meta, conflict]);
    assert_eq!(json_output(read(&copied))["conflicts"], 1);

    let export = command(root.path())
        .args(["export", "--all"])
        .output()
        .unwrap();
    assert!(export.status.success());
    let exported = String::from_utf8(export.stdout).unwrap();
    assert!(!exported.contains("private-check"));
    assert!(!exported.contains("12345678-1234-4321-9876-0123456789ab"));
    assert_eq!(exported.lines().count(), 8);
    let input_usage: Value = serde_json::from_str(exported.lines().nth(5).unwrap()).unwrap();
    assert_eq!(
        input_usage["measurement"]["semantics"],
        "CUMULATIVE_COUNTER"
    );
    assert_eq!(input_usage["measurement"]["value"], 100);
}

#[test]
fn codex_accepts_only_verified_rollout_versions() {
    let root = TempDir::new().unwrap();
    let rollout = |version: &str| {
        let path = root.path().join(format!("rollout-{version}.jsonl"));
        let meta = json!({
            "type": "session_meta", "timestamp": "2026-12-01T10:00:00Z",
            "payload": {"id": "12345678-1234-4321-9876-0123456789ab", "cli_version": version},
        });
        let usage = json!({
            "type": "event_msg", "timestamp": format!("2026-12-01T10:00:01.{}Z", version.len()),
            "payload": {"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": 100, "cached_input_tokens": 40, "cache_write_input_tokens": 7,
                "output_tokens": 25, "reasoning_output_tokens": 5, "total_tokens": 125
            }}},
        });
        fs::write(&path, format!("{meta}\n{usage}\n")).unwrap();
        command(root.path())
            .args(["observe-codex", "--rollout"])
            .arg(&path)
            .output()
            .unwrap()
    };
    for version in [
        "0.151.0",
        "0.167.0-alpha.3.2",
        "0.169.1",
        "0.171.0-alpha.13.2",
        "0.173.0-alpha.4.1",
    ] {
        let output = rollout(version);
        assert!(
            output.status.success(),
            "{version}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(json_output(output)["invalid"], 0, "{version}");
    }
    for version in [
        "0.150.9",
        "0.174.0",
        "1.0.0",
        "0.171",
        "0.171.0.1",
        "latest",
    ] {
        let output = rollout(version);
        assert!(!output.status.success(), "{version} was accepted");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("unsupported Codex rollout version")
        );
    }
}

#[test]
fn a_conflicting_event_id_rolls_back_the_entire_batch() {
    let root = TempDir::new().unwrap();
    let input = root.path().join("events.jsonl");
    json_output(command(root.path()).arg("setup").output().unwrap());
    write_events(&input, &[event("event-1")]);
    json_output(observe(root.path(), &input).output().unwrap());

    let mut conflicting = event("event-1");
    conflicting["attributes"]["status"] = json!("error");
    write_events(&input, &[event("event-2"), conflicting]);
    let result = observe(root.path(), &input).output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("line 2: event ID conflicts"));
    assert_eq!(
        json_output(command(root.path()).arg("status").output().unwrap())["events"],
        1
    );
}

#[test]
fn a_rejected_field_is_not_echoed_or_persisted() {
    let root = TempDir::new().unwrap();
    let input = root.path().join("events.jsonl");
    json_output(command(root.path()).arg("setup").output().unwrap());
    let mut invalid = event("event-2");
    invalid["attributes"]["private-marker"] = json!("non-public-content");
    write_events(&input, &[event("event-1"), invalid]);

    let result = observe(root.path(), &input).output().unwrap();
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(!result.status.success());
    assert!(error.contains("line 2: invalid event envelope"));
    assert!(!error.contains("private-marker"));
    assert!(!error.contains("non-public-content"));
    assert_eq!(
        json_output(command(root.path()).arg("status").output().unwrap())["events"],
        0
    );
}

#[test]
fn oversized_lines_are_rejected_before_decoding() {
    let root = TempDir::new().unwrap();
    let input = root.path().join("events.jsonl");
    json_output(command(root.path()).arg("setup").output().unwrap());
    fs::write(&input, vec![b'x'; 16 * 1024 + 1]).unwrap();

    let result = observe(root.path(), &input).output().unwrap();
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("line 1: event exceeds the byte limit")
    );
    assert_eq!(
        json_output(command(root.path()).arg("status").output().unwrap())["events"],
        0
    );
}

#[test]
fn setup_leaves_an_unrecognized_file_untouched() {
    let root = TempDir::new().unwrap();
    let file = root.path().join("observer.sqlite3");
    let original = b"an existing application owns this file";
    fs::write(&file, original).unwrap();

    assert!(
        !command(root.path())
            .arg("setup")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(fs::read(file).unwrap(), original);
}

#[test]
fn concurrent_imports_insert_a_shared_event_only_once() {
    let root = TempDir::new().unwrap();
    let input = root.path().join("events.jsonl");
    json_output(command(root.path()).arg("setup").output().unwrap());
    write_events(&input, &[event("event-1")]);

    let first = observe(root.path(), &input)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let second = observe(root.path(), &input)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let inserted = [first, second]
        .into_iter()
        .map(|child| {
            json_output(child.wait_with_output().unwrap())["inserted"]
                .as_u64()
                .unwrap()
        })
        .sum::<u64>();
    assert_eq!(inserted, 1);
    assert_eq!(
        json_output(command(root.path()).arg("status").output().unwrap())["events"],
        1
    );
}

fn codex_rollout(path: &Path, id: &str, version: &str, input_tokens: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let meta = json!({
        "type": "session_meta", "timestamp": "2026-12-01T10:00:00Z",
        "payload": {"id": id, "cli_version": version},
    });
    let usage = json!({
        "type": "event_msg", "timestamp": "2026-12-01T10:00:01Z",
        "payload": {"type": "token_count", "info": {"total_token_usage": {
            "input_tokens": input_tokens, "output_tokens": 25
        }}},
    });
    fs::write(path, format!("{meta}\n{usage}\n")).unwrap();
}

fn json_lines(output: &Output) -> Vec<Value> {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn codex_sessions_directory_imports_every_supported_rollout_once() {
    let root = TempDir::new().unwrap();
    let sessions = root.path().join("codex/sessions");
    let day = sessions.join("2026/12/01");
    codex_rollout(
        &day.join("rollout-a.jsonl"),
        "12345678-1234-4321-9876-0123456789ab",
        "0.171.0-alpha.13.2",
        100,
    );
    codex_rollout(
        &sessions.join("2026/11/30/rollout-b.jsonl"),
        "22345678-1234-4321-9876-0123456789ab",
        "0.151.0",
        200,
    );
    codex_rollout(
        &day.join("rollout-future.jsonl"),
        "32345678-1234-4321-9876-0123456789ab",
        "0.190.0",
        300,
    );
    fs::write(day.join("rollout-empty.jsonl"), "").unwrap();
    fs::write(day.join("notes.txt"), "not a rollout").unwrap();

    let scan = |args: &[&str]| {
        command(root.path())
            .arg("observe-codex")
            .args(args)
            .output()
            .unwrap()
    };
    let first = scan(&["--sessions-dir", sessions.to_str().unwrap()]);
    let batches = json_lines(&first);
    assert_eq!(batches.len(), 2, "{batches:?}");
    // Each new session: its record, four zero baselines and two reported counters.
    assert!(batches.iter().all(|batch| batch["inserted"] == 7));
    let mut names: Vec<_> = batches
        .iter()
        .map(|batch| batch["rollout"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["rollout-a.jsonl", "rollout-b.jsonl"]);
    let warnings = String::from_utf8_lossy(&first.stderr);
    assert!(warnings.contains("rollout-future.jsonl"), "{warnings}");
    assert!(
        warnings.contains("unsupported Codex rollout version"),
        "{warnings}"
    );
    assert!(!warnings.contains(sessions.to_str().unwrap()), "{warnings}");

    assert!(json_lines(&scan(&["--sessions-dir", sessions.to_str().unwrap()])).is_empty());

    codex_rollout(
        &day.join("rollout-c.jsonl"),
        "42345678-1234-4321-9876-0123456789ab",
        "0.173.0-alpha.4.1",
        400,
    );
    let default_location = command(root.path())
        .env("CODEX_HOME", root.path().join("codex"))
        .args(["observe-codex", "--sessions-dir"])
        .output()
        .unwrap();
    let batches = json_lines(&default_location);
    assert_eq!(batches.len(), 1, "{batches:?}");
    assert_eq!(batches[0]["rollout"], "rollout-c.jsonl");

    let status = json_output(command(root.path()).arg("status").output().unwrap());
    assert_eq!(status["events"], 21);
}

#[test]
fn codex_sessions_are_assigned_to_their_project_by_name_only() {
    let root = TempDir::new().unwrap();
    let sessions = root.path().join("sessions");
    let write = |name: &str, id: &str, extra: Value| {
        let mut payload = json!({"id": id, "cli_version": "0.171.0-alpha.13.2"});
        for (key, value) in extra.as_object().unwrap() {
            payload[key] = value.clone();
        }
        let meta = json!({"type": "session_meta", "timestamp": "2026-12-01T10:00:00Z", "payload": payload});
        let usage = json!({
            "type": "event_msg", "timestamp": "2026-12-01T10:00:01Z",
            "payload": {"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": 10, "output_tokens": 2
            }}},
        });
        fs::create_dir_all(&sessions).unwrap();
        fs::write(sessions.join(name), format!("{meta}\n{usage}\n")).unwrap();
    };
    write(
        "rollout-git.jsonl",
        "12345678-1234-4321-9876-0123456789ab",
        json!({"cwd": r"C:\Users\private-user\Work\checkout", "git": {
            "repository_url": "https://github.com/someone/Agentic-Discipline-Kit.git"
        }}),
    );
    write(
        "rollout-folder.jsonl",
        "22345678-1234-4321-9876-0123456789ab",
        json!({"cwd": "/home/private-user/My Project (v2)/"}),
    );
    write(
        "rollout-none.jsonl",
        "32345678-1234-4321-9876-0123456789ab",
        json!({}),
    );

    json_lines(
        &command(root.path())
            .args(["observe-codex", "--sessions-dir"])
            .arg(&sessions)
            .output()
            .unwrap(),
    );
    let export = command(root.path())
        .args(["export", "--all"])
        .output()
        .unwrap();
    let exported = String::from_utf8(export.stdout).unwrap();
    assert!(!exported.contains("private-user"), "{exported}");
    let mut projects = std::collections::BTreeMap::<String, usize>::new();
    for line in exported.lines() {
        let event: Value = serde_json::from_str(line).unwrap();
        let project = event["project_id"].as_str().unwrap_or("<none>").to_string();
        *projects.entry(project).or_default() += 1;
    }
    assert_eq!(
        projects,
        [
            ("<none>", 7),
            ("agentic-discipline-kit", 7),
            ("my-project-v2", 7)
        ]
        .map(|(name, count)| (name.to_string(), count))
        .into()
    );
}
