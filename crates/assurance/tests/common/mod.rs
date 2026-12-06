//! Shared by the tests that ask the v2 Python runtime for verdicts.

use serde_json::Value;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Runs `scripts/assurance_oracle.py` once over `requests`; see `differential.rs` for
/// the environment variables. An oracle that cannot run fails the calling test.
pub fn oracle(requests: &[Value]) -> Vec<Value> {
    let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
    let script = std::env::var("ADK_ORACLE_SCRIPT").unwrap_or_else(|_| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scripts/assurance_oracle.py")
            .to_string_lossy()
            .into_owned()
    });
    let mut child = Command::new(&python)
        .arg(&script)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("cannot start the v2 oracle `{python} {script}`: {e}"));
    let input = serde_json::to_vec(requests).expect("requests serialise");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(&input)
        .expect("send requests");
    let output = child.wait_with_output().expect("oracle finishes");
    assert!(
        output.status.success(),
        "oracle failed ({}): {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Vec<Value> = serde_json::from_slice(&output.stdout).expect("oracle answers JSON");
    assert_eq!(answers.len(), requests.len(), "one answer per request");
    answers
}

pub fn setting(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}
