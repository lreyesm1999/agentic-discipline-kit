//! The subcommands of `agentic-discipline` over the gates: what each prints and its exit
//! code, without parsing arguments.
//!
//! The text uses `\n`; Python's `print` writes `\r\n` on Windows.

use crate::acceptance::compile_feature;
use crate::error::{GateError, Result};
use crate::evidence::{Evidence, append_evidence, verify_ledger};
use crate::files::{self, load_json, path, show, write_text};
use crate::git::{changed_files, defined_in_repository, diff};
use crate::integrity::{IntegrityFinding, audit_changes, protected_changes};
use crate::json::{Json, dict, list};
use crate::quality::run_quality;
use crate::requirements::{orphan_requirements, validate_requirement_graph};
use crate::risk::{Level, WEIGHTS, assess_risk, level_at_least, load_risk_weights};
use crate::verifier::executor::execute_verifier;
use crate::verifier::protection::{check_protected_verifiers, protect_verifier};
use crate::verifier::registry::{list_verifiers, load_verifier, register_verifier};
use crate::verifier::schema::load_and_validate_verifier;
use crate::{Validate, clock, crap::crap_score, evolution, verdict};
use serde_json::Value;

/// What a command leaves: its exit code and what it prints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Answer {
    /// `_json(data)` and an exit code.
    pub fn json(data: &Json, code: i32) -> Answer {
        Answer {
            code,
            stdout: format!("{}\n", data.pretty()),
            stderr: String::new(),
        }
    }

    fn said(code: i32, message: &str) -> Answer {
        Answer {
            code,
            stdout: String::new(),
            stderr: format!("{message}\n"),
        }
    }
}

/// How `cli.main` answers an exception. Also for a configuration that was refused before
/// [`quality`] could be called.
pub fn failed(error: &GateError) -> Answer {
    match error {
        GateError::Agentic(message) | GateError::Other(message) => {
            let answer = dict([
                ("status", "ERROR".into()),
                ("error", message.as_str().into()),
            ]);
            Answer::json(&answer, 2)
        }
        GateError::Crash(message) => Answer::said(1, message),
    }
}

/// Exit code 0 if `passed`, 1 if not, or the answer to an error.
fn answer(outcome: Result<(Json, bool)>) -> Answer {
    match outcome {
        Ok((data, passed)) => Answer::json(&data, i32::from(!passed)),
        Err(error) => failed(&error),
    }
}

/// How the commands over a diff answer when git could not give it: a refusal of git goes to
/// the error output.
fn no_diff(error: &GateError) -> Answer {
    match error {
        GateError::Agentic(message) => Answer::said(2, message),
        error => failed(error),
    }
}

/// `crap`.
pub fn crap(complexity: f64, coverage: f64, max: f64) -> Answer {
    answer(crap_score(complexity, coverage).map(|score| {
        let passed = score <= max;
        let data = dict([
            ("complexity", Json::Float(complexity)),
            ("coverage", Json::Float(coverage)),
            ("crap", Json::Float(clock::round(score, 4))),
            ("max", Json::Float(max)),
            ("status", verdict(passed).into()),
        ]);
        (data, passed)
    }))
}

/// `compile-acceptance`.
pub fn compile_acceptance(input: &str, output: &str, validate: Validate<'_>) -> Answer {
    let compiled = compile_feature(&path(input), &path(output), validate);
    answer(compiled.map(|result| ((&result).into(), true)))
}

/// `graph-check`.
pub fn graph_check(
    graph: &str,
    check_paths: bool,
    complete: bool,
    validate: Validate<'_>,
) -> Answer {
    let check = || {
        let graph_path = path(graph);
        let graph = load_json(&graph_path, "requirement graph")?;
        let base = check_paths.then(|| files::parent(&graph_path));
        let issues = validate_requirement_graph(&graph, base, complete, validate)?;
        let orphans = orphan_requirements(&graph)?;
        let passed = issues.is_empty() && orphans.is_empty();
        let data = dict([
            ("issues", list(&issues)),
            ("orphans", list(&orphans)),
            ("status", verdict(passed).into()),
        ]);
        Ok((data, passed))
    };
    answer(check())
}

/// `risk`.
pub fn risk(base_ref: &str, weights: Option<&str>, fail_at: Option<Level>) -> Answer {
    let (files, diff) =
        match changed_files(base_ref, None).and_then(|files| Ok((files, diff(base_ref, None)?))) {
            Ok(read) => read,
            Err(error) => return no_diff(&error),
        };
    let assess = || {
        let mut chosen = weights;
        for candidate in [
            ".agentic/config/risk-weights.json",
            "config/risk-weights.json",
        ] {
            if chosen.is_none() && files::is_file(&path(candidate))? {
                chosen = Some(candidate);
            }
        }
        let weights = match chosen.filter(|chosen| !chosen.is_empty()) {
            Some(chosen) => load_risk_weights(&path(chosen))?,
            None => WEIGHTS,
        };
        let result = assess_risk(&diff, &files, &weights);
        let too_risky = fail_at.is_some_and(|limit| level_at_least(result.level, limit));
        Ok(((&result).into(), !too_risky))
    };
    answer(assess())
}

/// `integrity`.
pub fn integrity(base_ref: &str, validate: Validate<'_>) -> Answer {
    let diff = match diff(base_ref, None) {
        Ok(diff) => diff,
        Err(error) => return no_diff(&error),
    };
    let audit = || {
        let audit = audit_changes(&diff, defined_in_repository)?;
        let mut findings = audit.findings;
        let changed = check_protected_verifiers(&files::current()?, validate)?;
        findings.extend(changed.into_iter().map(|line| IntegrityFinding {
            file: None,
            pattern: "protected_verifier",
            line,
        }));
        let passed = findings.is_empty();
        let data = dict([
            ("status", verdict(passed).into()),
            ("findings", list(&findings)),
            ("retired_tests", list(&audit.retired)),
        ]);
        Ok((data, passed))
    };
    answer(audit())
}

/// `protected`.
pub fn protected(base_ref: &str) -> Answer {
    let files = match changed_files(base_ref, None) {
        Ok(files) => files,
        Err(error) => return no_diff(&error),
    };
    let changed = protected_changes(&files);
    let passed = changed.is_empty();
    let data = dict([
        ("status", verdict(passed).into()),
        ("changed", list(&changed)),
    ]);
    Answer::json(&data, i32::from(!passed))
}

/// `quality`, with the configuration read from `config_path` and already validated.
pub fn quality(config: &Value, config_path: &str, artifacts: Option<&str>) -> Answer {
    let run = || {
        let report = run_quality(config, &path(config_path))?;
        let artifacts = artifacts.filter(|folder| !folder.is_empty());
        let artifacts = path(artifacts.unwrap_or(&report.artifacts_dir));
        files::make_folders(&artifacts)?;
        let data = Json::from(&report);
        write_text(&artifacts.join("quality-report.json"), &data.pretty())?;
        Ok((data, report.passed()))
    };
    answer(run())
}

/// `evidence`.
pub fn evidence(ledger: &str, artifact: &str, tool: &str, command: &str, exit_code: i64) -> Answer {
    let evidence = Evidence {
        artifact: &path(artifact),
        tool,
        command,
        exit_code,
    };
    let record = append_evidence(&path(ledger), &evidence);
    answer(record.map(|record| ((&record).into(), exit_code == 0)))
}

/// `evidence-verify`.
pub fn evidence_verify(ledger: &str, check_artifacts: bool) -> Answer {
    let report = verify_ledger(&path(ledger), check_artifacts);
    answer(report.map(|report| ((&report).into(), report.passed)))
}

/// `verify`.
pub fn verify(project_root: &str, verifier_id: Option<&str>, validate: Validate<'_>) -> Answer {
    let run = || {
        let root = files::resolve(&path(project_root))?;
        let ids = match verifier_id.filter(|id| !id.is_empty()) {
            Some(id) => vec![id.to_owned()],
            None => list_verifiers(&root, validate)?
                .iter()
                .filter_map(|entry| entry["id"].as_str().map(str::to_owned))
                .collect(),
        };
        let mut results = Vec::new();
        for id in &ids {
            results.push(execute_verifier(&root, id, validate)?);
        }
        let is = |status: &'static str| move |result: &Value| result["status"] == status;
        let status = if results.is_empty() {
            "NOT_APPLICABLE"
        } else if results.iter().any(is("BLOCKED")) {
            "BLOCKED"
        } else {
            verdict(results.iter().all(is("PASS")))
        };
        let data = dict([("status", status.into()), ("results", list(&results))]);
        Ok((data, matches!(status, "PASS" | "NOT_APPLICABLE")))
    };
    answer(run())
}

fn passed<const N: usize>(pairs: [(&str, Json); N]) -> (Json, bool) {
    let mut data = vec![("status".to_owned(), Json::from("PASS"))];
    data.extend(pairs.map(|(key, value)| (key.to_owned(), value)));
    (Json::Dict(data), true)
}

/// `verifier list`.
pub fn verifier_list(project_root: &str, validate: Validate<'_>) -> Answer {
    let listed = list_verifiers(&path(project_root), validate);
    answer(listed.map(|verifiers| passed([("verifiers", list(&verifiers))])))
}

/// `verifier inspect`.
pub fn verifier_inspect(project_root: &str, verifier_id: &str, validate: Validate<'_>) -> Answer {
    let loaded = load_verifier(&path(project_root), verifier_id, validate);
    answer(loaded.map(|(metadata, directory)| {
        passed([
            ("directory", (&show(&directory)).into()),
            ("verifier", (&metadata).into()),
        ])
    }))
}

/// `verifier validate`, of a contract at `contract` or else of a registered verifier.
pub fn verifier_validate(
    project_root: &str,
    verifier_id: Option<&str>,
    contract: Option<&str>,
    validate: Validate<'_>,
) -> Answer {
    let loaded = match contract.filter(|contract| !contract.is_empty()) {
        Some(contract) => load_and_validate_verifier(&path(contract), validate),
        // Python looks for a verifier called "None".
        None => load_verifier(&path(project_root), verifier_id.unwrap_or("None"), validate)
            .map(|(metadata, _)| metadata),
    };
    // Whatever is wrong with a contract already refused it.
    answer(loaded.map(|metadata| {
        passed([
            ("errors", Json::List(Vec::new())),
            ("verifier", (&metadata).into()),
        ])
    }))
}

/// `verifier register`.
pub fn verifier_register(project_root: &str, source: &str, validate: Validate<'_>) -> Answer {
    let entry = register_verifier(&path(source), &path(project_root), validate);
    answer(entry.map(|entry| passed([("registered", (&entry).into())])))
}

/// `verifier protect`.
pub fn verifier_protect(project_root: &str, verifier_id: &str, validate: Validate<'_>) -> Answer {
    let entry = protect_verifier(&path(project_root), verifier_id, validate);
    answer(entry.map(|entry| passed([("protected", (&entry).into())])))
}

/// `hygiene`.
pub fn hygiene(project_root: &str, base_ref: Option<&str>, validate: Validate<'_>) -> Answer {
    let result = evolution::hygiene(&path(project_root), base_ref, validate);
    answer(result.map(|result| ((&result).into(), result.passed())))
}
