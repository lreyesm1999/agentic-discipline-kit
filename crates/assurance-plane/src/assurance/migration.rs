//! `migration.py`: turning the engine on for a 2.0 project, and back off, without losing
//! a record either way.

use super::compiler::Phase;
use super::registry::Registry;
use super::service::compile_plan;
use crate::plane::Env;
use crate::record::{field, flag, list, record, text, texts, version, with};
use adk_assurance::error::require;
use adk_assurance::json::py_blank;
use adk_assurance_store::{Record, Result, Store};
use serde_json::Value;

const SCHEMA_VERSION: &str = "2";

fn ids(records: &[Record]) -> Result<Vec<String>> {
    records
        .iter()
        .map(|record| text(record, "id").map(str::to_owned))
        .collect()
}

/// `plan`: what the upgrade would do, without doing it.
pub fn plan(store: &Store) -> Result<Record> {
    let tasks = store.list("task")?;
    let mut criteria = 0;
    for task in &tasks {
        criteria += list(task, "acceptance")?.len();
    }
    Ok(record([
        ("dry_run", true.into()),
        ("from_schema", store.schema_version().to_string().into()),
        ("to_schema", SCHEMA_VERSION.into()),
        ("tasks", ids(&tasks)?.into()),
        ("acceptance_criteria", criteria.into()),
        ("evidence_records", store.list("evidence")?.len().into()),
        ("already_migrated", (store.schema_version() >= 2).into()),
        (
            "becomes",
            vec![
                "each acceptance criterion becomes a mandatory proof obligation",
                "policy obligations from the declared scope are recorded but not enforced until the actual change confirms them",
                "existing evidence keeps its artefacts and gains legacy assurance provenance",
                "completion starts refusing a task that holds mandatory proof debt",
            ]
            .into(),
        ),
        (
            "unreconstructible",
            vec!["which obligation a legacy evidence record was produced for, beyond its acceptance criterion index"].into(),
        ),
        (
            "writes",
            vec!["knowledge database", "backup file when --backup is given"].into(),
        ),
    ]))
}

pub fn migrate(env: &Env, store: &mut Store) -> Result<Record> {
    let registry = Registry::of(store)?;
    let previous = store.schema_version().to_string();
    let (reactivated, classified) = store.transaction(|store| {
        let mut reactivated = Vec::new();
        for obligation in store.list("obligation")? {
            if flag(&obligation, "reverted") {
                let active = with(
                    &obligation,
                    [
                        ("reverted", false.into()),
                        ("updated_at", store.now().into()),
                    ],
                );
                store.put(
                    "obligation",
                    &active,
                    Some(version(&obligation)?),
                    "local-owner",
                )?;
                reactivated.push(text(&obligation, "id")?.to_owned());
            }
        }
        let mut classified = Vec::new();
        for evidence in store.list("evidence")? {
            if flag(&evidence, "assurance_provenance") {
                continue;
            }
            let class = if flag(&evidence, "evidence_class") {
                evidence["evidence_class"].clone()
            } else {
                registry
                    .get(text(&evidence, "kind")?)?
                    .evidence_class
                    .into()
            };
            let known = with(
                &evidence,
                [
                    ("assurance_provenance", "LEGACY".into()),
                    ("evidence_class", class),
                ],
            );
            store.put("evidence", &known, Some(version(&evidence)?), "local-owner")?;
            classified.push(text(&evidence, "id")?.to_owned());
        }
        store.set_schema_version(2)?;
        store.event(
            "local-owner",
            "assurance.migrate",
            &record([
                ("from", previous.clone().into()),
                ("to", SCHEMA_VERSION.into()),
                ("evidence", classified.len().into()),
            ]),
        )?;
        Ok((reactivated, classified))
    })?;
    let mut tasks = ids(&store.list("task")?)?;
    for id in &tasks {
        compile_plan(env, store, id, Phase::Initial)?;
    }
    tasks.sort();
    let reclassified = classified.len();
    let migration = store.transaction(|store| {
        let mut obligations = ids(&store.list("obligation")?)?;
        obligations.sort();
        let migration = record([
            ("from_schema", previous.clone().into()),
            ("to_schema", SCHEMA_VERSION.into()),
            ("status", "APPLIED".into()),
            ("tasks", tasks.clone().into()),
            ("obligations", obligations.into()),
            ("reclassified_evidence", classified.into()),
            ("reactivated", reactivated.into()),
            ("created_at", store.now().into()),
        ]);
        store.put("assurance_migration", &migration, None, "local-owner")
    })?;
    Ok(record([
        ("migrated", true.into()),
        ("from_schema", previous.into()),
        ("to_schema", SCHEMA_VERSION.into()),
        ("migration_id", migration["id"].clone()),
        ("obligations", list(&migration, "obligations")?.len().into()),
        ("tasks", tasks.into()),
        ("reclassified_evidence", reclassified.into()),
        (
            "legacy_provenance",
            "evidence keeps its artefacts; its obligation link is the acceptance criterion it was recorded against, and nothing more".into(),
        ),
    ]))
}

/// `rollback`: back to 2.0 behaviour, with every record still readable.
pub fn rollback(store: &mut Store, id: &str, reason: &str) -> Result<Record> {
    require(
        !py_blank(reason),
        "REASON_REQUIRED",
        "Rollback requires a reason",
    )?;
    let migration = store.get(id, Some("assurance_migration"))?;
    require(
        text(&migration, "status")? == "APPLIED",
        "INVALID_MIGRATION",
        "Migration is not applied",
    )?;
    let created = texts(&migration, "obligations")?;
    let schema = field(&migration, "from_schema")?.clone();
    let number = schema.as_str().and_then(|text| text.parse().ok());
    let number: i64 = number.ok_or_else(|| crate::record::malformed("from_schema"))?;
    store.transaction(|store| {
        let mut reverted = Vec::new();
        for obligation in store.list("obligation")? {
            let id = text(&obligation, "id")?.to_owned();
            if !created.contains(&id) {
                continue;
            }
            let retired = with(
                &obligation,
                [
                    ("reverted", true.into()),
                    ("updated_at", store.now().into()),
                ],
            );
            store.put(
                "obligation",
                &retired,
                Some(version(&obligation)?),
                "local-owner",
            )?;
            reverted.push(id);
        }
        store.set_schema_version(number)?;
        let updated = with(
            &migration,
            [
                ("status", "ROLLED_BACK".into()),
                ("rollback_reason", reason.into()),
            ],
        );
        let updated = store.put(
            "assurance_migration",
            &updated,
            Some(version(&migration)?),
            "local-owner",
        )?;
        let retired = reverted.len();
        store.event(
            "local-owner",
            "assurance.rollback",
            &record([
                ("migration", id.into()),
                ("reason", reason.into()),
                ("obligations", reverted.into()),
            ]),
        )?;
        Ok(record([
            ("rolled_back", true.into()),
            ("migration", updated.into()),
            ("schema_version", schema.clone()),
            ("obligations_retired", retired.into()),
            (
                "preserved",
                Value::from("obligations, plans, waivers and evidence remain readable for audit"),
            ),
        ]))
    })
}
