//! `resolver.py`: what current evidence proves, one obligation at a time. The verdict is
//! `adk_assurance::evidence::resolve`; this measures what it needs.

use super::model::{criteria, origin, resolved};
use crate::measure::{fingerprint, validate_inputs};
use crate::plane::{Env, policy, workspace_root};
use crate::record::{field, flag, record, text, texts, with};
use crate::verification::{artifact, binding, evidence_of, row};
use adk_assurance::evidence::{self, Artifact, Evidence, Obligation, Resolution};
use adk_assurance::json::{digest, truthy};
use adk_assurance_store::{Record, Result, Store, StoreError};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// The task's obligations, without the ones a rollback retired.
pub fn obligations_for(store: &Store, task_id: &str) -> Result<Vec<Record>> {
    let mut obligations = store.list("obligation")?;
    obligations.retain(|o| {
        o.get("task_id").and_then(Value::as_str) == Some(task_id) && !flag(o, "reverted")
    });
    Ok(obligations)
}

/// `obligation_binding`: only what this claim depends on, measured now.
pub fn obligation_binding(
    env: &Env,
    store: &Store,
    task: &Record,
    obligation: &Record,
) -> Result<Value> {
    let mut paths = texts(obligation, "affected_paths")?;
    if paths.is_empty() {
        paths = texts(task, "scope")?;
    }
    let workspace = workspace_root(env, store, task)?;
    let policy = policy(store)?;
    let protected = texts(&policy, "protected_paths")?;
    validate_inputs(&workspace, &paths)?;
    validate_inputs(&workspace, &protected)?;
    let files = fingerprint(&workspace, Some(&paths))?;
    let protected_files = fingerprint(&workspace, Some(&protected))?;
    let mut requirements = Record::new();
    for id in texts(origin(obligation)?, "requirement_ids")? {
        let version = field(&store.get(&id, None)?, "version")?.clone();
        requirements.insert(id, version);
    }
    let mut verifiers = texts(obligation, "required_verifiers")?;
    verifiers.sort();
    Ok(record([
        ("files", files.into()),
        ("protected_files", protected_files.into()),
        ("requirements", requirements.into()),
        (
            "acceptance",
            digest(&criteria(obligation, task)?.into()).into(),
        ),
        ("verifiers", digest(&verifiers.into()).into()),
        ("claim", digest(field(obligation, "claim")?).into()),
        ("policy", digest(&policy.into()).into()),
    ])
    .into())
}

fn view(obligation: &Record) -> Result<Obligation> {
    let plan = |key: &str| obligation.get("plan").and_then(|plan| plan.get(key));
    Ok(Obligation {
        id: text(obligation, "id")?.to_owned(),
        status: text(obligation, "status")?.to_owned(),
        derivation: text(obligation, "derivation")?.to_owned(),
        acceptance_ids: field(origin(obligation)?, "acceptance_ids")?
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .collect(),
        required_verifiers: texts(obligation, "required_verifiers")?,
        deterministic_available: plan("deterministic_available").is_some_and(truthy),
        human_required: plan("human_required").is_some_and(truthy),
        route: plan("route").and_then(Value::as_str).map(str::to_owned),
        mandatory: flag(obligation, "mandatory"),
        enforced: flag(obligation, "enforced"),
    })
}

/// A task's evidence with its artefacts, read once for all its obligations.
pub struct Proofs {
    rows: Vec<Evidence>,
    artifacts: HashMap<String, Artifact>,
}

impl Proofs {
    pub fn of(env: &Env, records: &[Record]) -> Result<Proofs> {
        let rows = records.iter().map(row).collect::<Result<Vec<_>>>()?;
        let mut artifacts = HashMap::new();
        for evidence in &rows {
            // What cannot be read proves nothing.
            let found = artifact(env, &evidence.id).unwrap_or(Artifact::Missing);
            artifacts.insert(evidence.id.clone(), found);
        }
        Ok(Proofs { rows, artifacts })
    }
}

/// `resolve`. `task_binding` is only measured for obligations that are not waived.
pub fn resolve(
    env: &Env,
    store: &Store,
    task: &Record,
    obligation: &Record,
    proofs: &Proofs,
    task_binding: Option<&Value>,
) -> Result<Resolution> {
    let viewed = view(obligation)?;
    let read = |id: &str| {
        proofs
            .artifacts
            .get(id)
            .cloned()
            .unwrap_or(Artifact::Missing)
    };
    if viewed.status == "WAIVED" {
        return Ok(evidence::resolve(
            &viewed,
            &proofs.rows,
            &Value::Null,
            &Value::Null,
            &read,
        ));
    }
    let measured;
    let task_binding = match task_binding {
        Some(binding) => binding,
        None => {
            measured = binding(env, store, task)?;
            &measured
        }
    };
    let scoped = obligation_binding(env, store, task, obligation)?;
    Ok(evidence::resolve(
        &viewed,
        &proofs.rows,
        &scoped,
        task_binding,
        &read,
    ))
}

/// `resolve_all`, paired with the obligation each one is about.
pub fn resolve_all(env: &Env, store: &Store, task: &Record) -> Result<Vec<(Record, Resolution)>> {
    let obligations = obligations_for(store, text(task, "id")?)?;
    if obligations.is_empty() {
        return Ok(Vec::new());
    }
    let records = evidence_of(store, text(task, "id")?)?;
    // The task-wide binding is the expensive one, and only a record without a binding of
    // its own for some obligation is compared with it.
    let legacy = records.iter().any(|evidence| {
        let bindings = evidence.get("obligation_bindings");
        obligations.iter().any(|obligation| {
            let id = obligation["id"].as_str().unwrap_or_default();
            bindings.and_then(|bindings| bindings.get(id)).is_none()
        })
    });
    let conservative = if legacy {
        match binding(env, store, task) {
            Err(StoreError::Control(_) | StoreError::Io(_)) => Record::new().into(),
            measured => measured?,
        }
    } else {
        Record::new().into()
    };
    let proofs = Proofs::of(env, &records)?;
    obligations
        .into_iter()
        .map(|obligation| {
            let resolution = resolve(env, store, task, &obligation, &proofs, Some(&conservative))?;
            Ok((obligation, resolution))
        })
        .collect()
}

pub fn to_json(resolution: &Resolution) -> Record {
    let mut answer = record([
        ("obligation_id", resolution.obligation_id.clone().into()),
        ("status", resolution.status.into()),
        ("reason", resolution.reason.clone().into()),
        ("current", resolution.current.clone().into()),
        ("stale", resolution.stale.clone().into()),
        ("superseded", resolution.superseded.clone().into()),
        (
            "missing_verifiers",
            resolution.missing_verifiers.clone().into(),
        ),
    ]);
    if let Some(digest) = &resolution.binding_digest {
        answer.insert("binding_digest".into(), digest.clone().into());
    }
    answer
}

fn counts<'a>(states: impl Iterator<Item = &'a str>) -> Value {
    let mut counted: BTreeMap<&str, u64> = BTreeMap::new();
    for state in states {
        *counted.entry(state).or_default() += 1;
    }
    let counted: Record = counted
        .into_iter()
        .map(|(state, count)| (state.to_owned(), count.into()))
        .collect();
    counted.into()
}

/// `debt`: the mandatory, enforced obligations current evidence does not close.
pub struct Debt {
    pub task_id: String,
    pub resolutions: Vec<(Record, Resolution)>,
}

impl Debt {
    pub fn of(env: &Env, store: &Store, task: &Record) -> Result<Debt> {
        Ok(Debt {
            task_id: text(task, "id")?.to_owned(),
            resolutions: resolve_all(env, store, task)?,
        })
    }

    pub fn required(&self) -> impl Iterator<Item = &(Record, Resolution)> {
        self.resolutions
            .iter()
            .filter(|(o, _)| flag(o, "mandatory") && flag(o, "enforced"))
    }

    pub fn outstanding(&self) -> Vec<&(Record, Resolution)> {
        self.required()
            .filter(|(_, resolution)| !resolved(resolution.status))
            .collect()
    }

    pub fn required_counts(&self) -> Value {
        counts(self.required().map(|(_, r)| r.status))
    }

    pub fn to_json(&self) -> Record {
        let having = |status: &str| -> Value {
            self.required()
                .filter(|(_, r)| r.status == status)
                .count()
                .into()
        };
        let outstanding: Vec<Record> = self
            .outstanding()
            .into_iter()
            .map(|(obligation, resolution)| {
                with(
                    &to_json(resolution),
                    [
                        ("claim", obligation["claim"].clone()),
                        ("criticality", obligation["criticality"].clone()),
                    ],
                )
            })
            .collect();
        let resolutions: Vec<Record> = self.resolutions.iter().map(|(_, r)| to_json(r)).collect();
        record([
            ("task_id", self.task_id.clone().into()),
            ("obligations", self.resolutions.len().into()),
            ("required", self.required().count().into()),
            ("verified", having("VERIFIED")),
            ("waived", having("WAIVED")),
            (
                "counts",
                counts(self.resolutions.iter().map(|(_, r)| r.status)),
            ),
            ("required_counts", self.required_counts()),
            ("proof_debt", outstanding.len().into()),
            ("outstanding", outstanding.into()),
            ("resolutions", resolutions.into()),
        ])
    }
}
