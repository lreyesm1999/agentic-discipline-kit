//! What an import changes in a store, and the transaction that does it.

use super::plan::{
    CONTEXT_CONTRACT, ENTITY, ImportPlan, Item, RESEARCH_FINDING, RESEARCH_SOURCE, Relation,
    cyclic, loosens, record_id,
};
use super::{Finding, MAX_STORED_FINDINGS, Report, Subject};
use crate::contract::entity_contract;
use crate::knowledge::target_graph;
use crate::questions::is_settled;
use crate::record::{list, record, text, version, with};
use crate::{Record, Result, Store};
use adk_assurance::json::{encode, object};
use adk_knowledge::contract::ContextContract;
use adk_knowledge::contradictions::MODEL_REVIEW;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};

/// Who the audit log says wrote what an import brought.
const ACTOR: &str = "knowledge-import";
/// The blockers that make a record not current, so a task cannot rest on it.
const NOT_CURRENT: [&str; 5] = [
    "contradicted",
    "unsupported",
    "stale",
    "needs_revalidation",
    "superseded",
];

/// Those that also keep a requirement from being current: a task is not ready on what its
/// own source does not call settled. Readiness looks only at `stale`, in v2 as well.
const NOT_SETTLED: [&str; 3] = ["blocked", "ambiguous", "assumption"];

struct Change {
    kind: &'static str,
    record: Record,
    expected: Option<i64>,
}

/// Source, target and relation of a row of the graph.
type Link = (String, String, String);

struct Merge {
    changes: Vec<Change>,
    links: Vec<Link>,
    report: Report,
}

/// What the store has for an item.
enum Stored {
    Nothing,
    /// As the last import left it.
    Imported(Record),
    /// Not for an import to write.
    Frozen(&'static str, &'static str, Record),
}

fn is(record: &Record, key: &str, value: &str) -> bool {
    record.get(key).and_then(Value::as_str) == Some(value)
}

/// The record at this identity, whatever its kind.
fn anywhere(store: &Store, id: &str) -> Result<Option<Record>> {
    match store.get(id, None) {
        Ok(record) => Ok(Some(record)),
        Err(error) if error.code() == Some("NOT_FOUND") => Ok(None),
        Err(error) => Err(error),
    }
}

/// `imports` has the records of the item's kind that come from this repository.
fn stored(store: &Store, imports: &HashMap<String, (&str, Record)>, item: &Item) -> Result<Stored> {
    let Some((kind, found)) = imports.get(&item.record_id) else {
        return Ok(match anywhere(store, &item.record_id)? {
            None => Stored::Nothing,
            Some(other) => Stored::Frozen(
                "NATIVE_RECORD",
                "Another record of ADK has this identity",
                other,
            ),
        });
    };
    let frozen = |code, detail| Ok(Stored::Frozen(code, detail, found.clone()));
    if found.get("import_version") != found.get("version") {
        return frozen(
            "CHANGED_IN_ADK",
            "The record was changed or retired in ADK, and that stands",
        );
    }
    if *kind != item.kind || found.get("type") != item.content.get("type") {
        return frozen("TYPE_CHANGED", "The node was imported with another type");
    }
    if item.kind == CONTEXT_CONTRACT {
        let read = |record: &Record| {
            ContextContract::from_json(record.get("contract").unwrap_or(&Value::Null))
        };
        if loosens(&read(found)?, &read(&item.content)?) {
            return frozen(
                "LOOSE_CONTRACT",
                "The contract would admit what the imported one keeps out",
            );
        }
    }
    Ok(Stored::Imported(found.clone()))
}

/// Every record that came from `repo`.
fn imported(store: &Store, repo: &str) -> Result<HashMap<String, (&'static str, Record)>> {
    let mut found = HashMap::new();
    for kind in [ENTITY, RESEARCH_SOURCE, RESEARCH_FINDING, CONTEXT_CONTRACT] {
        let subject = match kind {
            CONTEXT_CONTRACT => Subject::Contract,
            _ => Subject::Node,
        };
        for record in store.list(kind)? {
            let id = text(&record, "id")?;
            // An `origin` can be written by hand; the identity has to agree with it.
            let origin = record.get("origin").unwrap_or(&Value::Null);
            let node = origin["node_id"].as_str().unwrap_or_default();
            if origin["repo"] == repo && record_id(repo, subject, node) == id {
                found.insert(id.to_owned(), (kind, record));
            }
        }
    }
    Ok(found)
}

/// The relations an item has now, and those it had: a relation that the export no longer
/// has is kept, marked as such.
fn relations(
    item: &Item,
    before: &[Value],
    accepted: &dyn Fn(&str) -> bool,
) -> (Value, Vec<String>) {
    let now = item.relations.iter().filter(|r| accepted(&r.target_record));
    let mut all: Vec<Value> = now
        .map(|relation| {
            object([
                ("relation", relation.relation.as_str().into()),
                ("target", relation.target_record.as_str().into()),
                ("target_node", relation.target.as_str().into()),
                ("confidence", relation.confidence.into()),
                ("payload", relation.payload.clone().into()),
                ("in_source", true.into()),
            ])
        })
        .collect();
    let key = |relation: &Value| {
        let part = |name: &str| relation[name].as_str().unwrap_or_default().to_owned();
        (part("relation"), part("target_node"))
    };
    let present: HashSet<(String, String)> = all.iter().map(key).collect();
    let mut gone = Vec::new();
    for relation in before {
        let (name, target) = key(relation);
        if !present.contains(&(name.clone(), target.clone())) {
            gone.push(format!("{} {name} {target}", item.id));
            let mut relation = relation.clone();
            relation["in_source"] = false.into();
            all.push(relation);
        }
    }
    all.sort_by_cached_key(key);
    (all.into(), gone)
}

/// The record an item becomes, over the one it was. Blocks, obligations and relations are
/// added to those already there.
fn next(
    item: &Item,
    before: Option<&Record>,
    accepted: &dyn Fn(&str) -> bool,
    kept: &mut Vec<Finding>,
) -> Result<Record> {
    let previous = |key: &str| match before {
        Some(before) => list(before, key),
        None => Ok(&[][..]),
    };
    let mut keep = |id: &str, subject, code, detail| {
        kept.push(Finding::new(subject, id, code, detail));
    };
    // The same content seen at another commit, or only stamped again, is not a new version.
    let same = before.filter(|before| {
        before["origin"]["content_hash"] == item.content["origin"]["content_hash"]
    });
    let mut blockers: BTreeSet<&str> = item.blockers.clone();
    // The owner answered for this text and for no other.
    if let Some(same) = same {
        blockers.retain(|blocker| {
            let settled = is_settled(same, blocker);
            if settled {
                let detail = format!("The owner settled {blocker} for this same text");
                keep(&item.id, item.subject, "BLOCK_SETTLED", detail);
            }
            !settled
        });
    }
    for blocker in previous("blockers")?.iter().filter_map(Value::as_str) {
        if blockers.insert(blocker) {
            let detail = format!("The export no longer says {blocker}; only the owner clears it");
            keep(&item.id, item.subject, "BLOCK_KEPT", detail);
        }
    }
    let mut obligations = previous("obligations")?.to_vec();
    if obligations
        .iter()
        .any(|old| Some(old) != item.obligation.as_ref())
    {
        let detail = "A mandatory rule imported before stays next to the current one";
        keep(&item.id, item.subject, "OBLIGATION_KEPT", detail.into());
    }
    if let Some(new) = item
        .obligation
        .as_ref()
        .filter(|new| !obligations.contains(new))
    {
        obligations.push(new.clone());
    }
    let (relations, gone) = relations(item, previous("relations")?, accepted);
    for name in gone {
        let detail = "The export no longer has this relation";
        keep(&name, Subject::Relation, "RELATION_KEPT", detail.into());
    }
    let content = same.unwrap_or(&item.content);
    let has = |any: &[&str]| any.iter().any(|blocker| blockers.contains(blocker));
    let is_stale = has(&NOT_CURRENT) || (is(content, "graph", "requirement") && has(&NOT_SETTLED));
    Ok(with(
        content,
        [
            ("stale", is_stale.into()),
            ("blockers", blockers.into_iter().collect()),
            ("obligations", obligations.into()),
            ("relations", relations),
        ],
    ))
}

/// Compares a plan with a store, without writing.
fn merge(store: &Store, plan: &ImportPlan) -> Result<Merge> {
    let imports = imported(store, &plan.source.repo)?;
    let mut report = Report {
        nodes: plan.nodes,
        relations: plan.relations,
        contracts: plan.contracts,
        rejected: plan.rejected.clone(),
        downgraded: plan.downgraded.clone(),
        blocking_unknowns: plan.blocking_unknowns.clone(),
        knowledge_version: store.knowledge_version()?,
        ..Report::default()
    };
    for (id, (kind, record)) in &imports {
        if !plan.named.contains(id) {
            let subject = match *kind {
                CONTEXT_CONTRACT => Subject::Contract,
                _ => Subject::Node,
            };
            let node = record["origin"]["node_id"].as_str().unwrap_or_default();
            let detail = "It stays as it was imported; retire it in ADK if it no longer holds";
            let finding = Finding::new(subject, node, "NOT_IN_EXPORT", detail);
            report.absent.push(finding);
        }
    }
    report.absent.sort();

    let found = plan
        .items
        .iter()
        .map(|item| stored(store, &imports, item))
        .collect::<Result<Vec<_>>>()?;
    let foreign: HashSet<&str> = plan
        .items
        .iter()
        .zip(&found)
        .filter(|(_, found)| matches!(found, Stored::Frozen("NATIVE_RECORD", ..)))
        .map(|(item, _)| item.record_id.as_str())
        .collect();
    // What the ends of a relation are in the store once the import is done.
    let ends: HashMap<&str, &Record> = plan
        .items
        .iter()
        .zip(&found)
        .map(|(item, found)| match found {
            Stored::Frozen(_, _, record) => (item.record_id.as_str(), record),
            _ => (item.record_id.as_str(), &item.content),
        })
        .collect();

    let mut changes = Vec::new();
    let mut wanted: Vec<(Link, String)> = Vec::new();
    for (item, found) in plan.items.iter().zip(&found) {
        let before = match found {
            Stored::Frozen(code, detail, _) => {
                let kept = |subject, id: &str| Finding::new(subject, id, code, *detail);
                report.kept.push(kept(item.subject, &item.id));
                let relations = item.relations.iter();
                let relations = relations.map(|r| kept(Subject::Relation, &r.name(&item.id)));
                report.kept.extend(relations);
                continue;
            }
            Stored::Imported(before) => Some(before),
            Stored::Nothing => None,
        };
        for relation in &item.relations {
            let name = relation.name(&item.id);
            let target = relation.target_record.as_str();
            if foreign.contains(target) {
                let detail = "The target is a record that no import may use";
                let finding = Finding::new(Subject::Relation, &name, "NATIVE_RECORD", detail);
                report.rejected.push(finding);
                continue;
            }
            match linkable(&item.content, relation, ends[target]) {
                Linkable::Yes => {
                    let relation = relation.relation.clone();
                    let link = (item.record_id.clone(), target.to_owned(), relation);
                    wanted.push((link, name));
                }
                Linkable::OutsideTheGraph => {}
                Linkable::No(code, detail) => {
                    let finding = Finding::new(Subject::Relation, &name, code, detail);
                    report.downgraded.push(finding);
                }
            }
        }
        let accepted = |target: &str| !foreign.contains(target);
        let mut record = next(item, before, &accepted, &mut report.kept)?;
        record.insert("id".into(), item.record_id.as_str().into());
        let expected = before.map(version).transpose()?;
        if before
            .is_some_and(|before| encode(&before.clone().into()) == encode(&record.clone().into()))
        {
            report.unchanged += 1;
            continue;
        }
        record.insert("import_version".into(), (expected.unwrap_or(0) + 1).into());
        match expected {
            None => report.created.push(item.record_id.clone()),
            Some(_) => report.updated.push(item.record_id.clone()),
        }
        changes.push(Change {
            kind: item.kind,
            record,
            expected,
        });
    }
    let links = links(store, wanted, &mut report)?;
    report.linked = links.len();
    Ok(Merge {
        changes,
        links,
        report,
    })
}

enum Linkable {
    Yes,
    /// One end is not an entity. The relation is in the record of its source.
    OutsideTheGraph,
    No(&'static str, &'static str),
}

/// Whether a relation can also be a row of the graph, under the rules `knowledge::link` has.
fn linkable(source: &Record, relation: &Relation, target: &Record) -> Linkable {
    let origin = relation.payload.get("origin").and_then(Value::as_str);
    let relation = relation.relation.as_str();
    let graph = target.get("graph").and_then(Value::as_str);
    if target_graph(relation).is_some_and(|needed| graph != Some(needed)) {
        return Linkable::No(
            "NOT_PROOF",
            "Kept as documentation: the target is not what this relation needs in ADK",
        );
    }
    if relation == "resolves" {
        return Linkable::No(
            "RESOLUTION_NOT_ACCEPTED",
            "Kept as documentation: only the owner settles a conflict",
        );
    }
    // A row of the graph says only that there is a conflict, and not who thinks so.
    if relation == "contradicts" && origin == Some(MODEL_REVIEW) {
        return Linkable::No(
            "REVIEW_NOT_CONFIRMED",
            "Kept as documentation: a model proposed this conflict and nobody confirmed it",
        );
    }
    if !source.contains_key("graph") || graph.is_none() {
        return Linkable::OutsideTheGraph;
    }
    if relation == "depends_on" && !is(target, "lifecycle", "ACTIVE") {
        return Linkable::No(
            "RETIRED_DEPENDENCY",
            "Kept as documentation: the target was retired in ADK",
        );
    }
    Linkable::Yes
}

/// The rows that are not there yet and close no cycle with those that are.
fn links(store: &Store, wanted: Vec<(Link, String)>, report: &mut Report) -> Result<Vec<Link>> {
    let mut statement = store
        .connection()
        .prepare("SELECT source,target,relation FROM edges")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
    let present = rows.collect::<std::result::Result<HashSet<Link>, _>>()?;
    let (mut new, mut names) = (Vec::new(), Vec::new());
    for (link, name) in wanted {
        if !present.contains(&link) {
            new.push(link);
            names.push(name);
        }
    }
    let depends = |link: &&Link| link.2 == "depends_on";
    let steps: Vec<(&str, &str)> = present
        .iter()
        .chain(&new)
        .filter(depends)
        .map(|(source, target, _)| (source.as_str(), target.as_str()))
        .collect();
    let looping = cyclic(&steps);
    let mut free = Vec::new();
    for (link, name) in new.iter().zip(names) {
        let (source, target) = (link.0.as_str(), link.1.as_str());
        if depends(&link) && looping.contains(source) && looping.contains(target) {
            let detail = "Kept as documentation: with what ADK has it would close a cycle";
            let finding = Finding::new(Subject::Relation, &name, "CYCLE", detail);
            report.downgraded.push(finding);
        } else {
            free.push(link.clone());
        }
    }
    Ok(free)
}

/// What [`apply`] would answer now. Nothing is written.
pub fn preview(store: &Store, plan: &ImportPlan) -> Result<Report> {
    Ok(merge(store, plan)?.report)
}

/// Writes a plan in one transaction. Importing the same again writes nothing.
///
/// Each new version of a node is a new version of its record, so the store's history links
/// it to the one before. The entities go in a `changeset`, which can be rolled back like
/// any other; the `import_batch` says where they came from and what was not taken.
pub fn apply(store: &mut Store, plan: &ImportPlan) -> Result<Report> {
    store.transaction(|store| {
        let Merge {
            changes,
            links,
            mut report,
        } = merge(store, plan)?;
        let writes = !changes.is_empty() || !links.is_empty();
        if !writes && recorded(store, plan)? {
            return Ok(report);
        }
        let base_version = store.knowledge_version()?;
        if writes {
            store.bump()?;
        }
        let mut entities: Vec<Value> = Vec::new();
        for change in &changes {
            if change.kind == ENTITY {
                entity_contract(&change.record)?;
                entities.push(change.record["id"].clone());
            }
            store.put(change.kind, &change.record, change.expected, ACTOR)?;
        }
        for (source, target, relation) in &links {
            let id = store.uid("EDGE")?;
            store.connection().execute(
                "INSERT INTO edges VALUES (?,?,?,?)",
                [&id, source, target, relation],
            )?;
            let added = record([
                ("id", id.into()),
                ("source", source.as_str().into()),
                ("target", target.as_str().into()),
                ("relation", relation.as_str().into()),
            ]);
            store.event(ACTOR, "edge.add", &added)?;
        }
        if !entities.is_empty() {
            let origin = &plan.source;
            let changeset = record([
                ("base_version", base_version.into()),
                (
                    "reason",
                    format!("Import of {}@{}", origin.repo, origin.commit).into(),
                ),
                ("actor", ACTOR.into()),
                ("entities", entities.into()),
                ("status", "APPLIED".into()),
            ]);
            let changeset = store.put("changeset", &changeset, None, ACTOR)?;
            report.changeset = Some(text(&changeset, "id")?.to_owned());
        }
        report.knowledge_version = store.knowledge_version()?;
        let batch = batch(plan, &report, store.now());
        let batch = store.put("import_batch", &batch, None, ACTOR)?;
        report.batch = Some(text(&batch, "id")?.to_owned());
        Ok(report)
    })
}

/// Whether this very export, at this commit, was imported before.
fn recorded(store: &Store, plan: &ImportPlan) -> Result<bool> {
    let batches = store.list("import_batch")?;
    Ok(batches.iter().any(|batch| {
        is(batch, "repo", &plan.source.repo)
            && is(batch, "commit", &plan.source.commit)
            && is(batch, "fingerprint", &plan.fingerprint)
    }))
}

fn batch(plan: &ImportPlan, report: &Report, now: f64) -> Record {
    let some = |findings: &[Finding]| -> Value {
        let first = findings.iter().take(MAX_STORED_FINDINGS);
        first.map(Finding::to_json).collect()
    };
    record([
        ("repo", plan.source.repo.as_str().into()),
        ("commit", plan.source.commit.as_str().into()),
        ("fingerprint", plan.fingerprint.as_str().into()),
        ("counts", report.counts()),
        ("rejected", some(&report.rejected)),
        ("downgraded", some(&report.downgraded)),
        ("kept", some(&report.kept)),
        ("absent", some(&report.absent)),
        ("blocking_unknowns", report.blocking_unknowns.clone().into()),
        ("changeset", report.changeset.clone().into()),
        ("knowledge_version", report.knowledge_version.into()),
        ("disposition", "REVIEW_REQUIRED".into()),
        ("imported_at", now.into()),
    ])
}
