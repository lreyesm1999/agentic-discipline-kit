//! `registry.py`: what each kind of verifier can prove, how strongly and at what cost.
//! Nothing here names a tool; the task contract supplies the command.

use super::model::{COSTS, EVIDENCE_CLASSES, capabilities_known, level};
use crate::record::{field, record, text, texts, with};
use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::json::{py_blank, py_eq, py_repr, truthy};
use adk_assurance_store::{Record, Result, Store};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Default = (
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static str,
    i64,
    bool,
);

/// (kind, capabilities, evidence class, cost, level, supports incremental).
const DEFAULTS: [Default; 17] = [
    ("unit", &["unit"], "DETERMINISTIC", "low", 1, true),
    (
        "integration",
        &["integration", "behavioral"],
        "DETERMINISTIC",
        "medium",
        2,
        false,
    ),
    (
        "acceptance",
        &["acceptance", "behavioral"],
        "DETERMINISTIC",
        "medium",
        1,
        true,
    ),
    (
        "regression",
        &["regression", "historical_stability"],
        "DETERMINISTIC",
        "medium",
        2,
        true,
    ),
    (
        "property",
        &["property", "invariant", "falsification"],
        "DETERMINISTIC",
        "medium",
        2,
        false,
    ),
    (
        "contract",
        &["contract_compatibility", "schema_compatibility"],
        "DETERMINISTIC",
        "low",
        1,
        true,
    ),
    (
        "schema",
        &["schema_compatibility", "migration_safety"],
        "DETERMINISTIC",
        "low",
        1,
        true,
    ),
    (
        "migration",
        &["migration_safety", "data_preservation"],
        "DETERMINISTIC",
        "high",
        2,
        false,
    ),
    (
        "security",
        &["security", "authorization_boundary"],
        "DETERMINISTIC",
        "medium",
        2,
        false,
    ),
    (
        "architecture",
        &["architecture"],
        "DETERMINISTIC",
        "low",
        1,
        true,
    ),
    (
        "static",
        &["static_analysis"],
        "DETERMINISTIC",
        "low",
        1,
        true,
    ),
    ("coverage", &["coverage"], "MEASURED", "medium", 2, false),
    (
        "reference",
        &["reference_comparison"],
        "DETERMINISTIC",
        "low",
        1,
        true,
    ),
    (
        "mutation",
        &["falsification", "test_strength"],
        "DETERMINISTIC",
        "high",
        3,
        true,
    ),
    (
        "adversarial",
        &["falsification_review"],
        "AGENT_JUDGMENT",
        "high",
        3,
        false,
    ),
    (
        "reference-review",
        &["qualitative_reference_comparison"],
        "AGENT_JUDGMENT",
        "medium",
        3,
        false,
    ),
    ("human", &["human_judgment"], "HUMAN", "manual", 4, false),
];

/// `descriptor_contract`.
pub fn descriptor_contract(data: &Record) -> std::result::Result<(), ControlError> {
    let check = |holds: bool, message: &str| require(holds, "INVALID_CAPABILITY", message);
    let known = |key: &str, allowed: &[&str]| {
        data[key]
            .as_str()
            .is_some_and(|text| allowed.contains(&text))
    };
    let missing: BTreeSet<&str> = ["id", "capabilities", "evidence_class", "cost", "level"]
        .into_iter()
        .filter(|key| !data.contains_key(*key))
        .collect();
    let named = py_repr(&missing.iter().copied().collect::<Vec<_>>().into());
    check(
        missing.is_empty(),
        &format!("Missing verifier capability fields: {named}"),
    )?;
    check(
        data["id"].as_str().is_some_and(|id| !py_blank(id)),
        "Verifier kind must be nonempty text",
    )?;
    check(
        truthy(&data["capabilities"]) && capabilities_known(&data["capabilities"]),
        "Declare at least one known capability",
    )?;
    check(
        known("evidence_class", &EVIDENCE_CLASSES),
        "Unknown evidence class",
    )?;
    check(known("cost", &COSTS), "Unknown cost class")?;
    check(
        (0..=4).any(|known| py_eq(&data["level"], &Value::from(known))),
        "Unknown assurance level",
    )?;
    check(
        data["evidence_class"] != "DETERMINISTIC" || data["cost"] != "manual",
        "A manual verifier cannot declare deterministic evidence",
    )?;
    for key in ["ecosystems", "required_inputs", "produced_artifacts"] {
        let texts = |items: &Vec<Value>| {
            items
                .iter()
                .all(|item| item.as_str().is_some_and(|text| !text.is_empty()))
        };
        check(
            data.get(key)
                .is_none_or(|value| value.as_array().is_some_and(texts)),
            &format!("Invalid list: {key}"),
        )?;
    }
    Ok(())
}

/// `normalized`, over a descriptor that satisfies the contract.
pub fn normalized(data: &Record) -> Result<Record> {
    let capabilities: BTreeSet<String> = texts(data, "capabilities")?.into_iter().collect();
    let listed = |key: &str, default: Value| data.get(key).cloned().unwrap_or(default);
    let none = || Value::Array(Vec::new());
    Ok(record([
        ("id", field(data, "id")?.clone()),
        (
            "capabilities",
            capabilities.into_iter().collect::<Vec<_>>().into(),
        ),
        ("evidence_class", field(data, "evidence_class")?.clone()),
        ("cost", field(data, "cost")?.clone()),
        ("level", field(data, "level")?.clone()),
        (
            "supports_incremental",
            crate::record::flag(data, "supports_incremental").into(),
        ),
        ("ecosystems", listed("ecosystems", vec!["*"].into())),
        ("required_inputs", listed("required_inputs", none())),
        ("produced_artifacts", listed("produced_artifacts", none())),
        (
            "deterministic",
            (text(data, "evidence_class")? == "DETERMINISTIC").into(),
        ),
        ("declared", true.into()),
    ]))
}

/// What the planner needs of a descriptor.
#[derive(Debug, Clone)]
pub struct Descriptor {
    pub capabilities: Vec<String>,
    pub evidence_class: String,
    pub cost: String,
    pub level: i64,
    pub deterministic: bool,
    pub declared: bool,
}

/// The built-in descriptors, overridden only by ones the owner registered.
pub struct Registry(BTreeMap<String, Record>);

impl Registry {
    pub fn new(records: &[Record]) -> Result<Registry> {
        let mut entries = BTreeMap::new();
        for (id, capabilities, evidence_class, cost, level, incremental) in DEFAULTS {
            let descriptor = record([
                ("id", id.into()),
                ("capabilities", capabilities.to_vec().into()),
                ("evidence_class", evidence_class.into()),
                ("cost", cost.into()),
                ("level", level.into()),
                ("supports_incremental", incremental.into()),
            ]);
            entries.insert(id.to_owned(), normalized(&descriptor)?);
        }
        for registered in records {
            descriptor_contract(registered)?;
            entries.insert(text(registered, "id")?.to_owned(), normalized(registered)?);
        }
        Ok(Registry(entries))
    }

    /// `registry_for(plane)`.
    pub fn of(store: &Store) -> Result<Registry> {
        Registry::new(&store.list("verifier_capability")?)
    }

    pub fn describe(&self) -> Vec<Record> {
        self.0.values().cloned().collect()
    }

    pub fn get(&self, kind: &str) -> Result<Descriptor> {
        let Some(entry) = self.0.get(kind) else {
            // `UNDECLARED`: measured, but it proves nothing until somebody registers it.
            return Ok(Descriptor {
                capabilities: Vec::new(),
                evidence_class: "MEASURED".into(),
                cost: "medium".into(),
                level: 1,
                deterministic: false,
                declared: false,
            });
        };
        Ok(Descriptor {
            capabilities: texts(entry, "capabilities")?,
            evidence_class: text(entry, "evidence_class")?.to_owned(),
            cost: text(entry, "cost")?.to_owned(),
            level: level(field(entry, "level")?),
            deterministic: entry["deterministic"] == true,
            declared: true,
        })
    }

    pub fn deterministic_capabilities(&self) -> Result<BTreeSet<String>> {
        let mut all = BTreeSet::new();
        for entry in self.0.values().filter(|e| e["deterministic"] == true) {
            all.extend(texts(entry, "capabilities")?);
        }
        Ok(all)
    }

    /// `service.registry`.
    pub fn view(&self) -> Result<Record> {
        let deterministic: Vec<String> = self.deterministic_capabilities()?.into_iter().collect();
        Ok(with(
            &Record::new(),
            [
                ("verifiers", self.describe().into()),
                ("deterministic_capabilities", deterministic.into()),
                (
                    "note",
                    "a task contract supplies the argv; this describes what each kind proves"
                        .into(),
                ),
            ],
        ))
    }
}
