//! `verifier/executor.py`.

use super::registry::{load_verifier, text, verification_root};
use super::{artifact, artifact_hashes, sensitivity_status};
use crate::Validate;
use crate::clock::{now, round};
use crate::error::{GateError, Result, refuse};
use crate::evidence::{Evidence, append_evidence};
use crate::files::{self, sha256_file, show, write_text};
use crate::json::{self, Json};
use crate::process::{Ending, Output, Run, run};
use crate::quality::{KEPT, command_parts};
use crate::shell;
use crate::text::tail;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn safe_working_directory(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = files::resolve(&root.join(relative))?;
    if path.starts_with(root) && files::is_dir(&path)? {
        return Ok(path);
    }
    refuse("verifier working_directory must be an existing project-relative directory")
}

fn texts(value: &Value) -> Vec<String> {
    let items = value.as_array().into_iter().flatten();
    items.filter_map(Value::as_str).map(str::to_owned).collect()
}

fn observations(output: &Output) -> Value {
    json!({"stdout": tail(&output.stdout, KEPT), "stderr": tail(&output.stderr, KEPT)})
}

/// Runs a registered verifier, records its result in the project and, when it reached a
/// verdict, in the evidence ledger. Its status is `PASS`, `FAIL` or `BLOCKED`.
pub fn execute_verifier(
    project_root: &Path,
    verifier_id: &str,
    validate: Validate<'_>,
) -> Result<Value> {
    let root = files::resolve(project_root)?;
    let (metadata, directory) = load_verifier(&root, verifier_id, validate)?;
    sensitivity_status(&metadata, &root, &directory)?;
    let parts = command_parts(&metadata["command"], cfg!(not(windows)))?;
    let Some(program) = parts.first() else {
        return refuse("verifier command cannot be empty");
    };
    let mut missing = texts(&metadata["requires"]["commands"]);
    missing.retain(|name| files::which(name).is_none());
    if files::which(program).is_none() {
        missing.push(program.clone());
    }
    let mut missing_env = texts(&metadata["requires"]["env"]);
    missing_env.retain(|name| {
        let named = !name.is_empty() && !name.contains(['=', '\0']);
        !named || std::env::var_os(name).is_none_or(|value| value.is_empty())
    });
    let started = now();
    let clock = Instant::now();
    let mut result = json!({
        "schema_version": "1",
        "verification_id": verifier_id,
        "status": "BLOCKED",
        "started_at": started,
        "finished_at": started,
        "command": shell::join(&parts),
        "exit_code": null,
        "duration_seconds": 0.0,
        "observations": {"missing_commands": missing, "missing_env": missing_env},
        "artifacts": [],
        "toolchain": {"agentic-discipline": env!("CARGO_PKG_VERSION")},
        "environment": {"cwd": show(&root)},
        "hashes": {},
    });
    let artifacts = verification_root(&root)?.join("artifacts");
    if missing.is_empty() && missing_env.is_empty() {
        // A package is self-contained: `python run.py` is found beside its contract. One
        // that works on the project names a folder of the project.
        let folder = match text(&metadata, "working_directory") {
            "." => directory.clone(),
            relative => safe_working_directory(&root, relative)?,
        };
        files::make_folders(&artifacts)?;
        let raw = artifacts.join(format!("{verifier_id}.raw.json"));
        let ending = run(&Run {
            command: &parts,
            folder: &folder,
            seconds: metadata["timeout_seconds"].as_f64().unwrap_or_default(),
            variables: &[("ADK_RESULT_PATH", raw.as_os_str())],
            reads_input: true,
        })?;
        match ending {
            Ending::NotStarted(reason) => return Err(GateError::Other(reason)),
            Ending::Exited(code, output) => {
                result["exit_code"] = code.into();
                result["observations"] = observations(&output);
                // The schema takes 0.0 for an integer, and so does Python.
                let expected = metadata["expected_exit_code"].as_f64();
                result["status"] = crate::verdict(expected == Some(code as f64)).into();
            }
            Ending::TimedOut(output) => {
                let limit = json::show(&metadata["timeout_seconds"]);
                result["error"] = format!("verifier timed out after {limit} seconds").into();
                result["observations"] = observations(&output);
            }
        }
    }
    result["duration_seconds"] = round(clock.elapsed().as_secs_f64(), 6).into();
    result["finished_at"] = now().into();

    let declared = texts(&metadata["artifacts"]);
    let mut found = artifact_hashes(&root, &declared)?;
    let in_project: Vec<String> = found.iter().map(|a| text(a, "path").to_owned()).collect();
    for relative in &declared {
        if let Some(packaged) = artifact(&root, &directory.join(relative))?
            && !in_project.contains(relative)
        {
            found.push(packaged);
        }
    }
    result["artifacts"] = found.into();

    files::make_folders(&artifacts)?;
    let output = artifacts.join(format!("{verifier_id}.json"));
    let write = |result: &Value| write_text(&output, &format!("{}\n", Json::from(result).pretty()));
    write(&result)?;
    // Of the file as it is without this hash.
    result["hashes"]["result"] = sha256_file(&output)?.into();
    write(&result)?;
    if result["status"] != "BLOCKED" {
        append_evidence(
            &root.join("artifacts").join("evidence-ledger.jsonl"),
            &Evidence {
                artifact: &output,
                tool: &format!("verifier:{verifier_id}"),
                command: text(&result, "command"),
                exit_code: i64::from(result["status"] != "PASS"),
            },
        )?;
    }
    Ok(result)
}
