//! `verification.py`: run approved verifiers, and bind completion to proof that is current
//! and untampered.

use crate::assurance::compiler::Phase;
use crate::assurance::decision::mandatory_debt;
use crate::assurance::registry::Registry;
use crate::assurance::resolver::{obligation_binding, obligations_for};
use crate::assurance::service::{compile_plan, enabled};
use crate::gate::GateResult;
use crate::host::Host;
use crate::measure::{fingerprint, is_link, link_fingerprint, split_lines, validate_inputs};
use crate::plane::{Env, latest, owned, readiness, workspace_root};
use crate::record::{field, flag, integer, list, record, text, texts, version, with};
use crate::{intelligence, points, workspaces};
use adk_assurance::error::require;
use adk_assurance::evidence::{self, Artifact, BindingParts, Evidence, ProofInputs};
use adk_assurance::json::{digest, encode, py_eq, sha256_hex, truthy};
use adk_assurance::paths::{self, Change};
use adk_assurance::secrets::redact;
use adk_assurance_store::{Record, Result, Store, StoreError};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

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
pub(crate) fn row(evidence: &Record) -> Result<Evidence> {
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

pub(crate) fn evidence_of(store: &Store, task_id: &str) -> Result<Vec<Record>> {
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

/// Runs one approved command in a folder for at most so many seconds.
pub type Gate = dyn FnMut(&[String], &Path, f64) -> GateResult + Send;

/// Writes an evidence artefact, readable by its owner only.
pub(crate) fn write_artifact(env: &Env, id: &str, content: &str) -> Result<()> {
    let folder = env.directory.join("evidence");
    require(
        !is_link(&folder),
        "INVALID_PATH",
        "Evidence directory must not be a symlink",
    )?;
    if !folder.is_dir() {
        std::fs::create_dir(&folder)?;
        owner_only(&folder, 0o700)?;
    }
    let path = folder.join(format!("{id}.json"));
    std::fs::write(&path, content)?;
    owner_only(&path, 0o600)
}

#[cfg(unix)]
fn owner_only(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn owner_only(_: &Path, _: u32) -> Result<()> {
    Ok(())
}

/// The obligations a verifier runs for, and each one's own binding.
#[derive(Default)]
struct Stamp {
    ids: Vec<String>,
    bindings: Record,
}

/// `assurance_stamps`: measured before the run, so the run cannot choose them.
fn assurance_stamps(env: &Env, store: &Store, task: &Record) -> Result<BTreeMap<String, Stamp>> {
    let mut stamps: BTreeMap<String, Stamp> = BTreeMap::new();
    if !enabled(store) {
        return Ok(stamps);
    }
    for obligation in obligations_for(store, text(task, "id")?)? {
        let scoped = match obligation_binding(env, store, task, &obligation) {
            Err(StoreError::Control(_) | StoreError::Io(_)) => continue,
            scoped => scoped?,
        };
        for verifier in texts(&obligation, "required_verifiers")? {
            let id = text(&obligation, "id")?.to_owned();
            let stamp = stamps.entry(verifier).or_default();
            stamp.ids.push(id.clone());
            stamp.bindings.insert(id, scoped.clone());
        }
    }
    Ok(stamps)
}

/// How a judgment verdict is named, so it is never read as a deterministic one.
fn judgment(status: &str) -> Result<&'static str> {
    match status {
        "PASS" => Ok("NO_COUNTEREXAMPLE_FOUND"),
        "FAIL" => Ok("COUNTEREXAMPLE_FOUND"),
        "BLOCKED" => Ok("INCONCLUSIVE"),
        // v2 fails here too: its table has no name for a run that reached no verdict.
        other => Err(crate::record::malformed(format!("judgment {other}"))),
    }
}

/// A verification in progress: what `verify` fixed before running anything.
struct Run<'a> {
    env: &'a Env,
    task: &'a Record,
    lease: Record,
    id: String,
    before: Value,
    stamps: BTreeMap<String, Stamp>,
    registry: Registry,
}

/// `verification.verify`: run the selected verifiers under the caller's lease.
pub fn verify(
    env: &Env,
    store: &mut Store,
    gate: &mut Gate,
    task_id: &str,
    session: &str,
    specs: Option<&BTreeSet<String>>,
) -> Result<Record> {
    let (task, lease) = owned(store, task_id, session)?;
    let mut selected = list(&task, "verification")?.to_vec();
    selected.retain(|verifier| specs.is_none_or(|specs| specs.contains(&digest(verifier))));
    require(
        !selected.is_empty(),
        "NO_VERIFIER_SELECTED",
        "No declared verifier matches the requested proof",
    )?;
    require(
        matches!(
            text(&task, "state")?,
            "CLAIMED" | "RUNNING" | "VERIFYING" | "FAILED"
        ),
        "INVALID_TRANSITION",
        "Task cannot be verified in this state",
    )?;
    require(
        readiness(env, store, task_id)?["status"] != "BLOCKED",
        "NOT_READY",
        "Readiness blockers prevent verification",
    )?;
    require(
        !crate::assurance::model::retries_exhausted(&task)?,
        "BUDGET_EXCEEDED",
        "Retry budget exhausted; checkpoint and review",
    )?;
    let idle = |task: &Record| {
        require(
            !flag(task, "active_run"),
            "VERIFICATION_BUSY",
            "A verifier is already running",
        )
    };
    idle(&task)?;
    require(
        !is_link(&env.directory.join("evidence")),
        "INVALID_PATH",
        "Evidence directory must not be a symlink",
    )?;
    let before = binding(env, store, &task)?;
    let stamps = assurance_stamps(env, store, &task)?;
    let registry = Registry::of(store)?;
    check_changes(env, store, &task)?;
    let run = Run {
        env,
        task: &task,
        id: store.uid("RUN")?,
        lease,
        before,
        stamps,
        registry,
    };
    let used = number(&task, "runtime_used");
    let limit = field(&task, "budget")?["max_runtime"].as_f64();
    let limit = limit.ok_or_else(|| crate::record::malformed("max_runtime"))?;
    store.transaction(|store| {
        let (current, lease) = owned(store, task_id, session)?;
        let deadline = store.now() + limit - used + 30.0;
        let held = field(&lease, "expires_at")?.clone();
        let expires = if held.as_f64().is_some_and(|held| held >= deadline) {
            held
        } else {
            deadline.into()
        };
        store.put(
            "lease",
            &with(&lease, [("expires_at", expires)]),
            Some(version(&lease)?),
            "local",
        )?;
        idle(&current)?;
        store.put(
            "task",
            &with(
                &current,
                [
                    ("state", "RUNNING".into()),
                    ("active_run", run.id.clone().into()),
                    ("active_run_deadline", deadline.into()),
                    ("attempts", (integer(&current, "attempts")? + 1).into()),
                ],
            ),
            Some(version(&current)?),
            text(&run.lease, "agent_id")?,
        )
    })?;
    let mut runtime = used;
    let outcome = run.execute(store, gate, &selected, limit, &mut runtime);
    let passed = outcome.as_ref().is_ok_and(|evidence| {
        evidence
            .iter()
            .all(|record| record["result"] == "PASS" && !flag(record, "stale"))
    });
    // Whatever happened, the task does not stay marked as running.
    store.transaction(|store| {
        let current = store.get(task_id, Some("task"))?;
        if current.get("active_run").and_then(Value::as_str) == Some(run.id.as_str()) {
            let state = if passed { "VERIFYING" } else { "FAILED" };
            store.put(
                "task",
                &with(
                    &current,
                    [
                        ("active_run", Value::Null),
                        ("state", state.into()),
                        ("runtime_used", runtime.into()),
                    ],
                ),
                Some(version(&current)?),
                text(&run.lease, "agent_id")?,
            )?;
        }
        Ok(())
    })?;
    Ok(record([
        ("task_id", task_id.into()),
        ("status", if passed { "PASS" } else { "FAIL" }.into()),
        ("evidence", outcome?.into()),
    ]))
}

fn number(record: &Record, key: &str) -> f64 {
    record.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

impl Run<'_> {
    fn execute(
        &self,
        store: &mut Store,
        gate: &mut Gate,
        selected: &[Value],
        limit: f64,
        runtime: &mut f64,
    ) -> Result<Vec<Record>> {
        let workspace = workspace_root(self.env, store, self.task)?;
        let mut results = Vec::new();
        for verifier in selected {
            let remaining = limit - *runtime;
            require(
                remaining > 0.0,
                "BUDGET_EXCEEDED",
                "Runtime budget exhausted",
            )?;
            let verifier = verifier
                .as_object()
                .ok_or_else(|| crate::record::malformed("verifier"))?;
            let started = store.now();
            let result = gate(&texts(verifier, "command")?, &workspace, remaining);
            *runtime += result.duration_seconds;
            results.push(self.record(store, verifier, &result, started)?);
        }
        check_changes(self.env, store, self.task)?;
        Ok(results)
    }

    /// Writes the artefact of one execution, then the evidence that points at it.
    fn record(
        &self,
        store: &mut Store,
        verifier: &Record,
        result: &GateResult,
        started: f64,
    ) -> Result<Record> {
        let command = field(verifier, "command")?;
        let finished = store.now();
        let output = record([
            ("tool", command[0].clone()),
            ("command", command.clone()),
            ("exit_code", result.exit_code.into()),
            ("result", result.status.into()),
            ("started_at", started.into()),
            ("finished_at", finished.into()),
            ("stdout", redact(&result.stdout).into()),
            ("stderr", redact(&result.stderr).into()),
            ("error", redact(&result.error).into()),
        ]);
        let output = encode(&output.into());
        let id = store.uid("EVD")?;
        write_artifact(self.env, &id, &output)?;
        let consistent = self.before == binding(self.env, store, self.task)?;
        let kind = text(verifier, "kind")?;
        let hash = digest(&Value::Object(verifier.clone()));
        let none = Stamp::default();
        let stamp = self.stamps.get(&hash).unwrap_or(&none);
        let class = self.registry.get(kind)?.evidence_class;
        store.transaction(|store| {
            let lease = store.get(text(&self.lease, "id")?, Some("lease"))?;
            let held =
                text(&lease, "state")? == "ACTIVE" && number(&lease, "expires_at") > store.now();
            let mut evidence = record([
                ("id", id.clone().into()),
                ("task_id", field(self.task, "id")?.clone()),
                ("kind", kind.into()),
                ("verifier", hash.clone().into()),
                ("acceptance", field(verifier, "acceptance")?.clone()),
                ("run_id", self.id.clone().into()),
                ("obligation_ids", stamp.ids.clone().into()),
                ("obligation_bindings", stamp.bindings.clone().into()),
                ("evidence_class", class.clone().into()),
            ]);
            if class == "AGENT_JUDGMENT" {
                evidence.insert("judgment".into(), judgment(result.status)?.into());
            }
            // Outside a valid lease, or without a verdict, a run proves nothing.
            let verdict = if result.status == "ERROR" || !held {
                "BLOCKED"
            } else {
                result.status
            };
            let evidence = with(
                &evidence,
                [
                    ("run_consistent", consistent.into()),
                    ("result", verdict.into()),
                    ("exit_code", result.exit_code.into()),
                    ("command", command.clone()),
                    ("binding", self.before.clone()),
                    ("knowledge_version", store.knowledge_version()?.into()),
                    ("artifact_hash", sha256_hex(output.as_bytes()).into()),
                    (
                        "artifact_ref",
                        format!(".agentic/control/evidence/{id}.json").into(),
                    ),
                    ("started_at", started.into()),
                    ("finished_at", finished.into()),
                    ("stale", (!consistent).into()),
                ],
            );
            store.put("evidence", &evidence, None, text(&self.lease, "agent_id")?)
        })
    }
}

fn verifying(task: &Record) -> Result<()> {
    require(
        text(task, "state")? == "VERIFYING",
        "INVALID_TRANSITION",
        "Only a verified task can complete",
    )?;
    Ok(())
}

/// What a refusal adds when it is the risk of the files that changed that lets no claim wait.
fn why_none_waits(measured: Option<&str>) -> String {
    match measured {
        Some(risk @ ("HIGH" | "CRITICAL")) => format!(
            ". The files that changed are of {risk} risk, and no claim of such work may stay \
             pending: prove each one, or ask the owner"
        ),
        _ => String::new(),
    }
}

/// `verification.complete`. The obligations are derived from the real change right here, so
/// no task completes without them.
pub fn complete(
    env: &Env,
    store: &mut Store,
    host: Option<&dyn Host>,
    task_id: &str,
    session: &str,
) -> Result<Record> {
    let (task, _) = owned(store, task_id, session)?;
    verifying(&task)?;
    completion_proof(env, store, &task)?;
    let mut pending = Vec::new();
    if enabled(store) {
        let plan = compile_plan(env, store, task_id, Phase::Reconciled)?;
        let changed = texts(&plan, "observed_paths")?;
        let said = texts(&plan, "signals")?;
        let measured = host
            .map(|host| host.assess_risk(&changed, &said))
            .transpose()?;
        let measured = measured.as_ref().map(|risk| risk.level.as_str());
        let owed = mandatory_debt(env, store, &store.get(task_id, None)?, measured)?;
        pending = owed.pending;
        let named: Vec<String> = owed
            .blocking
            .iter()
            .map(|(id, status)| format!("{id} {status}"))
            .collect();
        let why = why_none_waits(measured);
        require(
            named.is_empty(),
            "PROOF_DEBT",
            &format!(
                "Mandatory proof obligations are unresolved: {}{why}",
                named.join("; ")
            ),
        )?;
    }
    let standing = points::settled(env, store, &task)?;
    store.transaction(|store| {
        let (task, lease) = owned(store, task_id, session)?;
        verifying(&task)?;
        let proof = completion_proof(env, store, &task)?;
        let mut checkpoints = store.list("checkpoint")?;
        checkpoints.retain(|c| c.get("task_id").and_then(Value::as_str) == Some(task_id));
        let last = latest(checkpoints, |c| c["payload"]["timestamp"].clone());
        require(
            last.is_some(),
            "CHECKPOINT_REQUIRED",
            "Checkpoint before completion",
        )?;
        let last = last.unwrap_or_default();
        require(
            digest(field(&last, "payload")?) == text(&last, "content_hash")?,
            "CHECKPOINT_CORRUPT",
            "Checkpoint content does not match its hash",
        )?;
        require(
            !flag(&task, "workspace_id") || workspaces::integrated(env, store, &task)?,
            "INTEGRATION_REQUIRED",
            "Workspace changes need a current integration gate",
        )?;
        store.put(
            "lease",
            &with(&lease, [("state", "RELEASED".into())]),
            Some(version(&lease)?),
            "local",
        )?;
        let now = store.now();
        let mut completed = with(
            &task,
            [
                ("state", "COMPLETED".into()),
                ("completed_at", now.into()),
                ("proof", proof.into()),
            ],
        );
        let actor = text(&lease, "agent_id")?;
        if !pending.is_empty() {
            completed.insert("pending_proof".into(), pending.clone().into());
            let event = record([("task", task_id.into()), ("pending_proof", pending.into())]);
            store.event(actor, "task.completed_with_pending_proof", &event)?;
        }
        for (key, points) in [
            ("untested_points", &standing.untested),
            ("points_true_before", &standing.before),
        ] {
            if !points.is_empty() {
                completed.insert(key.into(), points.clone().into());
            }
        }
        store.put("task", &completed, Some(version(&task)?), actor)
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn artefacts_are_private_and_never_read_through_a_link() {
        let root = std::env::temp_dir().join(format!("adk-artefact-{}", std::process::id()));
        let (real, linked) = (root.join("real"), root.join("linked"));
        std::fs::create_dir_all(&real).unwrap();
        std::fs::create_dir_all(&linked).unwrap();
        let env = |directory: &Path| Env {
            root: root.clone(),
            directory: directory.to_path_buf(),
        };
        write_artifact(&env(&real), "one", "{}").unwrap();
        let folder = real.join("evidence");
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(&folder.join("one.json")), 0o600);
        symlink(folder.join("one.json"), folder.join("two.json")).unwrap();
        symlink(&folder, linked.join("evidence")).unwrap();
        let found = |directory: &Path, id: &str| artifact(&env(directory), id).unwrap();
        assert_eq!(found(&real, "one"), Artifact::Present(b"{}".to_vec()));
        assert_eq!(found(&real, "two"), Artifact::Linked);
        assert_eq!(found(&linked, "one"), Artifact::Linked);
        assert_eq!(found(&real, "three"), Artifact::Missing);
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod refusals {
    use super::why_none_waits;

    #[test]
    fn a_refusal_names_the_risk_that_causes_it() {
        for risk in ["HIGH", "CRITICAL"] {
            assert!(why_none_waits(Some(risk)).contains(&format!("of {risk} risk")));
        }
        for risk in [None, Some("LOW"), Some("STANDARD")] {
            assert_eq!(why_none_waits(risk), "");
        }
    }
}
