//! `knowledge.py`: the specialised graphs, their claims and their dispositions.

use crate::contract::{GRAPHS, RELATIONS, entity_contract};
use crate::plane::Env;
use crate::record::{field, flag, integer, list, record, text, texts, version, with};
use crate::verification;
use adk_assurance::ControlError;
use adk_assurance::authority::{Authority, Disposition, LIFECYCLES, StoredClaim, decide_claim};
use adk_assurance::error::require;
use adk_assurance::json::{py_blank, py_eq, py_repr, py_str};
use adk_assurance_store::{Record, Result, Store, StoreError};
use serde_json::Value;
pub(crate) use sql::edges;
use sql::{edge, matching, targets};
use std::cell::RefCell;
use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};

/// The few statements that are not record reads, over the store's own connection.
mod sql {
    use super::*;

    pub fn edges(store: &Store, relation: Option<&str>) -> Result<Vec<(String, String)>> {
        let mut statement = store
            .connection()
            .prepare("SELECT source,target FROM edges WHERE ?1 IS NULL OR relation=?1")?;
        let rows = statement.query_map([relation], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn targets(store: &Store, source: &str) -> Result<Vec<String>> {
        let mut statement = store
            .connection()
            .prepare("SELECT target FROM edges WHERE source=? AND relation='depends_on'")?;
        let rows = statement.query_map([source], |row| row.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn edge(store: &Store, ends: [&str; 3]) -> Result<Option<String>> {
        let mut statement = store
            .connection()
            .prepare("SELECT id FROM edges WHERE source=? AND target=? AND relation=?")?;
        let mut rows = statement.query(ends)?;
        Ok(match rows.next()? {
            Some(row) => Some(row.get(0)?),
            None => None,
        })
    }

    pub fn matching(store: &Store, term: &str) -> Result<HashSet<String>> {
        let mut statement = store
            .connection()
            .prepare("SELECT id FROM search WHERE search MATCH ?")?;
        let rows = statement.query_map([term], |row| row.get(0))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
}

fn active(entity: &Record) -> Result<bool> {
    Ok(text(entity, "lifecycle")? == "ACTIVE")
}

/// An `expected_version` argument. Whatever is not a whole number matches no version.
fn expected(value: Option<Value>) -> Option<i64> {
    match value {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_i64()
                .or_else(|| {
                    value
                        .as_f64()
                        .filter(|n| n.fract() == 0.0 && n.abs() < 9e15)
                        .map(|n| n as i64)
                })
                .unwrap_or(i64::MIN),
        ),
    }
}

/// `Knowledge.apply`: one reviewed changeset against a known knowledge version.
pub fn apply(
    store: &mut Store,
    changes: &[Record],
    base_version: i64,
    reason: &str,
    actor: &str,
) -> Result<Record> {
    store.transaction(|store| changeset(store, changes, base_version, reason, actor))
}

/// What [`apply`] does, inside the transaction of its caller.
pub(crate) fn changeset(
    store: &mut Store,
    changes: &[Record],
    base_version: i64,
    reason: &str,
    actor: &str,
) -> Result<Record> {
    require(
        !py_blank(reason) && !changes.is_empty(),
        "INVALID_CHANGESET",
        "Reason and changes are required",
    )?;
    require(
        store.knowledge_version()? == base_version,
        "VERSION_CONFLICT",
        "Knowledge version changed; reconcile before retry",
    )?;
    store.bump()?;
    let mut entities = Vec::new();
    for change in changes {
        let mut data = change.clone();
        let expected = expected(data.shift_remove("expected_version"));
        entity_contract(&data)?;
        data.entry("lifecycle").or_insert("ACTIVE".into());
        data.entry("stale").or_insert(false.into());
        if flag(&data, "id") {
            let id = data["id"]
                .as_str()
                .ok_or_else(|| ControlError::new("INVALID_ID", "Record id must be a string"))?;
            let previous = store.get(id, Some("entity"))?;
            require(
                active(&previous)? || !active(&data)?,
                "RESURRECTION_BLOCKED",
                "Retired identities cannot be implicitly reactivated; create an explicit reviewed replacement",
            )?;
        }
        entities.push(store.put("entity", &data, expected, actor)?);
    }
    for (source, target) in edges(store, Some("depends_on"))? {
        let left = store.get(&source, Some("entity"))?;
        let right = store.get(&target, Some("entity"))?;
        require(
            !active(&left)? || active(&right)?,
            "RETIRED_DEPENDENCY",
            "Retire or replace active dependents in the same changeset",
        )?;
    }
    let ids: Vec<Value> = entities.iter().map(|entity| entity["id"].clone()).collect();
    let changeset = record([
        ("base_version", base_version.into()),
        ("reason", reason.into()),
        ("actor", actor.into()),
        ("entities", ids.into()),
        ("status", "APPLIED".into()),
    ]);
    let changeset = store.put("changeset", &changeset, None, actor)?;
    Ok(record([
        ("changeset", changeset.into()),
        ("entities", entities.into()),
        ("knowledge_version", store.knowledge_version()?.into()),
    ]))
}

/// The graph a relation's target has to belong to, when it is constrained.
pub(crate) fn target_graph(relation: &str) -> Option<&'static str> {
    match relation {
        "implemented_by" => Some("code"),
        "verified_by" | "evidenced_by" => Some("evidence"),
        "claimed_by" => Some("execution"),
        "blocked_by" => Some("decision"),
        _ => None,
    }
}

/// `Knowledge.link`: one edge, refused when it would depend on retired knowledge or close
/// a dependency cycle. An edge that already exists is returned as it is.
pub fn link(store: &mut Store, source: &str, target: &str, relation: &str) -> Result<Record> {
    require(
        RELATIONS.contains(&relation) && source != target,
        "INVALID_EDGE",
        "Unknown relation or self edge",
    )?;
    store.transaction(|store| {
        let left = store.get(source, Some("entity"))?;
        let right = store.get(target, Some("entity"))?;
        if relation == "depends_on" {
            require(
                !active(&left)? || active(&right)?,
                "RETIRED_DEPENDENCY",
                "Active knowledge cannot depend on retired knowledge",
            )?;
            let mut visited = HashSet::new();
            let mut pending = vec![target.to_owned()];
            while let Some(current) = pending.pop() {
                if visited.insert(current.clone()) {
                    pending.extend(targets(store, &current)?);
                }
            }
            require(!visited.contains(source), "CYCLE", "Dependency cycle")?;
        }
        if let Some(graph) = target_graph(relation) {
            require(
                text(&right, "graph")? == graph,
                "INVALID_EDGE",
                "Relationship target belongs to a different graph",
            )?;
        }
        let described = |id: String| {
            record([
                ("id", id.into()),
                ("source", source.into()),
                ("target", target.into()),
                ("relation", relation.into()),
            ])
        };
        if let Some(existing) = edge(store, [source, target, relation])? {
            return Ok(described(existing));
        }
        let id = store.uid("EDGE")?;
        store.connection().execute(
            "INSERT INTO edges VALUES (?,?,?,?)",
            [id.as_str(), source, target, relation],
        )?;
        store.bump()?;
        let added = described(id);
        store.event("local", "edge.add", &added)?;
        Ok(added)
    })
}

/// The arguments of `Knowledge.query`, with v2's defaults.
#[derive(Debug, Clone)]
pub struct Query {
    pub text: String,
    pub graph: Option<String>,
    pub historical: bool,
    pub limit: i64,
    pub at_version: Option<i64>,
}

impl Default for Query {
    fn default() -> Self {
        Query {
            text: String::new(),
            graph: None,
            historical: false,
            limit: 50,
            at_version: None,
        }
    }
}

/// `str.casefold()` for the folds that differ from lower case in ordinary text.
fn casefold(text: &str) -> String {
    text.to_lowercase().replace('ß', "ss").replace('ς', "σ")
}

/// `Knowledge.query`.
pub fn query(store: &Store, query: &Query) -> Result<Vec<Record>> {
    require(
        (1..=500).contains(&query.limit)
            && query
                .graph
                .as_deref()
                .is_none_or(|graph| GRAPHS.contains(&graph)),
        "INVALID_QUERY",
        "Invalid graph or limit",
    )?;
    let mut found = every(store, query)?;
    found.truncate(query.limit as usize);
    Ok(found)
}

/// Everything that a query matches, by identifier. The identifiers are random, so whoever
/// keeps only some of them orders them first.
pub(crate) fn every(store: &Store, query: &Query) -> Result<Vec<Record>> {
    if let Some(at) = query.at_version {
        require(
            0 <= at && at <= store.knowledge_version()?,
            "INVALID_QUERY",
            "Unknown knowledge revision",
        )?;
    }
    let entities = match query.at_version {
        None => store.list("entity")?,
        Some(at) => store.entities_at(at)?,
    };
    let matches = if !py_blank(&query.text) && query.at_version.is_none() {
        // A literal phrase, so the text never becomes FTS syntax.
        let term = format!("\"{}\"", query.text.replace('"', "\"\""));
        Some(matching(store, &term)?)
    } else {
        None
    };
    let wanted = casefold(&query.text);
    let mut found = Vec::new();
    for entity in entities {
        let current = active(&entity)? && !flag(&entity, "stale");
        let kept = matches
            .as_ref()
            .is_none_or(|ids| entity["id"].as_str().is_some_and(|id| ids.contains(id)))
            && (query.at_version.is_none()
                || casefold(&py_repr(&Value::Object(entity.clone()))).contains(&wanted))
            && query
                .graph
                .as_deref()
                .is_none_or(|graph| entity.get("graph").and_then(Value::as_str) == Some(graph))
            && (query.historical || current);
        if kept {
            found.push(entity);
        }
    }
    Ok(found)
}

/// `Knowledge.impact`: what reaches (`in`) or is reached from (`out`) an entity.
pub fn impact(store: &Store, id: &str, direction: &str, depth: i64) -> Result<Vec<Record>> {
    store.get(id, Some("entity"))?;
    require(
        matches!(direction, "in" | "out") && (0..=20).contains(&depth),
        "INVALID_QUERY",
        "Invalid traversal",
    )?;
    let steps = edges(store, None)?;
    let mut visited = BTreeSet::from([id.to_owned()]);
    let mut frontier = visited.clone();
    for _ in 0..depth {
        frontier = steps
            .iter()
            .map(|(source, target)| match direction {
                "out" => (source, target),
                _ => (target, source),
            })
            .filter(|(before, after)| frontier.contains(*before) && !visited.contains(*after))
            .map(|(_, after)| after.clone())
            .collect();
        if frontier.is_empty() {
            break;
        }
        visited.extend(frontier.iter().cloned());
    }
    visited.remove(id);
    visited
        .iter()
        .map(|id| store.get(id, Some("entity")))
        .collect()
}

fn stored_claim(claim: &Record) -> Result<StoredClaim> {
    let authority = text(claim, "authority")?;
    let disposition = text(claim, "disposition")?;
    Ok(StoredClaim {
        id: text(claim, "id")?.to_owned(),
        subject: field(claim, "subject")?.clone(),
        predicate: field(claim, "predicate")?.clone(),
        value: field(claim, "value")?.clone(),
        authority: Authority::parse(authority)
            .ok_or_else(|| crate::record::malformed("claim authority"))?,
        disposition: [
            Disposition::Canonical,
            Disposition::Candidate,
            Disposition::Conflicting,
            Disposition::Rejected,
            Disposition::Superseded,
            Disposition::Stale,
        ]
        .into_iter()
        .find(|known| known.as_str() == disposition)
        .ok_or_else(|| crate::record::malformed("claim disposition"))?,
    })
}

/// One `evidence_refs` entry: it must prove an acceptance criterion of a task that names
/// the claim's subject, and still be current.
///
/// `measured` keeps the binding of each task: measuring one reads every file it depends on,
/// and a claim may cite many proofs of the same task while the store is locked.
fn cited_evidence(
    env: &Env,
    store: &Store,
    data: &Record,
    reference: &Value,
    measured: &mut HashMap<String, Value>,
) -> Result<()> {
    let id = reference.as_str().unwrap_or_default();
    let evidence = store.get(id, Some("evidence"))?;
    let task = store.get(text(&evidence, "task_id")?, Some("task"))?;
    let index = data.get("acceptance_index").unwrap_or(&Value::Null);
    require(
        list(&task, "requirements")?.contains(&data["subject"])
            && list(&evidence, "acceptance")?
                .iter()
                .any(|cited| py_eq(cited, index)),
        "UNRELATED_EVIDENCE",
        "Claim must cite an acceptance criterion for its requirement",
    )?;
    let mut current = text(&evidence, "result")? == "PASS" && !flag(&evidence, "stale");
    if current {
        let binding = match measured.entry(text(&task, "id")?.to_owned()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(missing) => missing.insert(verification::binding(env, store, &task)?),
        };
        current = verification::fresh(env, &evidence, binding)?;
    }
    require(
        current,
        "UNPROVEN_CLAIM",
        "Claim evidence is not current or its artifact was changed",
    )?;
    Ok(())
}

/// `Knowledge.claim`. The decision itself is `authority::decide_claim`.
pub fn claim(env: &Env, store: &mut Store, data: &Record) -> Result<Record> {
    store.transaction(|store| submit(env, store, data))
}

/// What [`claim`] does, inside the transaction of its caller.
pub(crate) fn submit(env: &Env, store: &mut Store, data: &Record) -> Result<Record> {
    let subject = data
        .get("subject")
        .map(|subject| store.get(subject.as_str().unwrap_or_default(), Some("entity")));
    let lifecycle = match subject {
        Some(Ok(subject)) => Some(text(&subject, "lifecycle")?.to_owned()),
        Some(Err(StoreError::Control(_))) | None => None,
        Some(Err(error)) => return Err(error),
    };
    let claims = store.list("claim")?;
    let existing = claims
        .iter()
        .map(stored_claim)
        .collect::<Result<Vec<_>>>()?;
    // The pure decision only knows refusals; any other failure is carried past it.
    let failure = RefCell::new(None);
    let unreadable = || ControlError::new("EVIDENCE_UNREADABLE", "unreadable");
    let decision = {
        let shared: &Store = store;
        let check = |data: &Record| {
            let mut measured = HashMap::new();
            // `decide_claim` has already refused anything but a list of texts.
            for reference in list(data, "evidence_refs").map_err(|_| unreadable())? {
                match cited_evidence(env, shared, data, reference, &mut measured) {
                    Ok(()) => {}
                    Err(StoreError::Control(refusal)) => return Err(refusal),
                    Err(other) => {
                        *failure.borrow_mut() = Some(other);
                        return Err(unreadable());
                    }
                }
            }
            Ok(())
        };
        decide(data, lifecycle.as_deref(), &existing, &check)
    };
    if let Some(error) = failure.into_inner() {
        return Err(error);
    }
    let decision = decision?;
    let claim = store.put(
        "claim",
        &with(
            data,
            [
                ("conflicts", decision.conflicts.clone().into()),
                ("disposition", decision.disposition.as_str().into()),
            ],
        ),
        None,
        "local",
    )?;
    for (id, disposition) in &decision.updates {
        let old = claims
            .iter()
            .find(|claim| claim["id"] == id.as_str())
            .ok_or_else(|| crate::record::malformed("claim"))?;
        let mut conflicts = texts(old, "conflicts")?;
        conflicts.push(text(&claim, "id")?.to_owned());
        let mut seen = HashSet::new();
        conflicts.retain(|id| seen.insert(id.clone()));
        store.put(
            "claim",
            &with(
                old,
                [
                    ("conflicts", conflicts.into()),
                    ("disposition", disposition.as_str().into()),
                ],
            ),
            Some(version(old)?),
            "local",
        )?;
    }
    store.bump()?;
    Ok(claim)
}

/// `decide_claim`, naming the missing subject as the store does.
fn decide(
    data: &Record,
    lifecycle: Option<&str>,
    existing: &[StoredClaim],
    check: &dyn Fn(&Record) -> std::result::Result<(), ControlError>,
) -> Result<adk_assurance::authority::ClaimDecision> {
    decide_claim(data, lifecycle, existing, check).map_err(|refusal| {
        if refusal.code == "NOT_FOUND" && lifecycle.is_none() {
            let subject = py_str(&data["subject"]);
            return ControlError::new("NOT_FOUND", format!("Record not found: {subject}")).into();
        }
        refusal.into()
    })
}

/// `Knowledge.resolve_claim`: the owner makes one claim canonical.
pub fn resolve_claim(store: &mut Store, id: &str, reason: &str) -> Result<Record> {
    store.transaction(|store| promote(store, id, reason))
}

/// What [`resolve_claim`] does, inside the transaction of its caller.
pub(crate) fn promote(store: &mut Store, id: &str, reason: &str) -> Result<Record> {
    require(
        !py_blank(reason),
        "DECISION_REQUIRED",
        "Claim resolution needs an owner decision",
    )?;
    let claim = store.get(id, Some("claim"))?;
    let subject = store.get(text(&claim, "subject")?, Some("entity"))?;
    require(
        active(&subject)? && !flag(&subject, "stale"),
        "STALE_CONTEXT",
        "Cannot promote retired or stale intent",
    )?;
    for other in store.list("claim")? {
        if other["id"] != claim["id"]
            && field(&other, "subject")? == &claim["subject"]
            && py_eq(field(&other, "predicate")?, &claim["predicate"])
        {
            store.put(
                "claim",
                &with(&other, [("disposition", "SUPERSEDED".into())]),
                Some(version(&other)?),
                "local-owner",
            )?;
        }
    }
    store.bump()?;
    store.put(
        "decision",
        &record([
            ("claim_id", id.into()),
            ("reason", reason.into()),
            ("state", "DECIDED".into()),
            ("authority", "human".into()),
        ]),
        None,
        "local-owner",
    )?;
    store.put(
        "claim",
        &with(
            &claim,
            [
                ("disposition", "CANONICAL".into()),
                ("original_authority", claim["authority"].clone()),
                ("authority", "human".into()),
                ("observation", "DECLARED".into()),
                ("evidence_refs", Vec::<Value>::new().into()),
                ("resolution_reason", reason.into()),
            ],
        ),
        Some(version(&claim)?),
        "local-owner",
    )
}

/// `Knowledge.lifecycle`: retire an entity, and say what depended on it.
pub fn lifecycle(store: &mut Store, id: &str, state: &str, reason: &str) -> Result<Record> {
    require(
        state != "ACTIVE" && LIFECYCLES.contains(&state) && !py_blank(reason),
        "INVALID_LIFECYCLE",
        "A non-active state and reason are required",
    )?;
    let entity = store.get(id, Some("entity"))?;
    let change = with(
        &entity,
        [
            ("lifecycle", state.into()),
            ("lifecycle_reason", reason.into()),
            ("expected_version", integer(&entity, "version")?.into()),
        ],
    );
    let base = store.knowledge_version()?;
    let result = apply(store, &[change], base, reason, "local")?;
    let affected = impact(store, id, "in", 4)?;
    Ok(with(&result, [("affected", affected.into())]))
}
