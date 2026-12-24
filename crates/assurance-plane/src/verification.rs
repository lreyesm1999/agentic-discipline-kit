//! The parts of `verification.py` that decide whether proof is current. Running
//! verifiers and the obligation gate of `complete` are not here yet: they need the
//! assurance engine.

use crate::intelligence;
use crate::measure::{fingerprint, is_link, link_fingerprint, split_lines, validate_inputs};
use crate::plane::{Env, readiness, workspace_root};
use crate::record::{field, flag, integer, list, record, text, texts, version, with};
use adk_assurance::error::require;
use adk_assurance::evidence::{self, Artifact, BindingParts, Evidence, ProofInputs};
use adk_assurance::json::{digest, py_eq, truthy};
use adk_assurance::paths::{self, Change};
use adk_assurance_store::{Record, Result, Store, StoreError};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// The artefact of an evidence record, read only when it is a plain file.
pub fn artifact(env: &Env, id: &str) -> Result<Artifact> {
    let folder = env.directory.join("evidence");
    let path = folder.join(format!("{id}.json"));
    if is_link(&folder) || is_link(&path) {
        return Ok(Artifact::Linked);
    }
    if !path.is_file() {
        return Ok(Artifact::Missing);
    }
    Ok(Artifact::Present(std::fs::read(path)?))
}

/// The fields of an evidence record the pure predicates read.
fn row(evidence: &Record) -> Result<Evidence> {
    Ok(Evidence {
        id: text(evidence, "id")?.to_owned(),
        verifier: text(evidence, "verifier")?.to_owned(),
        result: text(evidence, "result")?.to_owned(),
        stale: truthy(field(evidence, "stale")?),
        run_consistent: evidence.get("run_consistent").map(truthy),
        binding: field(evidence, "binding")?.clone(),
        artifact_hash: text(evidence, "artifact_hash")?.to_owned(),
        exit_code: evidence.get("exit_code").cloned().unwrap_or(Value::Null),
        finished_at: field(evidence, "finished_at")?.clone(),
        acceptance: list(evidence, "acceptance")?
            .iter()
            .filter_map(Value::as_i64)
            .collect(),
        obligation_ids: match evidence.get("obligation_ids") {
            Some(_) => texts(evidence, "obligation_ids")?,
            None => Vec::new(),
        },
        obligation_bindings: evidence
            .get("obligation_bindings")
            .and_then(Value::as_object)
            .cloned(),
        evidence_class: evidence
            .get("evidence_class")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// `verification.fresh`.
pub fn fresh(env: &Env, evidence: &Record, current: &Value) -> Result<bool> {
    // The binding is compared first, so an artefact is only read when it can matter.
    if !py_eq(field(evidence, "binding")?, current) {
        return Ok(false);
    }
    let artifact = artifact(env, text(evidence, "id")?)?;
    Ok(evidence::fresh(&row(evidence)?, current, &artifact))
}

/// `verification.binding`: everything a task's proof depends on, measured now.
pub fn binding(env: &Env, store: &Store, task: &Record) -> Result<Value> {
    let mut inputs = texts(task, "scope")?;
    for verifier in list(task, "verification")? {
        match verifier.get("inputs").and_then(Value::as_array) {
            Some(paths) => inputs.extend(paths.iter().filter_map(Value::as_str).map(str::to_owned)),
            None => inputs.push(".".into()),
        }
    }
    let workspace = workspace_root(env, store, task)?;
    let policy = crate::plane::policy(store)?;
    let protected = texts(&policy, "protected_paths")?;
    validate_inputs(&workspace, &inputs)?;
    validate_inputs(&workspace, &protected)?;
    let requirements = texts(task, "requirements")?;
    let mut parts = BindingParts {
        files: fingerprint(&workspace, Some(&inputs))?,
        verification: field(task, "verification")?.clone(),
        acceptance: field(task, "acceptance")?.clone(),
        ..BindingParts::default()
    };
    for id in &requirements {
        let entity = store.get(id, Some("entity"))?;
        parts
            .requirements
            .insert(id.clone(), integer(&entity, "version")?.into());
    }
    for claim in store.list("claim")? {
        if requirements
            .iter()
            .any(|id| claim["subject"] == id.as_str())
            && matches!(text(&claim, "authority")?, "human" | "contract")
            && text(&claim, "disposition")? == "CANONICAL"
        {
            parts
                .canonical_constraints
                .insert(text(&claim, "id")?.to_owned(), claim["version"].clone());
        }
    }
    parts.protected_files = fingerprint(&workspace, Some(&protected))?;
    for id in texts(task, "dependencies")? {
        let dependency = store.get(&id, Some("task"))?;
        let proof = dependency
            .get("proof")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new()));
        parts.dependencies.insert(id, proof);
    }
    parts.policy = Value::Object(policy);
    if flag(task, "id") {
        let snapshot = intelligence::snapshot(&env.root, text(task, "id")?);
        if snapshot.is_present() {
            parts.intelligence = Some(match snapshot.binding {
                Some(binding) => binding.into(),
                None => digest(&snapshot.reasons.into()).into(),
            });
        }
    }
    Ok(evidence::binding(&parts))
}

/// `{**left, **right}`.
fn merged(mut left: Record, right: Record) -> Record {
    left.extend(right);
    left
}

/// `verification.changed_paths`: what changed since the task was claimed.
pub fn changed_paths(env: &Env, store: &Store, task: &Record) -> Result<Vec<String>> {
    let workspace = workspace_root(env, store, task)?;
    let now = merged(
        fingerprint(&workspace, None)?,
        link_fingerprint(&workspace)?,
    );
    let measured = |key: &str| task.get(key).and_then(Value::as_object).cloned();
    let initial = merged(
        measured("initial_files").unwrap_or_else(|| now.clone()),
        measured("initial_links").unwrap_or_default(),
    );
    let names: BTreeSet<&String> = initial.keys().chain(now.keys()).collect();
    Ok(names
        .into_iter()
        .filter(|name| initial.get(*name) != now.get(*name))
        .cloned()
        .collect())
}

/// `verification.check_changes`: the change stays inside the scope and the budget, and
/// touches no protected path.
pub fn check_changes(env: &Env, store: &Store, task: &Record) -> Result<()> {
    let workspace = workspace_root(env, store, task)?;
    let counts = task.get("initial_line_counts").and_then(Value::as_object);
    let mut changes = Vec::new();
    for name in changed_paths(env, store, task)? {
        let path = workspace.join(&name);
        let current_lines = if path.is_file() && !is_link(&path) {
            split_lines(&std::fs::read(&path)?)
        } else {
            0
        };
        let initial_lines = counts
            .and_then(|counts| counts.get(&name)?.as_u64())
            .unwrap_or(0);
        changes.push(Change {
            path: name,
            initial_lines,
            current_lines,
        });
    }
    let budget = |key: &str| {
        field(task, "budget")?
            .get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| crate::record::malformed(key))
    };
    paths::check_changes(
        &changes,
        &texts(task, "scope")?,
        &texts(&crate::plane::policy(store)?, "protected_paths")?,
        budget("max_files")?,
        budget("max_lines")?,
    )?;
    Ok(())
}

fn evidence_of(store: &Store, task_id: &str) -> Result<Vec<Record>> {
    let mut rows = store.list("evidence")?;
    rows.retain(|evidence| evidence.get("task_id").and_then(Value::as_str) == Some(task_id));
    Ok(rows)
}

fn verifier_digests(task: &Record) -> Result<Vec<String>> {
    Ok(list(task, "verification")?.iter().map(digest).collect())
}

/// `verification.completion_proof`: the ids of the evidence that proves the task now.
pub fn completion_proof(env: &Env, store: &Store, task: &Record) -> Result<Vec<String>> {
    let id = text(task, "id")?;
    let readiness_blocked = readiness(env, store, id)?["status"] == "BLOCKED";
    require(
        !readiness_blocked,
        "NOT_READY",
        "Dependencies, knowledge, permissions or decisions are blocked",
    )?;
    let current = binding(env, store, task)?;
    let rows = evidence_of(store, id)?
        .iter()
        .map(row)
        .collect::<Result<Vec<_>>>()?;
    let mut artifacts = HashMap::new();
    for evidence in &rows {
        artifacts.insert(evidence.id.clone(), artifact(env, &evidence.id)?);
    }
    let read = |id: &str| artifacts.get(id).cloned().unwrap_or(Artifact::Missing);
    let proof = evidence::completion_proof(&ProofInputs {
        readiness_blocked,
        binding: Ok(current),
        verifiers: &verifier_digests(task)?,
        evidence: &rows,
        artifacts: &read,
        changes: Ok(()),
    })?
    .into_iter()
    .map(|evidence| evidence.id.clone())
    .collect();
    // Measured last, as in v2, so a missing or stale proof is the refusal reported.
    check_changes(env, store, task)?;
    Ok(proof)
}

/// `verification.proof_current`: live proof, through every dependency.
pub fn proof_current(env: &Env, store: &Store, task: &Record) -> Result<bool> {
    current_through(env, store, task, &BTreeSet::new())
}

fn current_through(
    env: &Env,
    store: &Store,
    task: &Record,
    seen: &BTreeSet<String>,
) -> Result<bool> {
    let id = text(task, "id")?;
    if seen.contains(id) || text(task, "state")? != "COMPLETED" {
        return Ok(false);
    }
    let mut visited = seen.clone();
    visited.insert(id.to_owned());
    let requirements = list(task, "requirements")?;
    for claim in store.list("claim")? {
        if requirements.contains(field(&claim, "subject")?)
            && text(&claim, "disposition")? == "CONFLICTING"
        {
            return Ok(false);
        }
    }
    match proof_holds(env, store, task, &visited) {
        // `except (ControlError, OSError)`: what cannot be read proves nothing.
        Err(StoreError::Control(_) | StoreError::Io(_)) => Ok(false),
        answer => answer,
    }
}

fn proof_holds(
    env: &Env,
    store: &Store,
    task: &Record,
    visited: &BTreeSet<String>,
) -> Result<bool> {
    let current = binding(env, store, task)?;
    let mut proof = Vec::new();
    if task.contains_key("proof") {
        for id in texts(task, "proof")? {
            proof.push(store.get(&id, Some("evidence"))?);
        }
    }
    let proven: BTreeSet<&str> = proof
        .iter()
        .map(|evidence| text(evidence, "verifier"))
        .collect::<Result<_>>()?;
    let digests = verifier_digests(task)?;
    if proven != digests.iter().map(String::as_str).collect() {
        return Ok(false);
    }
    for evidence in &proof {
        if text(evidence, "result")? != "PASS"
            || flag(evidence, "stale")
            || !fresh(env, evidence, &current)?
        {
            return Ok(false);
        }
    }
    for id in texts(task, "requirements")? {
        let entity = store.get(&id, Some("entity"))?;
        if text(&entity, "lifecycle")? != "ACTIVE" || flag(&entity, "stale") {
            return Ok(false);
        }
    }
    for id in texts(task, "dependencies")? {
        if !current_through(env, store, &store.get(&id, Some("task"))?, visited)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `verification.invalidate`: mark what is no longer current, and say which evidence.
pub fn invalidate(env: &Env, store: &mut Store) -> Result<Record> {
    let mut invalidated: Vec<Value> = Vec::new();
    let mut grouped: HashMap<String, Vec<Record>> = HashMap::new();
    for evidence in store.list("evidence")? {
        grouped
            .entry(text(&evidence, "task_id")?.to_owned())
            .or_default()
            .push(evidence);
    }
    for task in store.list("task")? {
        let Some(rows) = grouped.get(text(&task, "id")?) else {
            continue;
        };
        let current = match binding(env, store, &task) {
            Ok(current) => current,
            Err(StoreError::Control(_) | StoreError::Io(_)) => Value::Object(Record::new()),
            Err(error) => return Err(error),
        };
        store.transaction(|store| {
            for evidence in rows {
                if !flag(evidence, "stale") && !fresh(env, evidence, &current)? {
                    store.put(
                        "evidence",
                        &with(evidence, [("stale", true.into())]),
                        Some(version(evidence)?),
                        "local",
                    )?;
                    invalidated.push(evidence["id"].clone());
                }
            }
            if text(&task, "state")? == "COMPLETED" && !proof_current(env, store, &task)? {
                store.put(
                    "task",
                    &with(&task, [("state", "NEEDS_REVALIDATION".into())]),
                    Some(version(&task)?),
                    "local",
                )?;
            }
            Ok(())
        })?;
    }
    store.transaction(|store| {
        for claim in store.list("claim")? {
            if text(&claim, "disposition")? != "CANONICAL" {
                continue;
            }
            let subject = store.get(text(&claim, "subject")?, Some("entity"))?;
            let mut stale = text(&subject, "lifecycle")? != "ACTIVE" || flag(&subject, "stale");
            if !stale && claim.contains_key("evidence_refs") {
                for id in texts(&claim, "evidence_refs")? {
                    stale = stale || flag(&store.get(&id, Some("evidence"))?, "stale");
                }
            }
            if stale {
                store.bump()?;
                store.put(
                    "claim",
                    &with(&claim, [("disposition", "STALE".into())]),
                    Some(version(&claim)?),
                    "local",
                )?;
            }
        }
        Ok(())
    })?;
    Ok(record([("invalidated", invalidated.into())]))
}
