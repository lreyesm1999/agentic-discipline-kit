//! `work.py` for a task that is already claimed: measured checkpoints, verification and
//! completion that explains its refusals. Turning a request into a task is not ported.

use crate::assurance::service;
use crate::plane::{Plane, latest, of_task, owned};
use crate::record::{list, record, text, texts};
use crate::verification::changed_paths;
use crate::{Record, Result, StoreError};
use adk_assurance::error::require;
use adk_assurance::json::{py_number_cmp, py_str};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::io::ErrorKind;

/// `work.CHECKPOINT_REASONS`.
pub const CHECKPOINT_REASONS: [&str; 7] = [
    "slice_complete",
    "before_risky_operation",
    "before_release",
    "blocked",
    "context_limit",
    "handoff",
    "before_integration",
];

fn passed(evidence: &Record) -> bool {
    evidence.get("result").and_then(Value::as_str) == Some("PASS")
}

/// What is still unproven: from the obligations when the task has them, and otherwise from
/// its acceptance criteria.
fn outstanding(plane: &Plane, task: &Record) -> Result<Vec<Value>> {
    let id = text(task, "id")?;
    if service::enabled(&plane.store) {
        let debt = service::debt_report(&plane.env, &plane.store, Some(id))?;
        let (mut obligations, mut claims) = (0, Vec::new());
        for report in list(&debt, "tasks")? {
            obligations += report["obligations"].as_i64().unwrap_or(0);
            let entries = report["outstanding"].as_array();
            claims.extend(entries.into_iter().flatten().map(|e| e["claim"].clone()));
        }
        if obligations != 0 {
            return Ok(claims);
        }
    }
    let mut proven = BTreeSet::new();
    for evidence in of_task(&plane.store, "evidence", id)? {
        if passed(&evidence) {
            proven.insert(text(&evidence, "kind")?.to_owned());
        }
    }
    let required = texts(task, "required_evidence")?;
    Ok(if required.iter().all(|kind| proven.contains(kind)) {
        Vec::new()
    } else {
        list(task, "acceptance")?.to_vec()
    })
}

/// `work.checkpoint`: what the records hold is read from them, so a checkpoint cannot
/// disagree with the evidence beside it.
pub fn checkpoint(
    plane: &mut Plane,
    task_id: &str,
    session: &str,
    reason: &str,
    summary: &[String],
    next_action: Option<&str>,
) -> Result<Record> {
    require(
        CHECKPOINT_REASONS.contains(&reason),
        "INVALID_CHECKPOINT",
        &format!("Unknown reason: {reason}"),
    )?;
    let (task, _) = owned(&mut plane.store, task_id, session)?;
    let previous = latest(of_task(&plane.store, "checkpoint", task_id)?, |c| {
        c["payload"]["timestamp"].clone()
    });
    let all = of_task(&plane.store, "evidence", task_id)?;
    let proven: BTreeSet<&str> = all
        .iter()
        .filter(|evidence| passed(evidence))
        .map(|evidence| text(evidence, "kind"))
        .collect::<Result<_>>()?;
    let mut recent: Vec<&Record> = all
        .iter()
        .filter(|evidence| {
            previous.as_ref().is_none_or(|previous| {
                let after = &previous["payload"]["timestamp"];
                py_number_cmp(&evidence["finished_at"], after) == Ordering::Greater
            })
        })
        .collect();
    recent.sort_by(|a, b| py_number_cmp(&a["finished_at"], &b["finished_at"]));

    let (mut commands, mut failures, mut verified) = (Vec::new(), Vec::new(), Vec::new());
    for evidence in &recent {
        let kind = text(evidence, "kind")?;
        commands.push(texts(evidence, "command")?.join(" "));
        if passed(evidence) {
            verified.push(format!("{kind} verified"));
        } else {
            let (result, exit) = (text(evidence, "result")?, py_str(&evidence["exit_code"]));
            failures.push(format!("{kind}: {result} (exit {exit})"));
        }
    }
    let completed = if !summary.is_empty() {
        summary.to_vec()
    } else if !verified.is_empty() {
        verified
    } else if !proven.is_empty() {
        let kinds: Vec<&str> = proven.into_iter().collect();
        vec![format!("previously verified: {}", kinds.join(", "))]
    } else {
        vec!["no verified work yet".to_owned()]
    };
    let each = |key: &str| -> Value {
        recent
            .iter()
            .map(|evidence| evidence[key].clone())
            .collect()
    };
    let outstanding = outstanding(plane, &task)?;
    let next = match (next_action, outstanding.first()) {
        (Some(action), _) if !action.is_empty() => action.to_owned(),
        (_, Some(first)) => format!("prove: {}", py_str(first)),
        _ => "complete the task".to_owned(),
    };
    let objective = text(&task, "objective")?;
    let none = || Value::Array(Vec::new());
    let data = record([
        ("completed_work", completed.into()),
        (
            "modified_files",
            changed_paths(&plane.env, &plane.store, &task)?.into(),
        ),
        ("commands_run", commands.into()),
        ("tests_run", each("kind")),
        ("test_results", each("result")),
        ("failures", failures.into()),
        ("discoveries", none()),
        (
            "assumptions",
            task.get("assumptions").cloned().unwrap_or_else(none),
        ),
        ("pending_issues", outstanding.clone().into()),
        (
            "current_hypothesis",
            format!("{objective} ({})", reason.replace('_', " ")).into(),
        ),
        ("next_action", next.into()),
    ]);
    let recorded = plane.checkpoint(task_id, session, &data)?;
    plane.store.transaction(|store| {
        let data = record([("task", task_id.into()), ("reason", reason.into())]);
        store.event("local-agent", "work.checkpoint", &data)
    })?;
    Ok(record([
        ("status", "PASS".into()),
        ("reason", reason.into()),
        ("checkpoint", recorded["id"].clone()),
        ("context", recorded["payload"].clone()),
        ("outstanding", outstanding.into()),
    ]))
}

fn state(plane: &Plane, task_id: &str) -> Result<Value> {
    Ok(plane.store.get(task_id, None)?["state"].clone())
}

/// `work.verify`: the declared verifiers, and what remains unproven after them.
pub fn verify(plane: &mut Plane, task_id: &str, session: &str) -> Result<Record> {
    let result = plane.verify(task_id, session, None)?;
    let (task, _) = owned(&mut plane.store, task_id, session)?;
    let outstanding = outstanding(plane, &task)?;
    Ok(record([
        ("status", result["status"].clone()),
        ("verification", result.into()),
        ("outstanding", outstanding.into()),
        ("state", state(plane, task_id)?),
    ]))
}

/// `work.finish`: a checkpoint, the verification if it has not run, and completion. A
/// refusal is the answer here, with what is still unproven beside it.
pub fn finish(
    plane: &mut Plane,
    task_id: &str,
    session: &str,
    summary: &[String],
) -> Result<Record> {
    let next = Some("complete the task");
    let marker = checkpoint(plane, task_id, session, "before_integration", summary, next)?;
    let mut verification = Value::Null;
    if state(plane, task_id)? == "CLAIMED" {
        let verified = verify(plane, task_id, session)?;
        verification = verified["verification"].clone();
        if verified["status"] != "PASS" {
            return Ok(record([
                ("status", "BLOCKED".into()),
                ("state", state(plane, task_id)?),
                ("code", "VERIFICATION_FAILED".into()),
                (
                    "reason",
                    "verification did not pass, so the task cannot complete".into(),
                ),
                ("outstanding", verified["outstanding"].clone()),
                ("checkpoint", marker["checkpoint"].clone()),
                ("verification", verification),
                ("completion", Value::Null),
            ]));
        }
    }
    let (code, reason) = match plane.complete(task_id, session) {
        Ok(completion) => {
            return Ok(record([
                ("status", "PASS".into()),
                ("state", state(plane, task_id)?),
                ("reason", "every requirement of completion is met".into()),
                ("outstanding", Vec::<Value>::new().into()),
                ("checkpoint", marker["checkpoint"].clone()),
                ("verification", verification),
                ("completion", completion.into()),
            ]));
        }
        Err(StoreError::Control(refusal)) => (refusal.code, refusal.message),
        // A git command that failed, which v2 raises as an error without a code.
        Err(StoreError::Io(error)) if error.kind() == ErrorKind::Other => {
            ("COMPLETION_REFUSED", error.to_string())
        }
        Err(error) => return Err(error),
    };
    let (task, _) = owned(&mut plane.store, task_id, session)?;
    Ok(record([
        ("status", "BLOCKED".into()),
        ("state", task["state"].clone()),
        ("code", code.into()),
        ("reason", reason.into()),
        ("outstanding", marker["outstanding"].clone()),
        ("checkpoint", marker["checkpoint"].clone()),
        ("verification", verification),
        ("completion", Value::Null),
    ]))
}

/// `work.next_ready`: the first task that can be claimed now.
pub fn next_ready(plane: &Plane) -> Result<Option<Record>> {
    for task in plane.store.list("task")? {
        if text(&task, "state")? == "READY"
            && plane.readiness(text(&task, "id")?)?["status"] == "READY"
        {
            return Ok(Some(task));
        }
    }
    Ok(None)
}
