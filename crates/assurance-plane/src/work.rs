//! `work.py` for a task that is already claimed: measured checkpoints, verification and
//! completion that explains its refusals. `start` turns a request into a task.

use crate::assurance::compiler::Phase;
use crate::assurance::resolver::obligations_for;
use crate::assurance::{needs, service};
use crate::measure::files;
use crate::plane::{Plane, latest, of_task, owned, parallel_safety, policy, workspace_root};
use crate::points;
use crate::record::{field, flag, list, record, text, texts, with};
use crate::verification::changed_paths;
use crate::{Record, Result, Store, StoreError};
use adk_assurance::error::require;
use adk_assurance::json::{py_number_cmp, py_str, py_strip};
use adk_assurance::paths::{in_scope, relative_path};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::BTreeSet;
use std::path::Path;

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
        let (mut planned, mut claims) = (false, Vec::new());
        for report in list(&debt, "tasks")? {
            planned = planned || report["obligations"] != 0;
            let entries = report["outstanding"].as_array();
            claims.extend(entries.into_iter().flatten().map(|e| e["claim"].clone()));
        }
        if planned {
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
    plane.keep(task_id, session)?;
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
        (Some(action), _) => action.to_owned(),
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

/// `contracts.REQUEST_NOTE`: how the context of a task says that it comes from a request.
pub(crate) const REQUEST_NOTE: &str = "request digest ";
const TEST_FOLDERS: [&str; 4] = ["test", "tests", "__tests__", "spec"];

/// `work._is_test`: a file that only checks others, by where it is or how it is called.
pub(crate) fn is_test(path: &str) -> bool {
    let path = path.to_lowercase();
    let mut folders: Vec<&str> = path.split('/').collect();
    let name = folders.pop().unwrap_or_default();
    let stem = name.split('.').next().unwrap_or_default();
    folders.iter().any(|folder| TEST_FOLDERS.contains(folder))
        || stem.starts_with("test_")
        || stem.ends_with("_test")
        || name.contains(".test.")
        || name.contains(".spec.")
}

/// `work._protected`: which of these paths are protected contracts, or inside one.
pub(crate) fn protected_among(store: &Store, paths: &[String]) -> Result<Vec<String>> {
    let protected = texts(&policy(store)?, "protected_paths")?;
    let inside = |path: &str, item: &str| {
        let below = path.strip_prefix(item.trim_end_matches('/'));
        path == item || below.is_some_and(|rest| rest.starts_with('/'))
    };
    let mut found = paths.to_vec();
    found.retain(|path| protected.iter().any(|item| inside(path, item)));
    found.sort();
    Ok(found)
}

/// How many files a path in the scope lets the task change: `file` when it is one, and for a
/// directory twice what it has, which leaves place for new ones.
pub(crate) fn room(root: &Path, path: &str, file: usize) -> usize {
    if root.join(path).is_dir() {
        (files(root, Some(&[path.to_owned()])).len() * 2).max(4)
    } else {
        file
    }
}

/// Being worked on: claimed, or claimed and with a check that failed.
fn in_progress(task: &Record) -> bool {
    matches!(task["state"].as_str(), Some("CLAIMED" | "FAILED"))
}

/// `work.widen`: more paths for a claimed task, with the reason on record. A protected
/// contract cannot be added, and neither can what another agent is working on.
pub fn widen(
    plane: &mut Plane,
    task_id: &str,
    session: &str,
    paths: &[String],
    reason: &str,
) -> Result<Record> {
    let reason = py_strip(reason);
    require(
        !reason.is_empty(),
        "REASON_REQUIRED",
        "Say why the task needs these paths",
    )?;
    let mut wanted = BTreeSet::new();
    for path in paths {
        wanted.insert(relative_path(path)?);
    }
    require(
        !wanted.is_empty() && !wanted.contains("."),
        "INVALID_PATH",
        "Name the files or directories to add",
    )?;
    plane.keep(task_id, session)?;
    let (added, task) = plane.store.transaction(|store| {
        let (task, lease) = owned(store, task_id, session)?;
        require(
            in_progress(&task) && !flag(&task, "active_run"),
            "INVALID_TRANSITION",
            "Only the scope of a task that is being worked on can be widened",
        )?;
        let wanted: Vec<String> = wanted.into_iter().collect();
        let refused = protected_among(store, &wanted)?;
        require(
            refused.is_empty(),
            "PROTECTED_CHANGE",
            &format!(
                "Protected contracts cannot be added: {}",
                refused.join(", ")
            ),
        )?;
        let mut scope = texts(&task, "scope")?;
        let added: Vec<String> = wanted
            .iter()
            .filter(|path| !in_scope(path, &scope))
            .cloned()
            .collect();
        if added.is_empty() {
            return Ok((added, task));
        }
        scope.extend(added.iter().cloned());
        let mut budget = field(&task, "budget")?.clone();
        let workspace = workspace_root(&plane.env, store, &task)?;
        let more: usize = added.iter().map(|path| room(&workspace, path, 1)).sum();
        let files = budget["max_files"].as_u64().unwrap_or_default();
        budget["max_files"] = (files + more as u64).into();
        let entry = record([("paths", added.clone().into()), ("reason", reason.into())]);
        let mut changes = match task.get("scope_changes") {
            Some(_) => list(&task, "scope_changes")?.to_vec(),
            None => Vec::new(),
        };
        changes.push(entry.clone().into());
        let widened = with(
            &task,
            [
                ("scope", scope.into()),
                ("budget", budget),
                ("scope_changes", changes.into()),
            ],
        );
        for active in store.list("lease")? {
            if active["state"] == "ACTIVE" && active["task_id"] != task_id {
                let other = store.get(text(&active, "task_id")?, Some("task"))?;
                require(
                    parallel_safety(&widened, &other)?["status"] == "SAFE_PARALLEL",
                    "PARALLEL_CONFLICT",
                    "Another agent is working on these paths",
                )?;
            }
        }
        let actor = text(&lease, "agent_id")?;
        let version = task["version"].as_i64();
        let stored = store.put("task", &widened, version, actor)?;
        let event = record([
            ("task", task_id.into()),
            ("paths", entry["paths"].clone()),
            ("reason", entry["reason"].clone()),
        ]);
        store.event(actor, "work.widen", &event)?;
        Ok((added, stored))
    })?;
    // What has to be proven speaks of the scope, so evidence for the old one would be stale.
    if !added.is_empty()
        && service::enabled(&plane.store)
        && !obligations_for(&plane.store, task_id)?.is_empty()
    {
        service::compile_plan(&plane.env, &mut plane.store, task_id, Phase::Initial)?;
    }
    Ok(record([
        ("status", "PASS".into()),
        ("added", added.into()),
        ("scope", task["scope"].clone()),
        ("budget", task["budget"].clone()),
    ]))
}

/// `work._admit_new_files`: the tests and the neighbours that a derived task has created.
/// A contract that somebody wrote is left as it is, and so is a file that already existed.
fn admit_new_files(plane: &mut Plane, task_id: &str, session: &str) -> Result<()> {
    let (task, _) = owned(&mut plane.store, task_id, session)?;
    let derived = |note: &String| note.starts_with(REQUEST_NOTE);
    if !texts(&task, "context")?.iter().any(derived) {
        return Ok(());
    }
    let existed = |path: &str| {
        ["initial_files", "initial_links"].iter().any(|key| {
            task.get(*key)
                .is_some_and(|known| known.get(path).is_some())
        })
    };
    let scope = texts(&task, "scope")?;
    let folder = |path: &str| {
        path.rsplit_once('/')
            .map_or("", |(folder, _)| folder)
            .to_owned()
    };
    let mut homes: BTreeSet<String> = scope
        .iter()
        .filter(|path| existed(path))
        .map(|path| folder(path))
        .collect();
    homes.remove("");
    let mut created = changed_paths(&plane.env, &plane.store, &task)?;
    created.retain(|path| {
        !existed(path)
            && !in_scope(path, &scope)
            && (is_test(path) || homes.contains(&folder(path)))
    });
    let protected = protected_among(&plane.store, &created)?;
    created.retain(|path| !protected.contains(path));
    if !created.is_empty() {
        let reason = "new files beside the scope, or tests of it";
        widen(plane, task_id, session, &created, reason)?;
    }
    Ok(())
}

/// `work.verify`: the declared verifiers, and what remains unproven after them.
pub fn verify(plane: &mut Plane, task_id: &str, session: &str) -> Result<Record> {
    plane.keep(task_id, session)?;
    if in_progress(&plane.store.get(task_id, None)?) {
        admit_new_files(plane, task_id, session)?;
    }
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
    // Before the verifiers, because the tests that are missing change the files they look at.
    let missing = points::standing(&plane.store, task_id)?.missing;
    if !missing.is_empty() {
        let next = "agentic work prove --point <number>=<test> for each one, or --untested \
                    <number> --why <reason> when no test can show it";
        return Ok(record([
            ("status", "BLOCKED".into()),
            ("state", state(plane, task_id)?),
            ("code", "POINTS_UNPROVEN".into()),
            ("reason", points::told(&missing)?.into()),
            ("next", next.into()),
            ("points", missing.into()),
            ("outstanding", marker["outstanding"].clone()),
            ("checkpoint", marker["checkpoint"].clone()),
            ("verification", Value::Null),
            ("completion", Value::Null),
        ]));
    }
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
    let broken = points::refresh(plane, task_id, session)?;
    if !broken.is_empty() {
        return Ok(record([
            ("status", "BLOCKED".into()),
            ("state", state(plane, task_id)?),
            ("code", "POINTS_FAILED".into()),
            (
                "reason",
                "the tests of these points passed before and do not pass now".into(),
            ),
            ("points", broken.into()),
            ("outstanding", marker["outstanding"].clone()),
            ("checkpoint", marker["checkpoint"].clone()),
            ("verification", verification),
            ("completion", Value::Null),
        ]));
    }
    let (code, reason) = match plane.complete(task_id, session) {
        Ok(completion) => {
            let pending = completion.get("pending_proof").and_then(Value::as_array);
            let pending = pending.cloned().unwrap_or_default();
            let reason = if pending.is_empty() {
                "every requirement of completion is met"
            } else {
                "the task is complete, and nothing in this project can prove the claims in \
                 `outstanding`: tell the user which they are"
            };
            let mut reason = reason.to_owned();
            for (key, what) in [
                (
                    "untested_points",
                    "no test shows these points of the request",
                ),
                (
                    "points_true_before",
                    "the tests of these points passed before the change too",
                ),
            ] {
                if completion.contains_key(key) {
                    let points: Vec<String> = list(&completion, key)?
                        .iter()
                        .map(|point| py_str(&point["point"]))
                        .collect();
                    reason += &format!(". Tell the user that {what}: {}", points.join(", "));
                }
            }
            return Ok(record([
                ("status", "PASS".into()),
                ("state", state(plane, task_id)?),
                ("reason", reason.into()),
                ("outstanding", pending.into()),
                ("checkpoint", marker["checkpoint"].clone()),
                ("verification", verification),
                ("completion", completion.into()),
            ]));
        }
        Err(StoreError::Control(refusal)) => (refusal.code, refusal.message),
        Err(error) => return Err(error),
    };
    let (task, _) = owned(&mut plane.store, task_id, session)?;
    let mut refusal = record([
        ("status", "BLOCKED".into()),
        ("state", task["state"].clone()),
        ("code", code.into()),
        ("reason", reason.into()),
        ("outstanding", marker["outstanding"].clone()),
        ("checkpoint", marker["checkpoint"].clone()),
        ("verification", verification),
        ("completion", Value::Null),
    ]);
    if code == "PROOF_DEBT" {
        let needs = needs::of(&plane.env, &plane.store, &task)?;
        // Why none of them may stay pending is said after their identifiers.
        let said = text(&refusal, "reason")?;
        let risk = said
            .find(". The files that changed")
            .map_or("", |at| &said[at..]);
        let reason = needs::told(&needs)? + risk;
        refusal.insert("reason".into(), reason.into());
        refusal.insert("needs".into(), needs.into());
    }
    Ok(refusal)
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

#[cfg(test)]
mod tests {
    use super::room;

    #[test]
    fn a_folder_has_room_for_twice_its_files() {
        let root = std::env::temp_dir().join(format!("adk-plane-room-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (folder, count) in [("few", 1), ("some", 5)] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            for number in 0..count {
                std::fs::write(root.join(folder).join(format!("{number}.py")), "").unwrap();
            }
        }
        assert_eq!(room(&root, "some", 1), 10);
        assert_eq!(room(&root, "few", 1), 4);
        assert_eq!(room(&root, "some/0.py", 1), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
