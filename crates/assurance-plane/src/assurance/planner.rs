//! `planner.py`: the cheapest route that is still sufficient for each obligation.

use super::model::COSTS;
use super::registry::{Descriptor, Registry};
use crate::record::{list, malformed, record, text, texts, with};
use adk_assurance::json::digest;
use adk_assurance_store::{Record, Result};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Given equal cost, a route that tries to break the claim is preferred.
const FALSIFYING: [&str; 5] = [
    "falsification",
    "property",
    "invariant",
    "test_strength",
    "falsification_review",
];

/// A verifier the task declared, with what its kind can prove.
struct Entry {
    digest: String,
    kind: String,
    descriptor: Descriptor,
}

fn pool(task: &Record, registry: &Registry) -> Result<Vec<Entry>> {
    list(task, "verification")?
        .iter()
        .map(|spec| {
            let kind = spec["kind"].as_str().ok_or_else(|| malformed("kind"))?;
            Ok(Entry {
                digest: digest(spec),
                kind: kind.to_owned(),
                descriptor: registry.get(kind)?,
            })
        })
        .collect()
}

/// Shallowest, then deterministic, cheapest, falsifying, and finally by name: this order
/// is the only place where deterministic proof is preferred over judgment.
fn rank<'a>(entry: &'a Entry, capability: &'a str) -> impl Ord + use<'a> {
    let descriptor = &entry.descriptor;
    (
        descriptor.level,
        !descriptor.deterministic,
        COSTS.iter().position(|cost| *cost == descriptor.cost),
        !FALSIFYING.contains(&capability),
        entry.kind.as_str(),
        capability,
    )
}

struct Route {
    level: i64,
    selected: Vec<String>,
    covered: Vec<String>,
    route: String,
    human_required: bool,
    unsatisfiable: Vec<String>,
    deterministic_available: Vec<String>,
}

fn plan_for(
    id: &str,
    acceptable: &[String],
    entries: &[Entry],
    available: Vec<String>,
    floor: i64,
) -> Route {
    if !acceptable.is_empty() && acceptable.iter().all(|name| name == "human_judgment") {
        return Route {
            level: 4,
            selected: vec![format!("human:{id}")],
            covered: vec!["human_judgment".into()],
            route: "human resolution; no automated verifier can settle this claim".into(),
            human_required: true,
            unsatisfiable: vec![],
            deterministic_available: vec![],
        };
    }
    let best = acceptable
        .iter()
        .flat_map(|capability| entries.iter().map(move |entry| (capability, entry)))
        .filter(|(capability, entry)| {
            entry.descriptor.capabilities.contains(capability) && entry.descriptor.level >= floor
        })
        .min_by(|a, b| rank(a.1, a.0).cmp(&rank(b.1, b.0)));
    if let Some((capability, entry)) = best {
        let descriptor = &entry.descriptor;
        return Route {
            level: descriptor.level,
            selected: vec![entry.digest.clone()],
            covered: vec![capability.clone()],
            route: format!(
                "{} supplies {capability} ({}, {} cost)",
                entry.kind, descriptor.evidence_class, descriptor.cost
            ),
            human_required: descriptor.evidence_class == "HUMAN",
            unsatisfiable: vec![],
            deterministic_available: available,
        };
    }
    let mut unsatisfiable = acceptable.to_vec();
    unsatisfiable.sort();
    let named = if unsatisfiable.is_empty() {
        "none declared".into()
    } else {
        unsatisfiable.join(", ")
    };
    Route {
        level: floor,
        selected: vec![],
        covered: vec![],
        route: format!(
            "no declared verifier supplies an acceptable capability at depth {floor} or deeper: {named}"
        ),
        human_required: false,
        unsatisfiable,
        deterministic_available: available,
    }
}

/// `plan`: a route for every obligation; a contract one keeps the verifiers it names.
pub fn plan(
    task: &Record,
    obligations: &[Record],
    registry: &Registry,
    floors: &BTreeMap<String, i64>,
) -> Result<Vec<Record>> {
    let entries = pool(task, registry)?;
    let deterministic = registry.deterministic_capabilities()?;
    let mut result = Vec::new();
    for obligation in obligations {
        let id = text(obligation, "id")?;
        let acceptable: BTreeSet<String> = texts(obligation, "acceptable_proof_capabilities")?
            .into_iter()
            .collect();
        let available: Vec<String> = acceptable.intersection(&deterministic).cloned().collect();
        let acceptable: Vec<String> = acceptable.into_iter().collect();
        let mut route = if text(obligation, "derivation")? == "CONTRACT" {
            let selected = texts(obligation, "required_verifiers")?;
            let level = entries
                .iter()
                .filter(|entry| selected.contains(&entry.digest))
                .map(|entry| entry.descriptor.level)
                .max();
            Route {
                level: level.unwrap_or(1),
                selected,
                covered: acceptable,
                route: "verifiers the task contract bound to this acceptance criterion".into(),
                human_required: false,
                unsatisfiable: vec![],
                deterministic_available: available,
            }
        } else {
            let floor = floors.get(id).copied().unwrap_or(1);
            plan_for(id, &acceptable, &entries, available, floor)
        };
        route.selected.sort();
        let selected = Value::from(route.selected);
        let plan = record([
            ("level", route.level.into()),
            ("selected", selected.clone()),
            ("covered", route.covered.into()),
            ("route", route.route.into()),
            ("human_required", route.human_required.into()),
            ("unsatisfiable", route.unsatisfiable.into()),
            (
                "deterministic_available",
                route.deterministic_available.into(),
            ),
        ]);
        result.push(with(
            obligation,
            [
                ("required_verifiers", selected),
                ("plan", plan.into()),
                ("level", route.level.into()),
            ],
        ));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cheapest_route_that_tries_to_break_the_claim_comes_first() {
        let entry = |kind: &str, cost: &str| Entry {
            digest: String::new(),
            kind: kind.into(),
            descriptor: Descriptor {
                capabilities: Vec::new(),
                evidence_class: "MEASURED".into(),
                cost: cost.into(),
                level: 2,
                deterministic: false,
                declared: true,
            },
        };
        let (low, high) = (entry("z", "low"), entry("a", "high"));
        let (medium, plain) = (entry("z", "medium"), entry("a", "low"));
        assert!(rank(&low, "unit") < rank(&high, "unit"));
        assert!(rank(&medium, "unit") < rank(&high, "unit"));
        assert!(rank(&low, "property") < rank(&plain, "behavior"));
    }
}
