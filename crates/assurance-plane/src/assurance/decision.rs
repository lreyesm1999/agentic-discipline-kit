//! `decision.py`: whether the work may advance. Evidence decides, not confidence.

use super::model::retries_exhausted;
use super::registry::Registry;
use super::resolver::{Debt, obligations_for};
use crate::plane::policy;
use crate::record::{field, flag, list, malformed, record, text, texts};
use crate::work::REQUEST_NOTE;
use adk_assurance::evidence::Resolution;
use adk_assurance::paths::in_scope;
use adk_assurance_store::{Record, Result, Store};
use serde_json::Value;

type Item<'a> = &'a (Record, Resolution);

#[derive(Debug, Clone)]
pub struct Decision {
    pub decision: &'static str,
    pub reasons: Vec<String>,
    pub next_actions: Vec<String>,
    report: Record,
}

impl Decision {
    pub fn completion_allowed(&self) -> bool {
        self.decision == "COMPLETE"
    }

    pub fn to_json(&self) -> Record {
        self.report.clone()
    }
}

/// `repairable`: whether the contract still allows another attempt at these failures.
fn repairable(store: &Store, task: &Record, failures: &[Item]) -> Result<bool> {
    if retries_exhausted(task)? {
        return Ok(false);
    }
    let protected = texts(&policy(store)?, "protected_paths")?;
    let scope = texts(task, "scope")?;
    for (obligation, _) in failures {
        for path in texts(obligation, "affected_paths")? {
            if !in_scope(&path, &scope) || in_scope(&path, &protected) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn next_action((obligation, resolution): Item) -> Result<String> {
    let id = &resolution.obligation_id;
    Ok(match resolution.status {
        "STALE" | "UNRESOLVED" => format!("Run the verifier for {id} and record evidence."),
        "FAILED" => format!("Resolve the failure behind {id}."),
        "CONFLICTED" => {
            format!("Reconcile the contradictory evidence on {id} before continuing.")
        }
        "HUMAN_REQUIRED" => {
            format!("Ask a human to settle {id}: {}", text(obligation, "claim")?)
        }
        _ => {
            let mut capabilities = texts(obligation, "acceptable_proof_capabilities")?.join(", ");
            if capabilities.is_empty() {
                capabilities = "this capability".into();
            }
            format!(
                "Declare a verifier that can supply {capabilities} for {id}, or record an owner waiver."
            )
        }
    })
}

pub fn decide(store: &Store, task: &Record, debt: &Debt) -> Result<Decision> {
    let task_id = text(task, "id")?;
    let outstanding = debt.outstanding();
    let having = |status: &str| -> Vec<Item> {
        outstanding
            .iter()
            .copied()
            .filter(|(_, resolution)| resolution.status == status)
            .collect()
    };
    let explain = |items: &[Item], say: &dyn Fn(&str, &str, &Resolution) -> String| {
        items
            .iter()
            .map(|(obligation, resolution)| {
                let claim = text(obligation, "claim")?;
                Ok(say(&resolution.obligation_id, claim, resolution))
            })
            .collect::<Result<Vec<String>>>()
    };
    let mut severe = false;
    let mut runnable = false;
    for (obligation, resolution) in &outstanding {
        severe = severe || matches!(text(obligation, "criticality")?, "HIGH" | "CRITICAL");
        runnable = runnable
            || (matches!(resolution.status, "STALE" | "UNRESOLVED")
                && flag(obligation, "required_verifiers"));
    }
    // Retired obligations still count as "a plan was compiled".
    let planned = store
        .list("obligation")?
        .iter()
        .any(|o| o.get("task_id").and_then(Value::as_str) == Some(task_id));
    let failed = having("FAILED");
    let conflicted = having("CONFLICTED");
    let blocked = having("BLOCKED");
    let unknown = having("UNKNOWN");
    let human = having("HUMAN_REQUIRED");
    let (decision, reasons) = if !planned {
        (
            "CONTINUE",
            vec!["no assurance plan has been compiled for this task".into()],
        )
    } else if outstanding.is_empty() {
        (
            "COMPLETE",
            vec!["every mandatory obligation is resolved by current evidence".into()],
        )
    } else if !conflicted.is_empty() {
        (
            "BLOCK",
            explain(&conflicted, &|id, claim, _| {
                format!("conflicting evidence on {id}: {claim}")
            })?,
        )
    } else if !failed.is_empty() {
        if repairable(store, task, &failed)? {
            (
                "REPAIR",
                explain(&failed, &|id, claim, _| {
                    format!("{id} failed inside the task contract: {claim}")
                })?,
            )
        } else {
            (
                "BLOCK",
                explain(&failed, &|id, _, _| {
                    format!("{id} failed outside what this task may repair")
                })?,
            )
        }
    } else if !blocked.is_empty() || (!unknown.is_empty() && severe) {
        let mut items = blocked;
        items.extend(unknown);
        (
            "ESCALATE",
            explain(&items, &|id, _, resolution| {
                format!("{id} is {}: {}", resolution.status, resolution.reason)
            })?,
        )
    } else if !human.is_empty() {
        (
            "HUMAN_REQUIRED",
            explain(&human, &|id, claim, _| {
                format!("{id} needs human judgment: {claim}")
            })?,
        )
    } else if runnable {
        (
            "EXPAND_VERIFICATION",
            explain(&outstanding, &|id, _, resolution| {
                format!("{id} needs a verifier run: {}", resolution.reason)
            })?,
        )
    } else {
        (
            "ESCALATE",
            explain(&outstanding, &|id, _, _| {
                format!("{id} cannot be resolved by any declared verifier")
            })?,
        )
    };
    let mut ordered = outstanding.clone();
    ordered
        .sort_by(|(_, a), (_, b)| (a.status, &a.obligation_id).cmp(&(b.status, &b.obligation_id)));
    let next_actions = ordered
        .into_iter()
        .map(next_action)
        .collect::<Result<Vec<_>>>()?;
    let report = record([
        ("task_id", task_id.into()),
        ("decision", decision.into()),
        ("reasons", reasons.clone().into()),
        ("proof_debt", outstanding.len().into()),
        ("risk", field(task, "risk")?.clone()),
        ("required_counts", debt.required_counts()),
        ("completion_allowed", (decision == "COMPLETE").into()),
        ("next_actions", next_actions.clone().into()),
    ]);
    Ok(Decision {
        decision,
        reasons,
        next_actions,
        report,
    })
}

/// What a finished change still owes.
#[derive(Debug, Default)]
pub struct Owed {
    /// Id and status of each claim that refuses completion.
    pub blocking: Vec<(String, &'static str)>,
    /// The claims that stay on record as not proven, for a person to look at.
    pub pending: Vec<Record>,
}

/// Whether completion may leave this claim as pending. The owner decided so for work of LOW
/// and STANDARD risk that comes from a request, when nothing that the project checks could
/// prove the claim. `measured` is the risk of the files that really changed: a task keeps the
/// risk of the scope it started with, and its scope can be widened later. A check that exists and has not settled it still refuses, and so do a
/// claim of a contract and one that asks for a person.
fn may_wait(
    task: &Record,
    measured: Option<&str>,
    registry: &Registry,
    (obligation, resolution): Item<'_>,
) -> Result<bool> {
    let derived = |note: &String| note.starts_with(REQUEST_NOTE);
    let acceptable = texts(obligation, "acceptable_proof_capabilities")?;
    let modest = |risk: &str| matches!(risk, "LOW" | "STANDARD");
    if !modest(text(task, "risk")?)
        || !measured.is_some_and(modest)
        || !texts(task, "context")?.iter().any(derived)
        || resolution.status != "UNKNOWN"
        || text(obligation, "derivation")? == "CONTRACT"
        || acceptable.iter().any(|name| name == "human_judgment")
    {
        return Ok(false);
    }
    for verifier in list(task, "verification")? {
        let kind = verifier["kind"].as_str().ok_or_else(|| malformed("kind"))?;
        let supplied = registry.get(kind)?.capabilities;
        if supplied.iter().any(|name| acceptable.contains(name)) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `mandatory_debt`: the mandatory claims that are still unresolved, and which of them may wait.
pub fn mandatory_debt(
    env: &crate::plane::Env,
    store: &Store,
    task: &Record,
    measured: Option<&str>,
) -> Result<Owed> {
    let mut owed = Owed::default();
    if obligations_for(store, text(task, "id")?)?.is_empty() {
        return Ok(owed);
    }
    let registry = Registry::of(store)?;
    for item in Debt::of(env, store, task)?.outstanding() {
        let (obligation, resolution) = item;
        let id = resolution.obligation_id.clone();
        if may_wait(task, measured, &registry, item)? {
            owed.pending.push(record([
                ("obligation_id", id.into()),
                ("claim", field(obligation, "claim")?.clone()),
                ("reason", resolution.reason.clone().into()),
            ]));
        } else {
            owed.blocking.push((id, resolution.status));
        }
    }
    Ok(owed)
}
