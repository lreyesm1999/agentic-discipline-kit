//! `service.py`: the assurance operations the command line and MCP share.

use super::compiler::{Phase, compile_obligations};
use super::decision::decide;
use super::model::{
    contraction, criteria, depth, is_obligation, monotonic, obligation_contract, origin,
    plan_digest, resolved,
};
use super::planner;
use super::registry::{Registry, descriptor_contract, normalized};
use super::resolver::{Debt, Proofs, obligation_binding, obligations_for, resolve, resolve_all};
use crate::plane::{Env, latest};
use crate::record::{field, flag, malformed, record, text, texts, version, with};
use crate::verification::{self, Gate, binding, evidence_of, write_artifact};
use adk_assurance::error::require;
use adk_assurance::evidence::Resolution;
use adk_assurance::json::{encode, py_blank, py_eq, sha256_hex};
use adk_assurance::paths::suffix;
use adk_assurance_store::{Record, Result, Store, StoreError};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The engine governs a project only once its state was migrated.
pub fn enabled(store: &Store) -> bool {
    store.schema_version() >= 2
}

fn require_enabled(store: &Store) -> Result<()> {
    require(
        enabled(store),
        "ASSURANCE_DISABLED",
        "Run 'agentic assurance migrate' to enable the assurance engine for this project",
    )?;
    Ok(())
}

fn is(item: &Record, key: &str, value: &str) -> bool {
    item.get(key).and_then(Value::as_str) == Some(value)
}

fn ids(records: &[Record]) -> Vec<String> {
    let mut ids: Vec<String> = records
        .iter()
        .filter_map(|record| record.get("id")?.as_str())
        .map(str::to_owned)
        .collect();
    ids.sort();
    ids
}

pub fn register_verifier(store: &mut Store, descriptor: &Record) -> Result<Record> {
    require_enabled(store)?;
    descriptor_contract(descriptor)?;
    let entry = normalized(descriptor)?;
    let existing = store
        .list("verifier_capability")?
        .into_iter()
        .find(|known| known["id"] == entry["id"]);
    let expected = existing.as_ref().map(version).transpose()?;
    store.transaction(|store| store.put("verifier_capability", &entry, expected, "local-owner"))
}

/// `compile_plan`: compile, then merge into what is stored without ever asking for less.
pub fn compile_plan(env: &Env, store: &mut Store, task_id: &str, phase: Phase) -> Result<Record> {
    require_enabled(store)?;
    let task = store.get(task_id, Some("task"))?;
    let registry = Registry::of(store)?;
    let mut existing = BTreeMap::new();
    let mut floors = BTreeMap::new();
    for obligation in obligations_for(store, task_id)? {
        let id = text(&obligation, "id")?.to_owned();
        if flag(&obligation, "floor") {
            floors.insert(id.clone(), super::model::level(&obligation["floor"]));
        }
        existing.insert(id, obligation);
    }
    let compiled = compile_obligations(env, store, &task, &registry, phase)?;
    let candidates = planner::plan(&task, &compiled.obligations, &registry, &floors)?;
    let now = store.now();
    store.transaction(|store| {
        let (mut added, mut widened, mut refused) = (Vec::new(), Vec::new(), Vec::new());
        for candidate in &candidates {
            let id = text(candidate, "id")?.to_owned();
            let Some(previous) = existing.get(&id) else {
                let payload = with(
                    candidate,
                    [
                        // Recorded from the start, so an identical recompile changes nothing.
                        ("floor", depth(candidate).into()),
                        ("created_at", now.into()),
                        ("updated_at", now.into()),
                        ("waiver_id", Value::Null),
                    ],
                );
                obligation_contract(&payload)?;
                store.put("obligation", &payload, None, "local")?;
                added.push(id);
                continue;
            };
            let findings = contraction(previous, candidate)?;
            if !findings.is_empty() {
                refused.push(record([
                    ("obligation_id", id.clone().into()),
                    ("refused", findings.into()),
                ]));
            }
            let merged = monotonic(previous, candidate)?;
            if !py_eq(
                &Value::Object(merged.clone()),
                &Value::Object(previous.clone()),
            ) {
                let merged = with(&merged, [("updated_at", now.into())]);
                obligation_contract(&merged)?;
                store.put("obligation", &merged, Some(version(previous)?), "local")?;
                widened.push(id);
            }
        }
        let stored = obligations_for(store, task_id)?;
        let compiled_ids = ids(&candidates);
        let mut retained = ids(&stored);
        retained.retain(|id| !compiled_ids.contains(id));
        let summary = record([
            ("task_id", task_id.into()),
            ("phase", phase.as_str().into()),
            ("added", added.clone().into()),
            ("widened", widened.clone().into()),
            ("retained", retained.clone().into()),
            ("refused_contractions", refused.into()),
        ]);
        // The order of the keys is the one that v2 prints.
        let mut plan = record([
            ("task_id", task_id.into()),
            ("phase", phase.as_str().into()),
            ("obligations", ids(&stored).into()),
        ]);
        plan.extend(summary.clone());
        let plan = with(
            &plan,
            [
                ("observed_paths", compiled.observed_paths.clone().into()),
                ("signals", compiled.signals.clone().into()),
                (
                    "impact",
                    compiled.impact.clone().map_or(Value::Null, Value::Object),
                ),
                ("plan_digest", plan_digest(&stored)?.into()),
                ("created_at", now.into()),
            ],
        );
        let plan = store.put("assurance_plan", &plan, None, "local")?;
        store.event("local", "assurance.compile", &summary)?;
        let expansion = record([
            ("added", added.into()),
            ("widened", widened.into()),
            ("retained", retained.into()),
            (
                "reason",
                "obligations only widen; a recorded obligation is never dropped by a recompile"
                    .into(),
            ),
        ]);
        Ok(with(&plan, [("expansion", expansion.into())]))
    })
}

pub fn reconcile(env: &Env, store: &mut Store, task_id: &str) -> Result<Record> {
    compile_plan(env, store, task_id, Phase::Reconciled)
}

/// `escalate`: only a route that reached no verdict goes deeper. A failure needs repair
/// and a stale result needs a rerun.
fn escalate(store: &mut Store, task_id: &str, debt: &Debt) -> Result<Vec<String>> {
    store.transaction(|store| {
        let mut raised = Vec::new();
        for (obligation, resolution) in debt.outstanding() {
            let reached = depth(obligation);
            if !matches!(resolution.status, "UNKNOWN" | "BLOCKED")
                || is(obligation, "derivation", "CONTRACT")
                || reached >= 4
            {
                continue;
            }
            let deeper = with(
                obligation,
                [
                    ("floor", (reached + 1).into()),
                    ("updated_at", store.now().into()),
                ],
            );
            store.put("obligation", &deeper, Some(version(obligation)?), "local")?;
            raised.push(resolution.obligation_id.clone());
        }
        if !raised.is_empty() {
            let raised = record([
                ("task_id", task_id.into()),
                ("obligations", raised.clone().into()),
            ]);
            store.event("local", "assurance.escalate", &raised)?;
        }
        Ok(raised)
    })
}

/// `pending_specs`: the verifiers that can still settle something.
fn pending_specs(debt: &Debt) -> Result<BTreeSet<String>> {
    let mut specs = BTreeSet::new();
    for (obligation, resolution) in debt.outstanding() {
        if matches!(resolution.status, "UNRESOLVED" | "STALE" | "FAILED") {
            specs.extend(texts(obligation, "required_verifiers")?);
        }
    }
    specs.retain(|spec| !spec.starts_with("human:"));
    Ok(specs)
}

/// `service.verify`: the focused verifiers first, deeper only when evidence asks for it.
pub fn verify(
    env: &Env,
    store: &mut Store,
    gate: &mut Gate,
    task_id: &str,
    session: &str,
    rounds: i64,
) -> Result<Record> {
    require_enabled(store)?;
    let mut executions = Vec::new();
    let mut escalations = Vec::new();
    let mut plan = reconcile(env, store, task_id)?;
    let mut task = store.get(task_id, None)?;
    let mut debt = Debt::of(env, store, &task)?;
    for _ in 0..rounds.max(1) {
        let specs = pending_specs(&debt)?;
        if !specs.is_empty() {
            executions.push(verification::verify(
                env,
                store,
                gate,
                task_id,
                session,
                Some(&specs),
            )?);
            task = store.get(task_id, None)?;
            debt = Debt::of(env, store, &task)?;
        }
        if debt.outstanding().is_empty() {
            break;
        }
        let raised = escalate(store, task_id, &debt)?;
        if raised.is_empty() {
            break;
        }
        escalations.extend(raised);
        plan = reconcile(env, store, task_id)?;
        task = store.get(task_id, None)?;
        debt = Debt::of(env, store, &task)?;
        if pending_specs(&debt)?.is_empty() {
            break;
        }
    }
    let decision = decide(store, &task, &debt)?;
    let status = if decision.completion_allowed() {
        "PASS"
    } else {
        "FAIL"
    };
    Ok(record([
        ("task_id", task_id.into()),
        ("status", status.into()),
        ("decision", decision.to_json().into()),
        ("debt", debt.to_json().into()),
        ("executions", executions.into()),
        ("escalated", escalations.into()),
        ("plan", plan.into()),
    ]))
}

fn task_report(env: &Env, store: &Store, task: &Record) -> Result<(Record, Debt)> {
    let debt = Debt::of(env, store, task)?;
    let mut obligations = Vec::new();
    for (obligation, resolution) in &debt.resolutions {
        obligations.push(record([
            ("id", field(obligation, "id")?.clone()),
            ("claim", field(obligation, "claim")?.clone()),
            ("criticality", field(obligation, "criticality")?.clone()),
            ("mandatory", field(obligation, "mandatory")?.clone()),
            ("enforced", field(obligation, "enforced")?.clone()),
            ("derivation", field(obligation, "derivation")?.clone()),
            ("level", field(obligation, "level")?.clone()),
            (
                "capabilities",
                field(obligation, "acceptable_proof_capabilities")?.clone(),
            ),
            ("status", resolution.status.into()),
        ]));
    }
    let decision = decide(store, task, &debt)?;
    let report = record([
        ("task_id", field(task, "id")?.clone()),
        ("objective", field(task, "objective")?.clone()),
        ("state", field(task, "state")?.clone()),
        ("risk", field(task, "risk")?.clone()),
        ("obligations", obligations.into()),
        ("required", debt.required().count().into()),
        ("counts", debt.required_counts()),
        ("proof_debt", debt.outstanding().len().into()),
        ("decision", decision.to_json().into()),
    ]);
    Ok((report, debt))
}

/// One task by name, or every one that has a plan and `keep` accepts.
fn planned_tasks(
    store: &Store,
    task_id: Option<&str>,
    keep: impl Fn(&Record) -> bool,
) -> Result<Vec<Record>> {
    if let Some(id) = task_id.filter(|id| !id.is_empty()) {
        return Ok(vec![store.get(id, Some("task"))?]);
    }
    let mut tasks = Vec::new();
    for task in store.list("task")? {
        if keep(&task) && !obligations_for(store, text(&task, "id")?)?.is_empty() {
            tasks.push(task);
        }
    }
    Ok(tasks)
}

pub fn status(env: &Env, store: &Store, task_id: Option<&str>) -> Result<Record> {
    require_enabled(store)?;
    let open = |task: &Record| !is(task, "state", "CANCELLED") && !is(task, "state", "SUPERSEDED");
    let (mut reports, mut blocked) = (Vec::new(), Vec::new());
    let (mut required, mut proof_debt) = (0, 0);
    for task in planned_tasks(store, task_id, open)? {
        let (report, debt) = task_report(env, store, &task)?;
        let outstanding = debt.outstanding().len();
        required += debt.required().count();
        proof_debt += outstanding;
        if outstanding > 0 {
            blocked.push(debt.task_id.clone());
        }
        reports.push(report);
    }
    let totals = record([
        ("required", required.into()),
        ("proof_debt", proof_debt.into()),
        ("blocked_completion", blocked.into()),
    ]);
    Ok(record([
        ("tasks", reports.into()),
        ("totals", totals.into()),
        (
            "meaning",
            "required obligations are mandatory and confirmed by the actual change".into(),
        ),
    ]))
}

/// `discovery.area`: the part of the repository a path belongs to.
pub fn area(path: &str) -> &'static str {
    let parts: Vec<&str> = path
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let name = parts.last().copied().unwrap_or("");
    let path = parts.join("/");
    if matches!(name, "AGENTS.md" | "CLAUDE.md" | "GEMINI.md") || parts.contains(&"skills") {
        "agent_instructions"
    } else if parts.contains(&".github") {
        "ci"
    } else if path.to_lowercase().contains("test") {
        "tests"
    } else if matches!(suffix(name), ".md" | ".rst" | ".txt") {
        "docs"
    } else if path.contains("migration") || suffix(name) == ".sql" {
        "persistence"
    } else if matches!(suffix(name), ".json" | ".toml" | ".yaml" | ".yml" | ".ini") {
        "config"
    } else {
        "source"
    }
}

/// Totals by name, as JSON.
#[derive(Default)]
struct Tally(BTreeMap<String, u64>);

impl Tally {
    fn add(&mut self, name: &str) {
        *self.0.entry(name.to_owned()).or_default() += 1;
    }

    fn json(self) -> Value {
        let counted: Record = self.0.into_iter().map(|(k, v)| (k, v.into())).collect();
        counted.into()
    }
}

pub fn debt_report(env: &Env, store: &Store, task_id: Option<&str>) -> Result<Record> {
    require_enabled(store)?;
    let (mut requirements, mut areas, mut severity) =
        (Tally::default(), Tally::default(), Tally::default());
    let mut by_task = Record::new();
    let mut stale = BTreeSet::new();
    let mut reports = Vec::new();
    let mut total = 0;
    for task in planned_tasks(store, task_id, |_| true)? {
        let debt = Debt::of(env, store, &task)?;
        for (obligation, _) in debt.outstanding() {
            for id in texts(origin(obligation)?, "requirement_ids")? {
                requirements.add(&id);
            }
            let paths = texts(obligation, "affected_paths")?;
            for name in paths.iter().map(|p| area(p)).collect::<BTreeSet<_>>() {
                areas.add(name);
            }
            severity.add(text(obligation, "criticality")?);
        }
        for (_, resolution) in &debt.resolutions {
            stale.extend(resolution.stale.iter().cloned());
        }
        let outstanding = debt.outstanding().len();
        total += outstanding;
        by_task.insert(debt.task_id.clone(), outstanding.into());
        reports.push(debt.to_json());
    }
    Ok(record([
        ("tasks", reports.into()),
        ("proof_debt", total.into()),
        ("by_task", by_task.into()),
        ("by_requirement", requirements.json()),
        ("by_criticality", severity.json()),
        ("by_area", areas.json()),
        (
            "stale_evidence",
            stale.into_iter().collect::<Vec<_>>().into(),
        ),
    ]))
}

/// `explain`: one claim, or the whole task when a task is named.
pub fn explain(env: &Env, store: &Store, id: &str) -> Result<Record> {
    require_enabled(store)?;
    if is_obligation(id) {
        explain_obligation(env, store, id)
    } else {
        explain_task(env, store, id)
    }
}

fn require_plan(planned: bool) -> Result<()> {
    require(
        planned,
        "NO_ASSURANCE_PLAN",
        "Compile an assurance plan for this task first",
    )?;
    Ok(())
}

fn explain_task(env: &Env, store: &Store, task_id: &str) -> Result<Record> {
    let task = store.get(task_id, Some("task"))?;
    require_plan(!obligations_for(store, task_id)?.is_empty())?;
    let debt = Debt::of(env, store, &task)?;
    let decision = decide(store, &task, &debt)?;
    let mut outstanding = Vec::new();
    for (obligation, resolution) in debt.outstanding() {
        outstanding.push(record([
            ("obligation_id", resolution.obligation_id.clone().into()),
            ("status", resolution.status.into()),
            ("claim", field(obligation, "claim")?.clone()),
            ("criticality", field(obligation, "criticality")?.clone()),
            ("reason", resolution.reason.clone().into()),
            ("current_evidence", resolution.current.clone().into()),
            ("stale_evidence", resolution.stale.clone().into()),
            (
                "missing_verifiers",
                resolution.missing_verifiers.clone().into(),
            ),
            (
                "origin",
                field(origin(obligation)?, "generated_reason")?.clone(),
            ),
        ]));
    }
    let verdict = if decision.completion_allowed() {
        "is ready to complete."
    } else {
        "cannot complete."
    };
    Ok(record([
        ("task_id", task_id.into()),
        ("objective", field(&task, "objective")?.clone()),
        ("state", field(&task, "state")?.clone()),
        ("can_complete", decision.completion_allowed().into()),
        ("headline", format!("{task_id} {verdict}").into()),
        ("required", debt.required().count().into()),
        ("counts", debt.required_counts()),
        ("proof_debt", outstanding.len().into()),
        ("decision", decision.decision.into()),
        ("outstanding", outstanding.into()),
        ("required_next_actions", decision.next_actions.into()),
    ]))
}

/// An obligation, its task, and what the task's evidence says about it now.
fn examine(
    env: &Env,
    store: &Store,
    id: &str,
) -> Result<(Record, Record, Vec<Record>, Resolution)> {
    let obligation = store.get(id, Some("obligation"))?;
    let task = store.get(text(&obligation, "task_id")?, Some("task"))?;
    let records = evidence_of(store, text(&task, "id")?)?;
    let proofs = Proofs::of(env, &records)?;
    let resolution = resolve(env, store, &task, &obligation, &proofs, None)?;
    Ok((obligation, task, records, resolution))
}

fn explain_obligation(env: &Env, store: &Store, id: &str) -> Result<Record> {
    let (obligation, task, records, resolution) = examine(env, store, id)?;
    let mut requirements = Vec::new();
    for id in texts(origin(&obligation)?, "requirement_ids")? {
        let entity = store.get(&id, Some("entity"))?;
        requirements.push(record([
            ("id", id.into()),
            ("name", field(&entity, "name")?.clone()),
            ("authority", field(&entity, "authority")?.clone()),
        ]));
    }
    let provenance = with(
        origin(&obligation)?,
        [
            ("requirements", requirements.into()),
            ("acceptance", criteria(&obligation, &task)?.into()),
        ],
    );
    let mut evidence = Vec::new();
    for (currency, group) in [
        ("CURRENT", &resolution.current),
        ("STALE", &resolution.stale),
        ("SUPERSEDED", &resolution.superseded),
    ] {
        for id in group {
            let row = records
                .iter()
                .find(|row| row["id"] == id.as_str())
                .ok_or_else(|| malformed("evidence"))?;
            let class = row
                .get("evidence_class")
                .cloned()
                .unwrap_or_else(|| "MEASURED".into());
            evidence.push(record([
                ("id", id.clone().into()),
                ("kind", field(row, "kind")?.clone()),
                ("result", field(row, "result")?.clone()),
                ("evidence_class", class),
                ("command", field(row, "command")?.clone()),
                ("exit_code", field(row, "exit_code")?.clone()),
                ("currency", currency.into()),
            ]));
        }
    }
    let waiver = if flag(&obligation, "waiver_id") {
        store
            .get(text(&obligation, "waiver_id")?, Some("waiver"))?
            .into()
    } else {
        Value::Null
    };
    let request = if resolution.status == "HUMAN_REQUIRED" {
        human_request(&obligation, &records, &resolution)?.into()
    } else {
        Value::Null
    };
    Ok(record([
        ("obligation", obligation.clone().into()),
        ("task_id", field(&task, "id")?.clone()),
        ("claim", field(&obligation, "claim")?.clone()),
        ("required_because", provenance["generated_reason"].clone()),
        ("origin", provenance.into()),
        (
            "affected_paths",
            field(&obligation, "affected_paths")?.clone(),
        ),
        (
            "affected_symbols",
            field(&obligation, "affected_symbols")?.clone(),
        ),
        ("plan", field(&obligation, "plan")?.clone()),
        ("status", resolution.status.into()),
        ("reason", resolution.reason.clone().into()),
        ("evidence", evidence.into()),
        (
            "missing_verifiers",
            resolution.missing_verifiers.clone().into(),
        ),
        ("waiver", waiver),
        ("human_request", request),
    ]))
}

/// `human_request`: the part no verifier reached, and what already passed.
fn human_request(
    obligation: &Record,
    records: &[Record],
    resolution: &Resolution,
) -> Result<Record> {
    let mut passed = BTreeSet::new();
    for evidence in records {
        let kind = text(evidence, "kind")?;
        if is(evidence, "result", "PASS") && kind != "human" {
            passed.insert(kind.to_owned());
        }
    }
    let id = &resolution.obligation_id;
    let origin = origin(obligation)?;
    Ok(record([
        ("obligation_id", id.clone().into()),
        ("claim", field(obligation, "claim")?.clone()),
        ("inspect", field(obligation, "affected_paths")?.clone()),
        ("reference", field(origin, "architecture_ids")?.clone()),
        (
            "automatic_checks_passed",
            passed.into_iter().collect::<Vec<_>>().into(),
        ),
        (
            "remaining_judgment",
            field(origin, "generated_reason")?.clone(),
        ),
        (
            "why_no_verifier",
            field(obligation, "plan")?["route"].clone(),
        ),
        (
            "resolve_with",
            format!("agentic assurance resolve {id} --decision <text>").into(),
        ),
        ("current_status", resolution.status.into()),
    ]))
}

/// `waive`: the only sanctioned contraction. It cannot hide a current failure.
pub fn waive(
    env: &Env,
    store: &mut Store,
    id: &str,
    reason: &str,
    authorization: &str,
) -> Result<Record> {
    require_enabled(store)?;
    require(
        !py_blank(reason) && !py_blank(authorization),
        "DECISION_REQUIRED",
        "A waiver needs a reason and the authority that granted it",
    )?;
    let (obligation, task, _, resolution) = examine(env, store, id)?;
    require(
        !matches!(resolution.status, "FAILED" | "CONFLICTED"),
        "EVIDENCE_REFUTES_CLAIM",
        "Current evidence refutes this claim; a waiver cannot hide it",
    )?;
    store.transaction(|store| {
        let waiver = record([
            ("obligation_id", id.into()),
            ("task_id", field(&task, "id")?.clone()),
            ("claim", field(&obligation, "claim")?.clone()),
            ("criticality", field(&obligation, "criticality")?.clone()),
            ("reason", reason.into()),
            ("authorization", authorization.into()),
            ("status_when_waived", resolution.status.into()),
            ("created_at", store.now().into()),
        ]);
        let waiver = store.put("waiver", &waiver, None, "local-owner")?;
        let waived = with(
            &obligation,
            [
                ("status", "WAIVED".into()),
                ("waiver_id", waiver["id"].clone()),
                ("updated_at", store.now().into()),
            ],
        );
        let updated = store.put(
            "obligation",
            &waived,
            Some(version(&obligation)?),
            "local-owner",
        )?;
        store.event(
            "local-owner",
            "assurance.waive",
            &record([
                ("obligation_id", id.into()),
                ("criticality", obligation["criticality"].clone()),
                ("reason", reason.into()),
                ("authorization", authorization.into()),
            ]),
        )?;
        Ok(record([
            ("obligation", updated.into()),
            ("waiver", waiver.into()),
        ]))
    })
}

/// `resolve_human`: a person's verdict, kept as evidence bound to what was inspected.
pub fn resolve_human(
    env: &Env,
    store: &mut Store,
    id: &str,
    decision: &str,
    accepted: bool,
) -> Result<Record> {
    require_enabled(store)?;
    require(
        !py_blank(decision),
        "DECISION_REQUIRED",
        "Record what the human decided",
    )?;
    let obligation = store.get(id, Some("obligation"))?;
    let task = store.get(text(&obligation, "task_id")?, Some("task"))?;
    let human = field(&obligation, "plan")?.get("human_required");
    require(
        human.is_some_and(adk_assurance::json::truthy),
        "NOT_HUMAN_REQUIRED",
        "This obligation has an automated route; run it instead",
    )?;
    let evidence_id = store.uid("EVD")?;
    let result = if accepted { "PASS" } else { "FAIL" };
    let exit_code = i64::from(!accepted);
    let now = store.now();
    let payload = record([
        ("tool", "human".into()),
        ("obligation_id", id.into()),
        ("claim", field(&obligation, "claim")?.clone()),
        ("decision", decision.into()),
        ("accepted", accepted.into()),
        ("inspected", field(&obligation, "affected_paths")?.clone()),
        ("result", result.into()),
        ("exit_code", exit_code.into()),
        ("recorded_at", now.into()),
    ]);
    let payload = encode(&payload.into());
    write_artifact(env, &evidence_id, &payload)?;
    let scoped = obligation_binding(env, store, &task, &obligation)?;
    store.transaction(|store| {
        let evidence = record([
            ("id", evidence_id.clone().into()),
            ("task_id", field(&task, "id")?.clone()),
            ("kind", "human".into()),
            ("verifier", format!("human:{id}").into()),
            (
                "acceptance",
                field(origin(&obligation)?, "acceptance_ids")?.clone(),
            ),
            ("run_id", evidence_id.clone().into()),
            ("result", result.into()),
            ("exit_code", exit_code.into()),
            ("command", Vec::<String>::new().into()),
            ("evidence_class", "HUMAN".into()),
            (
                "judgment",
                if accepted { "ACCEPTED" } else { "REJECTED" }.into(),
            ),
            ("binding", binding(env, store, &task)?),
            ("obligation_ids", vec![id].into()),
            ("obligation_bindings", record([(id, scoped)]).into()),
            ("knowledge_version", store.knowledge_version()?.into()),
            ("artifact_hash", sha256_hex(payload.as_bytes()).into()),
            (
                "artifact_ref",
                format!(".agentic/control/evidence/{evidence_id}.json").into(),
            ),
            ("started_at", now.into()),
            ("finished_at", now.into()),
            ("run_consistent", true.into()),
            ("stale", false.into()),
        ]);
        let evidence = store.put("evidence", &evidence, None, "local-owner")?;
        let recorded = record([
            ("obligation_id", id.into()),
            ("task_id", field(&task, "id")?.clone()),
            ("question", field(&obligation, "claim")?.clone()),
            ("decision", decision.into()),
            ("state", "DECIDED".into()),
            ("authority", "human".into()),
        ]);
        store.put("decision", &recorded, None, "local-owner")?;
        Ok(record([
            ("evidence", evidence.into()),
            ("obligation", store.get(id, None)?.into()),
        ]))
    })
}

fn finding(about: &str, id: &Value, what: &str) -> Record {
    record([(about, id.clone()), ("finding", what.into())])
}

/// `integrity`: what the stored state may never say, whoever wrote it.
pub fn integrity(env: &Env, store: &Store) -> Result<Record> {
    if !enabled(store) {
        return Ok(record([
            ("status", "NOT_APPLICABLE".into()),
            ("findings", Vec::<Value>::new().into()),
            ("obligations", 0.into()),
        ]));
    }
    let mut findings = Vec::new();
    let obligations = store.list("obligation")?;
    let mut waivers = BTreeMap::new();
    for waiver in store.list("waiver")? {
        waivers.insert(text(&waiver, "obligation_id")?.to_owned(), waiver);
    }
    for obligation in &obligations {
        let status = text(obligation, "status")?;
        let id = field(obligation, "id")?;
        if status == "WAIVED" {
            let reason = waivers
                .get(text(obligation, "id")?)
                .and_then(|waiver| waiver.get("reason"))
                .and_then(Value::as_str);
            if reason.is_none_or(py_blank) {
                findings.push(finding(
                    "obligation_id",
                    id,
                    "waived without a recorded waiver",
                ));
            }
        } else if status != "UNRESOLVED" {
            findings.push(finding(
                "obligation_id",
                id,
                &format!("persisted status {status} is not an owner state"),
            ));
        }
    }
    let recorded = ids(&obligations);
    for plan in store.list("assurance_plan")? {
        let named: BTreeSet<String> = texts(&plan, "obligations")?.into_iter().collect();
        let missing: Vec<String> = named
            .into_iter()
            .filter(|id| !recorded.contains(id))
            .collect();
        if !missing.is_empty() {
            let gone = finding(
                "task_id",
                field(&plan, "task_id")?,
                "obligations recorded in an assurance plan are gone from the store",
            );
            findings.push(with(&gone, [("obligations", missing.into())]));
        }
    }
    for task in store.list("task")? {
        let resolutions = match resolve_all(env, store, &task) {
            Err(StoreError::Control(_) | StoreError::Io(_)) => continue,
            resolutions => resolutions?,
        };
        let open: Vec<String> = resolutions
            .iter()
            .filter(|(o, r)| flag(o, "mandatory") && flag(o, "enforced") && !resolved(r.status))
            .map(|(_, resolution)| resolution.obligation_id.clone())
            .collect();
        if is(&task, "state", "COMPLETED") && !open.is_empty() {
            let held = finding(
                "task_id",
                field(&task, "id")?,
                "completed while holding mandatory proof debt",
            );
            findings.push(with(&held, [("obligations", open.into())]));
        }
    }
    for evidence in store.list("evidence")? {
        let id = field(&evidence, "id")?;
        if is(&evidence, "evidence_class", "DETERMINISTIC") && flag(&evidence, "judgment") {
            findings.push(finding(
                "evidence_id",
                id,
                "judgment evidence declared as deterministic",
            ));
        }
        if flag(&evidence, "obligation_ids") && !flag(&evidence, "run_id") {
            findings.push(finding(
                "evidence_id",
                id,
                "evidence does not reference the execution that created it",
            ));
        }
    }
    let status = if findings.is_empty() { "PASS" } else { "FAIL" };
    Ok(record([
        ("status", status.into()),
        ("findings", findings.into()),
        ("obligations", obligations.len().into()),
        ("waivers", waivers.len().into()),
        (
            "checked",
            vec![
                "obligation status is an owner state",
                "no obligation a plan recorded has disappeared",
                "every waiver records a reason and its authority",
                "no completed task holds mandatory proof debt",
                "judgment evidence never claims a deterministic class",
                "evidence references the run that produced it",
            ]
            .into(),
        ),
    ]))
}

/// `plan_view`: the first and the current plan of a task, and what was added between.
pub fn plan_view(store: &Store, task_id: &str) -> Result<Record> {
    require_enabled(store)?;
    let mut plans = store.list("assurance_plan")?;
    plans.retain(|plan| is(plan, "task_id", task_id));
    let revisions = plans.len();
    let created = |plan: &Record| plan.get("created_at").cloned().unwrap_or(Value::Null);
    let initial = plans.iter().cloned().reduce(|best, plan| {
        if adk_assurance::json::py_number_cmp(&created(&plan), &created(&best)).is_lt() {
            plan
        } else {
            best
        }
    });
    let current = latest(plans, created);
    require_plan(current.is_some())?;
    let (Some(initial), Some(current)) = (initial, current) else {
        return Err(malformed("assurance_plan"));
    };
    let first = texts(&initial, "obligations")?;
    let mut expanded = texts(&current, "obligations")?;
    let summary = |plan: &Record, count: usize| -> Result<Record> {
        Ok(record([
            ("phase", field(plan, "phase")?.clone()),
            ("obligations", count.into()),
            ("plan_digest", field(plan, "plan_digest")?.clone()),
        ]))
    };
    let now = with(
        &summary(&current, expanded.len())?,
        [
            ("signals", field(&current, "signals")?.clone()),
            ("observed_paths", field(&current, "observed_paths")?.clone()),
            ("impact", field(&current, "impact")?.clone()),
        ],
    );
    expanded.retain(|id| !first.contains(id));
    expanded.sort();
    let mut routes = Record::new();
    for obligation in obligations_for(store, task_id)? {
        let route = record([
            ("claim", field(&obligation, "claim")?.clone()),
            ("level", field(&obligation, "level")?.clone()),
            ("route", field(&obligation, "plan")?["route"].clone()),
            (
                "verifiers",
                field(&obligation, "required_verifiers")?.clone(),
            ),
        ]);
        routes.insert(text(&obligation, "id")?.to_owned(), route.into());
    }
    Ok(record([
        ("task_id", task_id.into()),
        ("initial", summary(&initial, first.len())?.into()),
        ("current", now.into()),
        ("expanded_by", expanded.into()),
        ("revisions", revisions.into()),
        ("routes", routes.into()),
    ]))
}

#[cfg(test)]
mod tests {
    use super::area;

    #[test]
    fn areas_follow_the_first_rule_that_applies() {
        for (path, expected) in [
            ("AGENTS.md", "agent_instructions"),
            ("skills/tests/a.py", "agent_instructions"),
            (".github/workflows/test.yml", "ci"),
            ("src/Contest.py", "tests"),
            ("docs/a.md", "docs"),
            ("db/migrations/1.py", "persistence"),
            ("a.sql", "persistence"),
            ("a.toml", "config"),
            (".", "source"),
            ("docs/AGENTS.md/.", "agent_instructions"),
            ("db//./migration.py/", "persistence"),
            ("src/app.py", "source"),
        ] {
            assert_eq!(area(path), expected, "{path}");
        }
    }
}
