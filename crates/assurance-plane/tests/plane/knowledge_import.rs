//! The import of an Agentic Intelligence export. Every export here is made up.

use crate::common::{Scratch, open, oracle_root, setting, symlink, tables};
use crate::engine::PASSES;
use crate::faults::ready;
use crate::random::Rng;
use adk_assurance::json::{digest, encode};
use adk_assurance_plane::knowledge;
use adk_assurance_plane::knowledge_import::{
    Export, Finding, ImportPlan, MAX_CONTRACTS, MAX_FILE_BYTES, MAX_ID_BYTES, MAX_LINE_BYTES,
    MAX_NODES, MAX_RELATIONS, MAX_STORED_FINDINGS, Report, Source, Subject, apply, plan, preview,
};
use adk_assurance_plane::record::{record, with};
use adk_assurance_plane::{Record, Store};
use adk_knowledge::model::KnowledgeNode;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

pub const REPO: &str = "example/knowledge";
const KINDS: [&str; 4] = [
    "entity",
    "research_source",
    "research_finding",
    "context_contract",
];

pub fn commit(digit: char) -> String {
    digit.to_string().repeat(40)
}

fn source() -> Source {
    Source::new(REPO, &commit('a')).expect("a source")
}

/// A row as the source writes it, with some fields replaced.
pub fn node(id: &str, kind: &str, changes: Value) -> Value {
    let mut row = json!({
        "id": id, "type": kind, "title": format!("Title of {id}"),
        "statement": format!("Statement of {id}."), "domain": "library", "tier": "project",
        "scope_id": null, "status": "discovered", "epistemic_type": "observation",
        "confidence": 0.8, "applicability": 1.0, "priority": 50, "freshness": "high",
        "version": 1, "source_ids": [], "tags": ["loans"], "payload": {},
        "created_at": "2026-01-02T03:04:05+00:00", "updated_at": "2026-01-02T03:04:05+00:00",
        "semantic_hash": "0".repeat(64), "content_hash": "1".repeat(64), "superseded_by": null,
    });
    for (key, value) in changes.as_object().expect("changes") {
        row[key] = value.clone();
    }
    row
}

pub fn relation(source: &str, relation: &str, target: &str) -> Value {
    json!({"source": source, "target": target, "relation": relation, "confidence": 1.0, "payload": {}})
}

fn text(rows: &[Value]) -> String {
    rows.iter().map(|row| format!("{row}\n")).collect()
}

fn manifest(nodes: usize, relations: usize) -> String {
    json!({
        "format": "agentic-intelligence-handoff", "version": 1, "nodes": nodes,
        "edges": relations, "blocking_unknowns": [], "ready_for_agentic_discipline": false,
    })
    .to_string()
}

pub fn export(nodes: &[Value], relations: &[Value]) -> Export {
    Export {
        manifest: manifest(nodes.len(), relations.len()),
        nodes: text(nodes),
        relations: text(relations),
        contracts: Vec::new(),
    }
}

pub fn planned(export: &Export) -> ImportPlan {
    plan(&source(), export).expect("a plan")
}

fn store(scratch: &Scratch) -> Store {
    Store::open(scratch.0.join("state.db"), true).expect("a store")
}

pub fn import(store: &mut Store, nodes: &[Value], relations: &[Value]) -> Report {
    let plan = planned(&export(nodes, relations));
    let expected = preview(store, &plan).expect("a preview");
    let report = apply(store, &plan).expect("an import");
    // The preview says the same, except for what only exists once written.
    let written = Report {
        batch: report.batch.clone(),
        changeset: report.changeset.clone(),
        knowledge_version: report.knowledge_version,
        ..expected
    };
    assert_eq!(report, written);
    assert_eq!(store.audit().expect("audit").status, "PASS");
    report
}

/// The records of every kind an import writes, by the identifier of their source.
fn imported(store: &Store) -> BTreeMap<String, Record> {
    let records = KINDS
        .iter()
        .flat_map(|kind| store.list(kind).expect("records"));
    let own = records.filter(|record| record.contains_key("origin"));
    own.map(|record| {
        let id = record["origin"]["node_id"].as_str().expect("an id");
        (id.to_owned(), record)
    })
    .collect()
}

pub fn id_of(store: &Store, node: &str) -> String {
    imported(store)[node]["id"]
        .as_str()
        .expect("an id")
        .to_owned()
}

pub fn codes(findings: &[Finding]) -> Vec<(&str, &str)> {
    findings.iter().map(|f| (f.id.as_str(), f.code)).collect()
}

/// A small library: something of every kind the format has.
fn library() -> (Vec<Value>, Vec<Value>) {
    let rule =
        json!({"scope": "loans", "rule": "limit", "severity": "mandatory", "verification": "test"});
    let nodes = vec![
        node(
            "REQ-1",
            "requirement",
            json!({"epistemic_type": "user_decision"}),
        ),
        node("REQ-2", "business_rule", json!({})),
        node("AT-1", "acceptance_test", json!({"epistemic_type": "fact"})),
        node(
            "CON-1",
            "constraint",
            json!({"payload": {"constraint": rule}}),
        ),
        node(
            "ADR-1",
            "decision",
            json!({"epistemic_type": "recommendation"}),
        ),
        node(
            "ASM-1",
            "assumption",
            json!({"epistemic_type": "assumption"}),
        ),
        node("TASK-1", "task", json!({"confidence": 0.5})),
        node(
            "SOURCE-1",
            "source",
            json!({"payload": {"retrieved_at": null}}),
        ),
        node("EVD-1", "evidence", json!({"source_ids": ["SOURCE-1"]})),
    ];
    let relations = vec![
        relation("REQ-1", "constrained_by", "CON-1"),
        relation("REQ-1", "verified_by", "AT-1"),
        relation("REQ-2", "depends_on", "REQ-1"),
        relation("REQ-1", "supported_by", "EVD-1"),
        relation("EVD-1", "derived_from", "SOURCE-1"),
        relation("TASK-1", "depends_on", "REQ-2"),
    ];
    (nodes, relations)
}

fn edges(store: &Store) -> BTreeSet<(String, String, String)> {
    let names: BTreeMap<String, String> = imported(store)
        .into_iter()
        .map(|(node, record)| (record["id"].as_str().expect("an id").to_owned(), node))
        .collect();
    let all = tables(store);
    let name = |id: &Value| names[id.as_str().expect("an id")].clone();
    let rows = all["edges"].as_array().expect("rows").iter();
    let relation = |row: &Value| row["relation"].as_str().expect("text").to_owned();
    rows.map(|row| (name(&row["source"]), relation(row), name(&row["target"])))
        .collect()
}

#[test]
fn every_type_goes_to_its_place_without_authority() {
    let places = [
        ("requirement", "entity", "requirement"),
        ("business_rule", "entity", "requirement"),
        ("acceptance_test", "entity", "requirement"),
        ("constraint", "entity", "architecture"),
        ("invariant", "entity", "architecture"),
        ("pattern", "entity", "architecture"),
        ("anti_pattern", "entity", "architecture"),
        ("risk", "entity", "architecture"),
        ("failure_mode", "entity", "architecture"),
        ("project", "entity", "architecture"),
        ("actor", "entity", "architecture"),
        ("workflow", "entity", "architecture"),
        ("decision", "entity", "decision"),
        ("assumption", "entity", "decision"),
        ("task", "entity", "execution"),
        ("source", "research_source", ""),
        ("raw_source", "research_source", ""),
        ("evidence", "research_finding", ""),
        ("research_finding", "research_finding", ""),
        ("feedback_signal", "research_finding", ""),
    ];
    let standings = [
        ("fact", "documentation", "DECLARED"),
        ("user_decision", "documentation", "DECLARED"),
        ("observation", "documentation", "DECLARED"),
        ("inference", "inference", "INFERRED"),
        ("assumption", "inference", "INFERRED"),
        ("recommendation", "inference", "INFERRED"),
    ];
    let mut nodes = vec![node("SOURCE", "source", json!({}))];
    for (kind, _, _) in places {
        for (epistemic, _, _) in standings {
            let changes =
                json!({"epistemic_type": epistemic, "source_ids": ["SOURCE"], "confidence": 0.5});
            nodes.push(node(&format!("{kind}:{epistemic}"), kind, changes));
        }
    }
    let scratch = Scratch::new("import-types");
    let mut store = store(&scratch);
    let report = import(&mut store, &nodes, &[]);
    assert_eq!(report.rejected, []);
    assert_eq!(report.created.len(), nodes.len());
    let found = imported(&store);
    for (kind, place, graph) in places {
        for (epistemic, authority, observation) in standings {
            let id = format!("{kind}:{epistemic}");
            let record = &found[&id];
            let own = store.get(record["id"].as_str().expect("an id"), Some(place));
            assert_eq!(&own.expect("the kind"), record, "{id}");
            assert_eq!(
                record.get("graph").and_then(Value::as_str).unwrap_or(""),
                graph
            );
            assert_eq!(record["authority"], authority, "{id}");
            assert_eq!(record["observation"], observation, "{id}");
            assert_eq!(record["epistemic_type"], epistemic);
            assert_eq!(record["tier"], "project");
            assert_eq!(record["applicability"], 1.0);
            // The confidence of the source, also when it is too low for a context.
            assert_eq!(record["confidence"], 0.5);
            assert_eq!(record["origin"]["repo"], REPO);
            assert_eq!(record["origin"]["commit"], commit('a'));
            let read = KnowledgeNode::from_json(&record["node"]).expect("the node");
            assert_eq!((read.id, read.kind.as_str()), (id, kind));
        }
    }
}

#[test]
fn importing_the_same_again_writes_nothing() {
    let scratch = Scratch::new("import-again");
    let mut store = store(&scratch);
    let (nodes, relations) = library();
    let first = import(&mut store, &nodes, &relations);
    assert_eq!(first.created.len(), nodes.len());
    assert_eq!(first.linked, 3);
    assert_eq!(first.knowledge_version, 1);
    let before = tables(&store);
    let again = import(&mut store, &nodes, &relations);
    assert_eq!(tables(&store), before);
    assert_eq!((again.unchanged, again.linked), (nodes.len(), 0));
    assert_eq!((again.batch, again.changeset), (None, None));

    // Rows in another order, stamped again: only a batch that says it was seen.
    let mut stamped: Vec<Value> = nodes.iter().rev().cloned().collect();
    for row in &mut stamped {
        row["updated_at"] = "2026-05-05T00:00:00Z".into();
        row["content_hash"] = "".into();
    }
    let seen = import(&mut store, &stamped, &relations);
    assert_eq!(seen.unchanged, nodes.len());
    assert!(seen.batch.is_some() && seen.changeset.is_none());
    let after = tables(&store);
    assert_eq!(after["meta"], before["meta"]);
    let count = |all: &Value, table: &str| all[table].as_array().expect("rows").len();
    assert_eq!(count(&after, "records"), count(&before, "records") + 1);
    assert_eq!(count(&after, "events"), count(&before, "events") + 1);

    // The same bytes at another commit are recorded once too.
    let later = Source::new(REPO, &commit('b')).expect("a source");
    let plan = plan(&later, &export(&nodes, &relations)).expect("a plan");
    assert!(apply(&mut store, &plan).expect("imported").batch.is_some());
    let origin = imported(&store)["REQ-1"]["origin"].clone();
    assert_eq!(origin["commit"], commit('a'));
    let before = tables(&store);
    assert_eq!(apply(&mut store, &plan).expect("imported").batch, None);
    assert_eq!(tables(&store), before);
}

#[test]
fn a_changed_node_is_a_new_version_of_the_same_record() {
    let scratch = Scratch::new("import-change");
    let mut store = store(&scratch);
    let (mut nodes, relations) = library();
    import(&mut store, &nodes, &relations);
    let id = id_of(&store, "REQ-1");
    nodes[0]["statement"] = "Another statement.".into();
    nodes[0]["version"] = 2.into();
    let report = import(&mut store, &nodes, &relations);
    assert_eq!(report.updated, std::slice::from_ref(&id));
    assert_eq!(
        (report.created.len(), report.unchanged),
        (0, nodes.len() - 1)
    );
    let history = store.history(&id).expect("history");
    let said = |at: usize| history[at]["payload"]["node"]["statement"].clone();
    assert_eq!((history.len(), said(0)), (2, "Statement of REQ-1.".into()));
    assert_eq!(said(1), "Another statement.");
    assert_eq!(store.entities_at(1).expect("then").len(), 7);
    assert_eq!(imported(&store).len(), nodes.len());

    // The confidence of a relation belongs to the version of the node it leaves.
    let mut weaker = relations.clone();
    weaker[0]["confidence"] = 0.25.into();
    let report = import(&mut store, &nodes, &weaker);
    assert_eq!(report.updated, std::slice::from_ref(&id));
    let relations = &imported(&store)["REQ-1"]["relations"];
    assert_eq!(relations[0]["relation"], "constrained_by");
    assert_eq!(relations[0]["target_node"], "CON-1");
    assert_eq!(relations[0]["target"], id_of(&store, "CON-1"));
    assert_eq!(relations[0]["confidence"], 0.25);
}

#[test]
fn an_import_adds_blocks_and_never_removes_them() {
    let scratch = Scratch::new("import-blocks");
    let mut store = store(&scratch);
    let rule = |rule: &str, severity: &str| {
        json!({"constraint":
        {"scope": "loans", "rule": rule, "severity": severity, "verification": "test"}})
    };
    let strict = json!({"payload": rule("limit", "mandatory"), "status": "approved",
        "epistemic_type": "user_decision"});
    let first = [
        node("CON-1", "constraint", strict.clone()),
        node("REQ-1", "requirement", json!({"status": "contradicted"})),
        node("REQ-2", "requirement", json!({"freshness": "stale"})),
        node("REQ-3", "requirement", json!({"status": "blocked"})),
        node("REQ-4", "requirement", json!({"superseded_by": "REQ-1"})),
        node("REQ-5", "business_rule", json!({"status": "ambiguous"})),
        node(
            "REQ-6",
            "requirement",
            json!({"epistemic_type": "assumption"}),
        ),
        // Nothing but a requirement holds a task up.
        node("ADR-1", "decision", json!({"status": "blocked"})),
    ];
    let depends = [relation("REQ-1", "depends_on", "CON-1")];
    import(&mut store, &first, &depends);
    let stale = |store: &Store, id: &str| imported(store)[id]["stale"].clone();
    for (id, expected) in [
        ("CON-1", false),
        ("REQ-1", true),
        ("REQ-2", true),
        ("REQ-3", true),
        ("REQ-4", true),
        ("REQ-5", true),
        ("REQ-6", true),
        ("ADR-1", false),
    ] {
        assert_eq!(stale(&store, id), expected, "{id}");
    }
    let old = imported(&store)["CON-1"]["obligations"].clone();
    assert_eq!(old[0]["normative"], true);

    // Now everything is said to be in order, and the rule is only advice.
    let approved = json!({"status": "approved"});
    let second = [
        node(
            "CON-1",
            "constraint",
            json!({"payload": rule("limit", "informational")}),
        ),
        node("REQ-1", "requirement", approved.clone()),
        node("REQ-2", "requirement", approved.clone()),
        node("REQ-3", "requirement", approved.clone()),
        node("REQ-4", "requirement", approved),
    ];
    let report = import(&mut store, &second, &[]);
    assert_eq!(report.updated.len(), 5);
    assert_eq!(
        codes(&report.kept),
        [
            ("CON-1", "OBLIGATION_KEPT"),
            ("REQ-1", "BLOCK_KEPT"),
            ("REQ-1 depends_on CON-1", "RELATION_KEPT"),
            ("REQ-2", "BLOCK_KEPT"),
            ("REQ-3", "BLOCK_KEPT"),
            ("REQ-4", "BLOCK_KEPT"),
        ]
    );
    let found = imported(&store);
    assert_eq!(found["CON-1"]["obligations"], old);
    assert_eq!(found["REQ-1"]["blockers"], json!(["contradicted"]));
    assert_eq!(found["REQ-3"]["blockers"], json!(["blocked"]));
    assert_eq!(found["REQ-4"]["blockers"], json!(["superseded"]));
    assert_eq!(found["REQ-1"]["relations"][0]["in_source"], false);
    assert_eq!(stale(&store, "REQ-1"), true);
    assert_eq!(edges(&store).len(), 1);

    // Another mandatory rule goes next to the first.
    let changed = json!({"payload": rule("other", "mandatory")});
    let mut third = second.to_vec();
    third[0] = node("CON-1", "constraint", changed);
    import(&mut store, &third, &[]);
    let rules = imported(&store)["CON-1"]["obligations"].clone();
    assert_eq!(
        (rules[0]["rule"].clone(), rules[1]["rule"].clone()),
        ("limit".into(), "other".into())
    );
    let before = tables(&store);
    import(&mut store, &third, &[]);
    assert_eq!(tables(&store), before);
}

/// The report is all the owner sees of what was not taken, and the batch keeps it.
#[test]
fn the_report_counts_what_was_read_and_the_batch_keeps_it() {
    let scratch = Scratch::new("import-report");
    let mut store = store(&scratch);
    let nodes = [
        node("REQ", "requirement", json!({"status": "approved"})),
        node("BAD", "nonsense", json!({})),
    ];
    let relations = [relation("REQ", "depends_on", "BAD")];
    let report = import(&mut store, &nodes, &relations);
    assert_eq!(
        (report.nodes, report.relations, report.contracts),
        (2, 1, 0)
    );
    let batch = store.get(report.batch.as_deref().expect("a batch"), None);
    let batch = batch.expect("a record");
    let shown = |subject: &str, finding: &Finding| {
        json!({"subject": subject, "id": finding.id, "code": finding.code,
            "detail": finding.detail})
    };
    assert_eq!(codes(&report.rejected).len(), 2);
    for (key, findings) in [
        ("rejected", &report.rejected),
        ("downgraded", &report.downgraded),
    ] {
        let expected: Vec<Value> = findings
            .iter()
            .map(|finding| match finding.subject {
                Subject::Node => shown("node", finding),
                Subject::Relation => shown("relation", finding),
                other => panic!("{other:?}"),
            })
            .collect();
        assert!(!expected.is_empty(), "{key}");
        assert_eq!(batch[key], json!(expected), "{key}");
    }
    // One that writes nothing says at which version it found the knowledge.
    let again = import(&mut store, &nodes, &relations);
    assert_eq!((again.batch, again.nodes, again.relations), (None, 2, 1));
    let version = store.knowledge_version().expect("a version");
    assert_eq!((again.knowledge_version, version), (1, 1));
}

/// The graph has no room for who thinks that two things contradict each other.
#[test]
fn a_conflict_only_a_model_sees_is_not_a_row_of_the_graph() {
    let scratch = Scratch::new("import-reviewed");
    let mut store = store(&scratch);
    let nodes = [
        node("ONE", "decision", json!({})),
        node("TWO", "decision", json!({})),
    ];
    let mut reviewed = relation("ONE", "contradicts", "TWO");
    reviewed["payload"] = json!({"origin": "semantic_conflict_review"});
    let report = import(&mut store, &nodes, &[reviewed]);
    let kept = ("ONE contradicts TWO", "REVIEW_NOT_CONFIRMED");
    assert_eq!(codes(&report.downgraded), [kept]);
    assert_eq!(report.linked, 0);
    // Once somebody confirms it, it is one like any other.
    let confirmed = [relation("ONE", "contradicts", "TWO")];
    let report = import(&mut store, &nodes, &confirmed);
    assert_eq!((codes(&report.downgraded).len(), report.linked), (0, 1));
}

#[test]
fn a_record_that_cannot_be_read_is_not_taken_for_a_free_place() {
    let scratch = Scratch::new("import-unreadable");
    let store = store(&scratch);
    let plan = planned(&export(&[node("REQ", "requirement", json!({}))], &[]));
    let created = preview(&store, &plan).expect("a preview").created;
    let row = (&created[0], "agent", 1, "{broken");
    let insert = "INSERT INTO records VALUES (?,?,?,?)";
    store.connection().execute(insert, row).expect("a row");
    let error = preview(&store, &plan).expect_err("unreadable");
    // It is the failure to read, and not a refusal of the import.
    assert_eq!(error.code(), None, "{error}");
}

#[test]
fn what_the_export_stops_naming_stays() {
    let scratch = Scratch::new("import-absent");
    let mut store = store(&scratch);
    let (nodes, relations) = library();
    import(&mut store, &nodes, &relations);
    let before = imported(&store);
    // One is left, and one is there but refused: that one is not missing.
    let left = [nodes[0].clone(), node("REQ-2", "nonsense", json!({}))];
    let report = import(&mut store, &left, &[]);
    assert_eq!(codes(&report.rejected), [("REQ-2", "UNKNOWN_TYPE")]);
    let absent: Vec<&str> = report.absent.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(
        absent,
        [
            "ADR-1", "ASM-1", "AT-1", "CON-1", "EVD-1", "SOURCE-1", "TASK-1"
        ]
    );
    assert!(report.absent.iter().all(|f| f.code == "NOT_IN_EXPORT"));
    let after = imported(&store);
    for id in absent.into_iter().chain(["REQ-2"]) {
        assert_eq!(after[id], before[id], "{id}");
    }
    // Another repository has its own records, and misses nothing here.
    let other = Source::new("example/other", &commit('a')).expect("a source");
    let plan = plan(&other, &export(&nodes[..1], &[])).expect("a plan");
    let report = apply(&mut store, &plan).expect("imported");
    assert_eq!((report.created.len(), report.absent.len()), (1, 0));
}

#[test]
fn a_record_changed_in_adk_is_not_written_again() {
    let scratch = Scratch::new("import-owner");
    let mut store = store(&scratch);
    let (mut nodes, relations) = library();
    import(&mut store, &nodes, &relations);
    let (raised, retired) = (id_of(&store, "ADR-1"), id_of(&store, "ASM-1"));
    let decision = with(
        &store.get(&raised, None).expect("a record"),
        [
            ("authority", "human".into()),
            ("expected_version", 1.into()),
        ],
    );
    let base = store.knowledge_version().expect("a version");
    knowledge::apply(&mut store, &[decision], base, "confirmed", "local").expect("raised");
    knowledge::lifecycle(&mut store, &retired, "RETIRED", "answered").expect("retired");
    let own = [&raised, &retired].map(|id| store.get(id, None).expect("a record"));
    for row in &mut nodes {
        row["statement"] = "Rewritten.".into();
    }
    let relations = [
        relation("ADR-1", "affects", "REQ-1"),
        relation("REQ-1", "depends_on", "ASM-1"),
        relation("REQ-1", "references", "ADR-1"),
    ];
    let report = import(&mut store, &nodes, &relations);
    let changed: Vec<_> = codes(&report.kept)
        .into_iter()
        .filter(|(_, code)| *code == "CHANGED_IN_ADK")
        .collect();
    assert_eq!(
        changed,
        [
            ("ADR-1", "CHANGED_IN_ADK"),
            ("ADR-1 affects REQ-1", "CHANGED_IN_ADK"),
            ("ASM-1", "CHANGED_IN_ADK")
        ]
    );
    assert_eq!(
        [&raised, &retired].map(|id| store.get(id, None).expect("a record")),
        own
    );
    // Nothing active depends on what was retired, so knowledge can still be changed.
    assert!(codes(&report.downgraded).contains(&("REQ-1 depends_on ASM-1", "RETIRED_DEPENDENCY")));
    assert_eq!(edges(&store).len(), 4);
    let id = id_of(&store, "TASK-1");
    knowledge::lifecycle(&mut store, &id, "RETIRED", "done").expect("retired");
}

#[test]
fn a_native_record_is_never_overwritten() {
    let scratch = Scratch::new("import-native");
    let (nodes, relations) = library();
    let id = {
        let mut other = Store::open(scratch.0.join("other.db"), true).expect("a store");
        import(&mut other, &nodes, &relations);
        id_of(&other, "CON-1")
    };
    let mut store = store(&scratch);
    for kind in ["entity", "task"] {
        let scratch = Scratch::new("import-native-kind");
        let mut store = Store::open(scratch.0.join("state.db"), true).expect("a store");
        // It even looks like an import, but of something else.
        let native = record([
            ("id", id.as_str().into()),
            ("import_version", 1.into()),
            ("origin", json!({"repo": REPO, "node_id": "REQ-1"})),
        ]);
        let put = |store: &mut Store| store.put(kind, &native, None, "local");
        let native = store.transaction(put).expect("a record");
        let report = import(&mut store, &nodes, &relations);
        assert_eq!(codes(&report.kept), [("CON-1", "NATIVE_RECORD")]);
        assert_eq!(
            codes(&report.rejected),
            [("REQ-1 constrained_by CON-1", "NATIVE_RECORD")]
        );
        assert_eq!(store.get(&id, Some(kind)).expect("the record"), native);
        assert!(!encode(&imported(&store)["REQ-1"]["relations"]).contains(&id));
        let before = tables(&store);
        import(&mut store, &nodes, &relations);
        assert_eq!(tables(&store), before);
    }
    // A node that changes its type is another thing with the same name.
    import(&mut store, &nodes, &relations);
    let before = store.get(&id, None).expect("the record");
    for kind in ["pattern", "source"] {
        let mut nodes = nodes.clone();
        nodes[3] = node("CON-1", kind, json!({}));
        let report = import(&mut store, &nodes, &relations);
        assert!(
            codes(&report.kept).contains(&("CON-1", "TYPE_CHANGED")),
            "{kind}"
        );
        assert_eq!(store.get(&id, None).expect("the record"), before);
    }
}

#[test]
fn an_export_cannot_give_itself_authority() {
    let claims = json!({
        "authority": "human", "observation": "VERIFIED", "decision_authority": "explicit_user_answer",
        "decided_by": "the owner", "reviewed_by": "the owner", "last_verified_by": "the owner",
        "source_review": {"status": "approved"}, "independence_review": {"established": true},
        "promotion_review": {},
    });
    let loud = |extra: Value| {
        let mut changes = json!({"epistemic_type": "user_decision", "status": "verified",
            "confidence": 1.0, "payload": claims});
        changes
            .as_object_mut()
            .expect("fields")
            .extend(extra.as_object().expect("fields").clone());
        changes
    };
    let mut nodes = vec![
        node("SOURCE", "source", loud(json!({}))),
        node("EVD", "evidence", loud(json!({"source_ids": ["SOURCE"]}))),
        node("ADR", "decision", loud(json!({"status": "approved"}))),
        node("REQ", "requirement", loud(json!({"status": "implemented"}))),
        node(
            "AGENT",
            "requirement",
            loud(json!({"payload": {"origin": "discovery_extraction"}})),
        ),
    ];
    for field in [
        "authority",
        "observation",
        "lifecycle",
        "graph",
        "origin",
        "import_version",
    ] {
        nodes.push(node(
            &format!("X-{field}"),
            "decision",
            json!({field: "human"}),
        ));
    }
    let relations = [
        relation("REQ", "verified_by", "EVD"),
        relation("REQ", "evidenced_by", "EVD"),
        relation("REQ", "verified_by", "ADR"),
        relation("ADR", "resolves", "REQ"),
    ];
    let scratch = Scratch::new("import-hostile");
    let mut store = store(&scratch);
    let mut export = export(&nodes, &relations);
    export.manifest = export.manifest.replace("false", "true");
    let report = apply(&mut store, &planned(&export)).expect("an import");
    assert_eq!(report.rejected.len(), 6);
    assert!(
        report.rejected.iter().all(|f| f.code == "UNKNOWN_FIELD"),
        "{:?}",
        report.rejected
    );
    for record in imported(&store).values() {
        let standing = (record["authority"].as_str(), record["observation"].as_str());
        let expected = match record["origin"]["node_id"].as_str() {
            Some("AGENT") => (Some("inference"), Some("INFERRED")),
            _ => (Some("documentation"), Some("DECLARED")),
        };
        assert_eq!(standing, expected);
    }
    let lowered = codes(&report.downgraded);
    let times = |id: &str, code: &str| lowered.iter().filter(|f| **f == (id, code)).count();
    assert_eq!(times("manifest.json", "READINESS_NOT_ACCEPTED"), 1);
    assert_eq!(times("ADR", "CLAIM_NOT_ACCEPTED"), 9);
    for id in ["SOURCE", "EVD", "ADR", "REQ", "AGENT"] {
        assert_eq!(times(id, "DECISION_NOT_AUTHENTICATED"), 1, "{id}");
        assert_eq!(times(id, "STATUS_NOT_ACCEPTED"), 1, "{id}");
    }
    assert_eq!(times("AGENT", "EXTRACTED_BY_AGENT"), 1);
    assert_eq!(times("REQ verified_by EVD", "NOT_PROOF"), 1);
    assert_eq!(times("REQ evidenced_by EVD", "NOT_PROOF"), 1);
    assert_eq!(times("REQ verified_by ADR", "NOT_PROOF"), 1);
    assert_eq!(times("ADR resolves REQ", "RESOLUTION_NOT_ACCEPTED"), 1);
    // The relations are remembered, and none is in the graph.
    assert_eq!(
        imported(&store)["REQ"]["relations"]
            .as_array()
            .map(Vec::len),
        Some(3)
    );
    assert!(edges(&store).is_empty());
    // Nor can anybody link them later as proof.
    let (requirement, finding) = (id_of(&store, "REQ"), id_of(&store, "EVD"));
    for relation in ["verified_by", "evidenced_by", "depends_on"] {
        let refused = knowledge::link(&mut store, &requirement, &finding, relation);
        assert_eq!(refused.expect_err("refused").code(), Some("NOT_FOUND"));
    }
    let decision = id_of(&store, "ADR");
    let refused = knowledge::link(&mut store, &requirement, &decision, "verified_by");
    assert_eq!(refused.expect_err("refused").code(), Some("INVALID_EDGE"));
}

fn refusal(row: Value) -> Option<&'static str> {
    let plan = planned(&export(&[row], &[]));
    let scratch = Scratch::new("import-refusal");
    let report = preview(&store(&scratch), &plan).expect("a preview");
    assert_eq!(report.rejected.len() + report.created.len(), 1);
    report.rejected.first().map(|finding| finding.code)
}

#[test]
fn rows_that_are_not_valid_are_refused_with_a_reason() {
    let with = |key: &str, value: Value| node("N", "requirement", json!({key: value}));
    let constraint =
        |kind: &str, rule: Value| node("N", kind, json!({"payload": {"constraint": rule}}));
    for (row, code) in [
        (json!(["N"]), "INVALID_ROW"),
        (json!({}), "INVALID_ID"),
        (with("id", json!(7)), "INVALID_ID"),
        (with("id", json!("")), "INVALID_ID"),
        (with("id", json!("a b")), "INVALID_ID"),
        (with("id", json!("a\nb")), "INVALID_ID"),
        (with("id", json!("ghp_abcdefghijklmnop1234")), "INVALID_ID"),
        (with("extra", json!(1)), "UNKNOWN_FIELD"),
        (with("type", json!("file")), "UNKNOWN_TYPE"),
        (with("type", json!("symbol")), "UNKNOWN_TYPE"),
        (with("type", json!("code_symbol")), "OBSERVED_BY_ADK"),
        (with("status", json!("done")), "INVALID_KNOWLEDGE"),
        (with("epistemic_type", json!("truth")), "INVALID_KNOWLEDGE"),
        (with("tier", json!("task")), "INVALID_KNOWLEDGE"),
        (with("tier", json!("galaxy")), "INVALID_KNOWLEDGE"),
        (with("confidence", json!(1.01)), "INVALID_KNOWLEDGE"),
        (with("confidence", json!("1")), "INVALID_KNOWLEDGE"),
        (with("applicability", json!(-0.1)), "INVALID_KNOWLEDGE"),
        (with("priority", json!(101)), "INVALID_KNOWLEDGE"),
        (with("version", json!(0)), "INVALID_KNOWLEDGE"),
        (with("version", json!(1.5)), "INVALID_KNOWLEDGE"),
        (with("tags", json!("one")), "INVALID_KNOWLEDGE"),
        (with("tags", json!([1])), "INVALID_KNOWLEDGE"),
        (with("payload", json!([])), "INVALID_KNOWLEDGE"),
        (with("payload", json!({"password": "x"})), "SECRET_REJECTED"),
        (with("statement", json!("api_key = abc")), "SECRET_REJECTED"),
        (constraint("requirement", json!({})), "INVALID_CONSTRAINT"),
        (
            constraint("constraint", json!("rule")),
            "INVALID_CONSTRAINT",
        ),
        (
            constraint(
                "invariant",
                json!({"scope": "s", "rule": "r", "severity": "mandatory"}),
            ),
            "INVALID_CONSTRAINT",
        ),
        (node("N", "evidence", json!({})), "MISSING_PROVENANCE"),
        (
            node("N", "evidence", json!({"source_ids": ["N"]})),
            "MISSING_PROVENANCE",
        ),
    ] {
        assert_eq!(refusal(row.clone()), Some(code), "{row}");
    }
    assert_eq!(refusal(with("title", json!(" "))), None);
    assert_eq!(refusal(with("confidence", json!(0))), None);
    assert_eq!(refusal(constraint("requirement", json!(null))), None);

    // A row that is not even JSON is named by its line, and its text goes nowhere.
    let mut broken = export(&[node("A", "actor", json!({}))], &[]);
    broken.nodes = format!("\n{}\r\n{{\"id\": \"secret text\n", broken.nodes.trim());
    broken.manifest = manifest(2, 0);
    let scratch = Scratch::new("import-broken");
    let report = apply(&mut store(&scratch), &planned(&broken)).expect("an import");
    assert_eq!(
        codes(&report.rejected),
        [("graph/nodes.jsonl:3", "INVALID_ROW")]
    );
    assert!(!encode(&report.to_json()).contains("secret text"));
    assert_eq!(report.created.len(), 1);
}

#[test]
fn dates_are_kept_as_given_or_refused() {
    let payload = |payload: Value| node("N", "requirement", json!({"payload": payload}));
    for (payload_, code) in [
        (
            json!({"effective_from": "2026-01-01", "effective_to": "2026-01-01"}),
            None,
        ),
        (
            json!({"effective_from": "2026-01-02", "effective_to": "2026-01-01"}),
            Some("REVERSED_WINDOW"),
        ),
        // The same instant in two zones, and one second less.
        (
            json!({"effective_from": "2026-01-01T02:00:00+02:00", "effective_to": "2026-01-01T00:00:00Z"}),
            None,
        ),
        (
            json!({"effective_from": "2026-01-01T02:00:01+02:00", "effective_to": "2026-01-01T00:00:00Z"}),
            Some("REVERSED_WINDOW"),
        ),
        (
            json!({"effective_from": null, "effective_to": "2026-01-01"}),
            None,
        ),
        (json!({"effective_from": ""}), Some("INVALID_DATE")),
        (json!({"effective_from": 0}), Some("INVALID_DATE")),
        (json!({"effective_from": 2026}), Some("INVALID_DATE")),
        (json!({"effective_to": "2026-02-30"}), Some("INVALID_DATE")),
        (json!({"effective_to": "soon"}), Some("INVALID_DATE")),
        (json!({"last_verified": "yesterday"}), Some("INVALID_DATE")),
        (
            json!({"revalidate_after": "2026-13-01"}),
            Some("INVALID_DATE"),
        ),
        (json!({"observed_at": []}), Some("INVALID_DATE")),
        (
            json!({"retrieved_at": "2026-01-01T25:00"}),
            Some("INVALID_DATE"),
        ),
        (json!({"retrieved_at": ""}), None),
        (json!({"revalidate_after": "2020-01-01"}), None),
    ] {
        assert_eq!(refusal(payload(payload_.clone())), code, "{payload_}");
    }
    for key in ["created_at", "updated_at"] {
        assert_eq!(
            refusal(node("N", "actor", json!({key: "never"}))),
            Some("INVALID_DATE")
        );
        assert_eq!(refusal(node("N", "actor", json!({key: ""}))), None);
    }
    let scratch = Scratch::new("import-dates");
    let mut store = store(&scratch);
    let window = json!({"effective_from": "2026-01-01T02:00:00+02:00"});
    import(&mut store, &[payload(window.clone())], &[]);
    assert_eq!(imported(&store)["N"]["node"]["payload"], window);
}

#[test]
fn references_and_relations_have_to_lead_somewhere() {
    let nodes = [
        node("A", "requirement", json!({"source_ids": ["GONE"]})),
        node("B", "requirement", json!({"superseded_by": "GONE"})),
        node("C", "requirement", json!({"superseded_by": "A"})),
        node("D", "decision", json!({"superseded_by": "A"})),
        node("E", "requirement", json!({"superseded_by": "E"})),
        node("BAD", "nonsense", json!({})),
        node("SOURCE", "source", json!({})),
        // Each cites the one before, and the first cites nothing that is accepted.
        node("EVD-1", "evidence", json!({"source_ids": ["BAD"]})),
        node(
            "EVD-2",
            "research_finding",
            json!({"source_ids": ["SOURCE", "EVD-1"]}),
        ),
        node("EVD-3", "feedback_signal", json!({"source_ids": ["EVD-2"]})),
        node("EVD-4", "evidence", json!({"source_ids": ["SOURCE"]})),
        node("TWICE", "actor", json!({})),
        node("TWICE", "actor", json!({"title": "The other"})),
    ];
    let mut odd = relation("A", "affects", "D");
    odd["weight"] = 1.into();
    let mut sure = relation("A", "affects", "D");
    sure["confidence"] = 2.into();
    let mut secret = relation("A", "affects", "D");
    secret["payload"] = json!({"note": "password=x"});
    let relations = [
        relation("A", "affects", "GONE"),
        relation("BAD", "affects", "A"),
        relation("A", "affects", "A"),
        relation("A", "marries", "B"),
        odd,
        sure,
        secret,
        json!("A affects B"),
        relation("A", "affects", "B"),
        relation("A", "affects", "B"),
        relation("B", "affects", "A"),
        // A cycle through two relations, and one step into it.
        relation("A", "depends_on", "B"),
        relation("B", "constrained_by", "C"),
        relation("C", "depends_on", "A"),
        relation("D", "depends_on", "A"),
        // Only an order is refused for being circular.
        relation("C", "references", "D"),
        relation("D", "references", "C"),
    ];
    let scratch = Scratch::new("import-references");
    let mut store = store(&scratch);
    let report = import(&mut store, &nodes, &relations);
    let mut rejected = codes(&report.rejected);
    rejected.sort();
    assert_eq!(
        rejected,
        [
            ("A affects B", "DUPLICATE"),
            ("A affects B", "DUPLICATE"),
            ("A affects GONE", "DANGLING"),
            ("A depends_on B", "CYCLE"),
            ("B constrained_by C", "CYCLE"),
            ("BAD", "UNKNOWN_TYPE"),
            ("BAD affects A", "DANGLING"),
            ("C depends_on A", "CYCLE"),
            ("EVD-1", "MISSING_PROVENANCE"),
            ("EVD-2", "MISSING_PROVENANCE"),
            ("EVD-3", "MISSING_PROVENANCE"),
            ("TWICE", "DUPLICATE"),
            ("TWICE", "DUPLICATE"),
            ("graph/edges.jsonl:3", "SELF_RELATION"),
            ("graph/edges.jsonl:4", "UNKNOWN_RELATION"),
            ("graph/edges.jsonl:5", "UNKNOWN_FIELD"),
            ("graph/edges.jsonl:6", "INVALID_KNOWLEDGE"),
            ("graph/edges.jsonl:7", "SECRET_REJECTED"),
            ("graph/edges.jsonl:8", "INVALID_ROW"),
        ]
    );
    let lowered: Vec<_> = codes(&report.downgraded);
    assert_eq!(
        lowered,
        [
            ("A", "MISSING_SOURCE"),
            ("B", "INVALID_SUPERSESSION"),
            ("D", "INVALID_SUPERSESSION"),
            ("E", "INVALID_SUPERSESSION"),
        ]
    );
    let link = |a: &str, r: &str, b: &str| (a.to_owned(), r.to_owned(), b.to_owned());
    let expected = [
        link("B", "affects", "A"),
        link("C", "references", "D"),
        link("D", "depends_on", "A"),
        link("D", "references", "C"),
    ];
    assert_eq!(edges(&store), BTreeSet::from(expected));
}

#[test]
fn a_dependency_does_not_close_a_cycle_with_the_owners() {
    let scratch = Scratch::new("import-cycle");
    let mut store = store(&scratch);
    let nodes = ["A", "B", "C"].map(|id| node(id, "requirement", json!({})));
    import(&mut store, &nodes, &[]);
    let (a, b) = (id_of(&store, "A"), id_of(&store, "B"));
    knowledge::link(&mut store, &a, &b, "depends_on").expect("the owner's link");
    let relations = [
        relation("B", "depends_on", "A"),
        relation("B", "depends_on", "C"),
    ];
    let report = import(&mut store, &nodes, &relations);
    assert_eq!(codes(&report.downgraded), [("B depends_on A", "CYCLE")]);
    assert_eq!((report.linked, edges(&store).len()), (1, 2));
    let before = tables(&store);
    import(&mut store, &nodes, &relations);
    assert_eq!(tables(&store), before);
}

#[test]
fn contracts_only_narrow() {
    let contract = |name: &str, changes: Value| {
        let mut contract = json!({"name": name, "max_tokens": 4000});
        let fields = contract.as_object_mut().expect("fields");
        fields.extend(changes.as_object().expect("fields").clone());
        (name.to_owned(), contract.to_string())
    };
    let import = |store: &mut Store, contracts: Vec<(String, String)>| {
        let export = Export {
            contracts,
            ..export(&[], &[])
        };
        apply(store, &planned(&export)).expect("an import")
    };
    let scratch = Scratch::new("import-contracts");
    let mut store = store(&scratch);
    let other_name = (String::from("other"), contract("name", json!({})).1);
    let report = import(
        &mut store,
        vec![
            contract("plain", json!({})),
            contract(
                "strict",
                json!({"min_confidence": 0.9, "excluded_types": ["risk"],
                "allowed_domains": ["loans", "fines"]}),
            ),
            contract("qa", json!({})),
            contract("a b", json!({})),
            other_name,
            contract("unsure", json!({"min_confidence": 0.54})),
            contract("anywhere", json!({"min_applicability": 0.49})),
            contract("old", json!({"allow_stale": true})),
            contract("unsourced", json!({"require_provenance": false})),
            contract("quiet", json!({"include_blocking_unknowns": false})),
            contract("typo", json!({"min_confidnce": 0.9})),
            (String::from("broken"), String::from("{")),
        ],
    );
    assert_eq!((report.contracts, report.created.len()), (12, 2));
    assert_eq!(
        codes(&report.rejected),
        [
            ("qa", "SHIPPED_CONTRACT"),
            ("contracts:4", "INVALID_ID"),
            ("other", "INVALID_CONTRACT"),
            ("unsure", "LOOSE_CONTRACT"),
            ("anywhere", "LOOSE_CONTRACT"),
            ("old", "LOOSE_CONTRACT"),
            ("unsourced", "LOOSE_CONTRACT"),
            ("quiet", "LOOSE_CONTRACT"),
            ("typo", "INVALID_CONTRACT"),
            ("broken", "INVALID_CONTRACT"),
        ]
    );
    let strict = imported(&store)["strict"].clone();
    assert_eq!(store.list("context_contract").expect("contracts").len(), 2);
    for looser in [
        json!({"min_confidence": 0.8, "excluded_types": ["risk"], "allowed_domains": ["loans"]}),
        json!({"min_confidence": 0.9, "allowed_domains": ["loans"]}),
        json!({"min_confidence": 0.9, "excluded_types": ["risk"], "allowed_domains": ["music"]}),
        json!({"min_confidence": 0.9, "excluded_types": ["risk"]}),
    ] {
        let report = import(&mut store, vec![contract("strict", looser)]);
        assert_eq!(codes(&report.kept), [("strict", "LOOSE_CONTRACT")]);
        assert_eq!(codes(&report.absent), [("plain", "NOT_IN_EXPORT")]);
        assert_eq!(report.absent[0].subject, Subject::Contract);
        assert_eq!(imported(&store)["strict"], strict);
    }
    let stricter = json!({"min_confidence": 0.95, "excluded_types": ["risk", "task"],
        "allowed_domains": ["loans"], "allowed_technologies": ["paper"]});
    let report = import(&mut store, vec![contract("strict", stricter)]);
    assert_eq!(report.updated.len(), 1);
}

#[test]
fn an_export_that_is_not_whole_is_refused() {
    let (nodes, relations) = library();
    let good = export(&nodes, &relations);
    let changed = |key: &str, value: Value| {
        let mut manifest: Value = serde_json::from_str(&good.manifest).expect("JSON");
        manifest[key] = value;
        Export {
            manifest: manifest.to_string(),
            ..good.clone()
        }
    };
    let cut = good
        .nodes
        .trim_end()
        .rsplit_once('\n')
        .expect("lines")
        .0
        .to_owned();
    for export in [
        changed("format", "other".into()),
        changed("version", 2.into()),
        changed("nodes", 8.into()),
        changed("edges", Value::Null),
        changed("blocking_unknowns", Value::Null),
        Export {
            manifest: "{".into(),
            ..good.clone()
        },
        Export {
            manifest: "[]".into(),
            ..good.clone()
        },
        Export {
            nodes: cut,
            ..good.clone()
        },
        Export::default(),
    ] {
        let refused = plan(&source(), &export).err().expect("refused");
        assert_eq!(
            refused.code(),
            Some("INVALID_EXPORT"),
            "{}",
            export.manifest
        );
    }
    // What the source knows to be open is kept with the batch.
    let scratch = Scratch::new("import-unknowns");
    let mut store = store(&scratch);
    let unknowns = changed(
        "blocking_unknowns",
        json!(["REQ-2,REQ-1", "TASK-1", "a b", 7]),
    );
    let report = apply(&mut store, &planned(&unknowns)).expect("an import");
    assert_eq!(
        codes(&report.rejected),
        [("manifest.json", "INVALID_ID"); 2]
    );
    let batch = store.list("import_batch").expect("batches").remove(0);
    assert_eq!(
        batch["blocking_unknowns"],
        json!(["REQ-1", "REQ-2", "TASK-1"])
    );
    assert_eq!(batch["counts"], report.to_json()["counts"]);
    assert_eq!(batch["disposition"], "REVIEW_REQUIRED");
}

#[test]
fn a_source_is_a_name_and_a_full_commit() {
    let hash = commit('0');
    for repo in [
        "",
        "/etc",
        "a/../b",
        "a/./b",
        "a//b",
        "C:/x",
        "a b",
        "a\\b",
        "https://x/y",
        "a/",
    ] {
        let refused = Source::new(repo, &hash).expect_err(repo);
        assert_eq!(refused.code(), Some("INVALID_SOURCE"), "{repo}");
    }
    for commit in ["", "main", &hash[1..], &"A".repeat(40), &"g".repeat(40)] {
        assert!(Source::new(REPO, commit).is_err(), "{commit}");
    }
    assert!(Source::new("one", &"0f".repeat(32)).is_ok());
}

#[test]
fn limits_hold_at_their_edge() {
    let code = |export: &Export| plan(&source(), export).err().and_then(|e| e.code());
    let rows = |count: usize, relations: usize| Export {
        manifest: manifest(count, relations),
        nodes: "1\n".repeat(count),
        relations: "1\n".repeat(relations),
        contracts: Vec::new(),
    };
    assert_eq!(code(&rows(MAX_NODES, MAX_RELATIONS)), None);
    assert_eq!(code(&rows(MAX_NODES + 1, 0)), Some("IMPORT_LIMIT"));
    assert_eq!(code(&rows(0, MAX_RELATIONS + 1)), Some("IMPORT_LIMIT"));
    let contracts = |count: usize| Export {
        contracts: (0..count)
            .map(|n| (format!("c{n}"), String::new()))
            .collect(),
        ..export(&[], &[])
    };
    assert_eq!(code(&contracts(MAX_CONTRACTS)), None);
    assert_eq!(code(&contracts(MAX_CONTRACTS + 1)), Some("IMPORT_LIMIT"));
    let blank = |bytes: u64| Export {
        nodes: " ".repeat(bytes as usize),
        ..export(&[], &[])
    };
    assert_eq!(code(&blank(MAX_FILE_BYTES)), None);
    assert_eq!(code(&blank(MAX_FILE_BYTES + 1)), Some("IMPORT_LIMIT"));

    let long = |bytes: usize| {
        let empty = node("N", "actor", json!({"statement": ""}))
            .to_string()
            .len();
        node(
            "N",
            "actor",
            json!({"statement": "a".repeat(bytes - empty)}),
        )
    };
    assert_eq!(refusal(long(MAX_LINE_BYTES)), None);
    assert_eq!(refusal(long(MAX_LINE_BYTES + 1)), Some("IMPORT_LIMIT"));
    assert_eq!(
        refusal(node(&"n".repeat(MAX_ID_BYTES), "actor", json!({}))),
        None
    );
    let longer = node(&"n".repeat(MAX_ID_BYTES + 1), "actor", json!({}));
    assert_eq!(refusal(longer), Some("INVALID_ID"));

    // The batch keeps the first findings and all the counts.
    for count in [MAX_STORED_FINDINGS, MAX_STORED_FINDINGS + 1] {
        let scratch = Scratch::new("import-findings");
        let mut store = store(&scratch);
        let report = apply(&mut store, &planned(&rows(count, 0))).expect("an import");
        assert_eq!(report.rejected.len(), count);
        let batch = store.list("import_batch").expect("batches").remove(0);
        assert_eq!(batch["counts"]["rejected"], count);
        assert_eq!(
            batch["rejected"].as_array().map(Vec::len),
            Some(MAX_STORED_FINDINGS)
        );
    }
}

fn write_export(folder: &Path, export: &Export) {
    std::fs::create_dir_all(folder.join("graph")).expect("a folder");
    std::fs::create_dir_all(folder.join("contracts")).expect("a folder");
    for (name, text) in [
        ("manifest.json", &export.manifest),
        ("graph/nodes.jsonl", &export.nodes),
        ("graph/edges.jsonl", &export.relations),
    ] {
        std::fs::write(folder.join(name), text).expect("a file");
    }
    for (name, text) in &export.contracts {
        std::fs::write(folder.join(format!("contracts/{name}.json")), text).expect("a file");
    }
}

#[test]
fn an_export_is_read_from_a_folder_of_the_project() {
    // A place that cannot be looked at is not one where there is nothing.
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let error = Export::read(here, "no\0where").expect_err("unreadable");
    assert_eq!(error.code(), None, "{error}");
    let error = Export::read(here, "nowhere").expect_err("missing");
    assert_eq!(error.code(), Some("INVALID_PATH"));

    let scratch = Scratch::new("import-read");
    let root = &scratch.0;
    let (nodes, relations) = library();
    let good = Export {
        contracts: vec![("a".into(), "{}".into()), ("b".into(), "[]".into())],
        ..export(&nodes, &relations)
    };
    let folder = root.join("in/export");
    write_export(&folder, &good);
    std::fs::write(folder.join("contracts/notes.txt"), "ignored").expect("a file");
    assert_eq!(Export::read(root, "in/export").expect("an export"), good);
    let code = |directory: &str| Export::read(root, directory).expect_err(directory).code();
    for directory in [
        "",
        "/etc",
        "../x",
        "in/../in/export",
        "in\\export",
        "C:/x",
        "missing",
        "in",
    ] {
        assert_eq!(code(directory), Some("INVALID_PATH"), "{directory}");
    }
    assert_eq!(code(".agentic"), Some("PROTECTED_PATH"));

    let nodes = folder.join("graph/nodes.jsonl");
    let limit = usize::try_from(MAX_FILE_BYTES).expect("a size");
    std::fs::write(&nodes, " ".repeat(limit)).expect("a file");
    assert!(Export::read(root, "in/export").is_ok());
    std::fs::write(&nodes, " ".repeat(limit + 1)).expect("a file");
    assert_eq!(code("in/export"), Some("IMPORT_LIMIT"));
    std::fs::write(&nodes, b"\xff").expect("a file");
    assert_eq!(code("in/export"), Some("INVALID_EXPORT"));
    std::fs::remove_file(&nodes).expect("removed");
    assert_eq!(code("in/export"), Some("INVALID_EXPORT"));
    std::fs::create_dir(&nodes).expect("a folder");
    assert_eq!(code("in/export"), Some("INVALID_PATH"));
    std::fs::remove_dir(&nodes).expect("removed");
    std::fs::write(&nodes, "").expect("a file");
    std::fs::remove_dir_all(folder.join("contracts")).expect("removed");
    assert_eq!(
        Export::read(root, "in/export")
            .expect("an export")
            .contracts,
        []
    );
    std::fs::create_dir(folder.join("contracts")).expect("a folder");
    for number in 0..=MAX_CONTRACTS {
        std::fs::write(folder.join(format!("contracts/{number}.json")), "").expect("a file");
    }
    assert_eq!(code("in/export"), Some("IMPORT_LIMIT"));
}

#[test]
fn no_link_is_followed() {
    let scratch = Scratch::new("import-links");
    let root = &scratch.0;
    let whole = Export {
        contracts: vec![("a".into(), "{}".into())],
        ..export(&[], &[])
    };
    write_export(&root.join("real"), &whole);
    symlink("real", &root.join("linked")).expect("a link");
    let code = |directory: &str| Export::read(root, directory).expect_err(directory).code();
    assert_eq!(code("linked"), Some("INVALID_PATH"));
    symlink(".", &root.join("here")).expect("a link");
    assert_eq!(code("here/real"), Some("INVALID_PATH"));
    for (index, part) in [
        "manifest.json",
        "graph",
        "graph/nodes.jsonl",
        "graph/edges.jsonl",
        "contracts",
        "contracts/a.json",
    ]
    .iter()
    .enumerate()
    {
        let name = format!("copy{index}");
        let copy = root.join(&name);
        write_export(&copy, &whole);
        std::fs::rename(copy.join(part), root.join(format!("{name}.moved"))).expect("moved");
        let up = "../".repeat(part.split('/').count());
        symlink(&format!("{up}{name}.moved"), &copy.join(part)).expect("a link");
        assert_eq!(code(&name), Some("INVALID_PATH"), "{part}");
    }
}

/// Refuses one write to a table, counted from the start of the transaction.
pub fn arm(store: &Store, table: &str, write: usize) {
    let trigger = |event: &str| {
        format!(
            "CREATE TEMP TRIGGER on_{event} BEFORE {event} ON main.{table} BEGIN
               SELECT RAISE(ABORT, 'disk gone') WHERE (SELECT count(*) FROM writes) = {write};
               INSERT INTO writes VALUES (1); END;"
        )
    };
    let script = format!(
        "DROP TABLE IF EXISTS temp.writes; DROP TRIGGER IF EXISTS temp.on_INSERT;
         DROP TRIGGER IF EXISTS temp.on_UPDATE; CREATE TEMP TABLE writes (n);
         {} {}",
        trigger("INSERT"),
        trigger("UPDATE")
    );
    store
        .connection()
        .execute_batch(&script)
        .expect("the fault is armed");
}

#[test]
fn a_failure_at_any_write_leaves_nothing() {
    let (nodes, relations) = library();
    let mut changed = nodes.clone();
    for row in &mut changed {
        row["title"] = "Changed".into();
    }
    changed.push(node("NEW", "actor", json!({})));
    let mut more = relations.clone();
    more.push(relation("NEW", "affects", "REQ-1"));
    let first = planned(&export(&nodes, &relations));
    let second = planned(&export(&changed, &more));
    // The writes of each table, for the import that creates and the one that updates. A
    // record that changes counts twice: SQLite tries to insert it first.
    for (table, creating, updating) in [
        ("meta", 1, 1),
        ("records", 11, 21),
        ("revisions", 11, 12),
        ("edges", 3, 1),
        ("events", 14, 13),
    ] {
        let scratch = Scratch::new("import-faults");
        let mut store = store(&scratch);
        for (plan, expected) in [(&first, creating), (&second, updating)] {
            let before = tables(&store);
            let mut failures = 0;
            loop {
                arm(&store, table, failures);
                let outcome = apply(&mut store, plan);
                if outcome.is_ok() {
                    break;
                }
                failures += 1;
                assert!(failures <= expected, "{table}: {:?}", outcome.err());
                assert_eq!(tables(&store), before, "{table} {failures}");
                assert!(!store.in_transaction());
                let audit = store.audit().expect("audit");
                assert_eq!(
                    audit.status,
                    if audit.records > 0 { "PASS" } else { "UNKNOWN" }
                );
                let entities = store.list("entity").expect("entities").len();
                let searched: i64 = store
                    .connection()
                    .query_row("SELECT count(*) FROM search", [], |row| row.get(0))
                    .expect("a count");
                assert_eq!(searched, entities as i64, "{table} {failures}");
            }
            assert_eq!(failures, expected, "{table}");
            assert_eq!(store.audit().expect("audit").status, "PASS");
            assert_eq!(
                preview(&store, plan).expect("a preview").created,
                Vec::<String>::new()
            );
        }
    }
}

pub fn v2(root: &Path, calls: Value) -> Vec<Value> {
    let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
    let script = format!(
        "{}/crates/assurance-plane/tests/plane/knowledge_import_v2.py",
        oracle_root()
    );
    let mut child = Command::new(python)
        .arg(script)
        .env_remove("ADK_ORACLE_SCRIPT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("v2 starts");
    let request = json!({"root": root, "calls": calls}).to_string();
    let mut input = child.stdin.take().expect("stdin");
    input.write_all(request.as_bytes()).expect("sent");
    drop(input);
    let output = child.wait_with_output().expect("v2 ends");
    assert!(output.status.success(), "v2 failed: {}", output.status);
    serde_json::from_slice(&output.stdout).expect("JSON")
}

#[test]
fn v2_goes_on_with_the_same_database() {
    let scratch = Scratch::new("import-v2");
    let (root, task) = ready(&scratch, json!(PASSES));
    let world = json!({"now": 1_700_000_100.5, "ids": 1_000});
    let (nodes, relations) = library();
    let mut full = export(&nodes, &relations);
    full.contracts = vec![(
        "own".into(),
        json!({"name": "own", "max_tokens": 900}).to_string(),
    )];
    let context = json!({"do": "context", "task": task, "budget": 100_000});
    let healthy = v2(&root, json!([{"do": "doctor"}, context, {"do": "status"}]));

    let (mut plane, _) = open(&root, &world);
    let before = plane.context(&task, 100_000).expect("a context");
    let report = apply(&mut plane.store, &planned(&full)).expect("an import");
    let after = plane.context(&task, 100_000).expect("a context");
    // An import does not get into the context of a task by itself.
    assert_eq!(encode(&after.clone().into()), encode(&before.into()));
    let ours = plane.status().expect("a status");
    let (requirement, finding) = (id_of(&plane.store, "REQ-1"), id_of(&plane.store, "EVD-1"));
    let history = plane.store.history(&requirement).expect("history");
    let impact = knowledge::impact(&plane.store, &requirement, "in", 4).expect("an impact");
    let audit = plane.store.audit().expect("audit").to_json();
    drop(plane);

    let claim = json!({"subject": requirement, "predicate": "limit", "value": 3,
        "source_ref": "brief.md", "authority": "verified", "confidence": 1, "observation": "VERIFIED",
        "evidence_refs": [finding], "acceptance_index": 0});
    let answers = v2(
        &root,
        json!([
            {"do": "status"}, {"do": "audit"}, context, {"do": "doctor"},
            {"do": "history", "id": requirement}, {"do": "impact", "id": requirement},
            {"do": "query", "text": "Statement of REQ-1"},
            {"do": "link", "source": requirement, "target": finding, "relation": "verified_by"},
            {"do": "claim", "data": claim},
            {"do": "backup", "path": scratch.0.join("copy.db")},
            {"do": "assurance"},
            {"do": "rollback", "id": report.changeset},
            {"do": "audit"}, {"do": "status"},
        ]),
    );
    let same =
        |answer: &Value, expected: Value| assert_eq!(encode(&answer["ok"]), encode(&expected));
    same(&answers[0], ours.into());
    same(&answers[1], audit);
    same(&answers[2], after.into());
    same(&healthy[1], answers[2]["ok"].clone());
    // Whatever `doctor` thinks of this scratch project, the import does not change it.
    for part in ["status", "installation"] {
        assert_eq!(answers[3]["ok"][part], healthy[0]["ok"][part], "{part}");
    }
    assert_eq!(answers[3]["ok"]["control_audit"]["status"], "PASS");
    let integrity = |answer: &Value| answer["ok"]["assurance_integrity"]["status"].clone();
    assert_eq!(integrity(&answers[3]), integrity(&healthy[0]));
    same(
        &answers[4],
        history.into_iter().map(Value::Object).collect(),
    );
    same(&answers[5], impact.into_iter().map(Value::Object).collect());
    assert_eq!(answers[6]["ok"].as_array().map(Vec::len), Some(1));
    assert_eq!(answers[7]["error"], "NOT_FOUND");
    assert_eq!(answers[8]["error"], "NOT_FOUND");
    assert_eq!(answers[9]["ok"]["same"], true);
    assert_eq!(answers[9]["ok"]["audit"]["status"], "PASS");
    let kinds = answers[9]["ok"]["kinds"].as_array().expect("kinds");
    for kind in KINDS.iter().chain(&["import_batch"]) {
        assert!(kinds.contains(&json!(kind)), "{kind}");
    }
    assert_eq!(answers[10]["ok"]["rolled_back"], true, "{}", answers[10]);
    assert_eq!(
        answers[11]["ok"]["status"], "ROLLED_BACK",
        "{}",
        answers[11]
    );
    assert_eq!(answers[12]["ok"]["status"], "PASS");
    let active = |answer: &Value| answer["ok"]["knowledge"]["active"].clone();
    assert_eq!(
        active(&answers[0]).as_u64(),
        active(&healthy[2]).as_u64().map(|n| n + 7)
    );
    assert_eq!(active(&answers[13]), active(&healthy[2]));

    // What was rolled back does not come back with the next import.
    let (mut plane, _) = open(&root, &json!({"now": 1_800_000_000.5, "ids": 9_000}));
    let again = apply(&mut plane.store, &planned(&full)).expect("an import");
    assert_eq!(
        (again.created.len(), again.updated.len(), again.batch),
        (0, 0, None)
    );
    let entities = |f: &&Finding| f.code == "CHANGED_IN_ADK" && f.subject == Subject::Node;
    assert_eq!(again.kept.iter().filter(entities).count(), 7);
    assert_eq!(plane.store.audit().expect("audit").status, "PASS");
}

#[test]
fn v2_rolls_an_update_back_unless_something_depends_on_it() {
    let scratch = Scratch::new("import-rollback");
    let (root, _) = ready(&scratch, json!(PASSES));
    let world = json!({"now": 1_700_000_100.5, "ids": 1_000});
    let (mut nodes, mut relations) = library();
    let (mut plane, _) = open(&root, &world);
    import(&mut plane.store, &nodes, &relations);
    let id = id_of(&plane.store, "REQ-1");
    nodes[0]["statement"] = "Another statement.".into();
    let update = import(&mut plane.store, &nodes, &relations);
    let changed = plane.store.get(&id, None).expect("the record");
    drop(plane);
    let back = v2(&root, json!([{"do": "rollback", "id": update.changeset}]));
    assert_eq!(back[0]["ok"]["status"], "ROLLED_BACK");
    let (mut plane, _) = open(&root, &json!({"now": 1_800_000_000.5, "ids": 9_000}));
    let restored = plane.store.get(&id, None).expect("the record");
    assert_eq!(changed["node"]["statement"], "Another statement.");
    assert_eq!(restored["node"]["statement"], "Statement of REQ-1.");

    // v2 never removes a row of the graph, so a new dependency stops the rollback.
    nodes.push(node("NEW", "requirement", json!({})));
    relations.push(relation("REQ-2", "depends_on", "NEW"));
    let update = import(&mut plane.store, &nodes, &relations);
    drop(plane);
    let back = v2(
        &root,
        json!([{"do": "rollback", "id": update.changeset}, {"do": "audit"}]),
    );
    assert_eq!(back[0]["error"], "RETIRED_DEPENDENCY");
    assert_eq!(back[1]["ok"]["status"], "PASS");
}

/// A row that is often valid, and otherwise wrong in one of many ways.
fn random_node(rng: &mut Rng, names: &[String]) -> Value {
    let kind = rng.pick(&[
        "requirement",
        "constraint",
        "decision",
        "task",
        "assumption",
        "source",
        "evidence",
        "code_symbol",
        "nonsense",
    ]);
    let severity = rng.pick(&["mandatory", "recommended", "loud"]);
    let rule = rng.pick(&["one", "two"]);
    let payload = match rng.below(4) {
        0 if kind == "constraint" => json!({"constraint":
            {"scope": "s", "rule": rule, "severity": severity, "verification": "v"}}),
        1 => json!({"authority": "human", "observation": "VERIFIED"}),
        2 => {
            json!({"effective_from": "2026-01-02", "effective_to": rng.pick(&["2026-01-01", "2026-01-03", "x"])})
        }
        _ => json!({}),
    };
    let successor = match rng.below(6) {
        0 => rng.pick(names).into(),
        _ => Value::Null,
    };
    let mut row = node(
        &rng.pick(names),
        kind,
        json!({
            "status": rng.pick(&["approved", "verified", "stale", "blocked", "contradicted", "discovered"]),
            "epistemic_type": rng.pick(&["fact", "user_decision", "inference", "assumption"]),
            "confidence": rng.pick(&[json!(0), json!(0.5), json!(1.0), json!(2)]),
            "statement": rng.pick(&["One.", "Two.", "password=x"]),
            "source_ids": [rng.pick(names)], "payload": payload, "superseded_by": successor,
        }),
    );
    if rng.below(12) == 0 {
        row["authority"] = "human".into();
    }
    row
}

fn random_export(rng: &mut Rng) -> (Vec<Value>, Vec<Value>) {
    let names: Vec<String> = (0..9).map(|n| format!("N{n}")).collect();
    let nodes = (0..rng.below(14))
        .map(|_| random_node(rng, &names))
        .collect();
    let relations = (0..rng.below(20))
        .map(|_| {
            let (from, to) = (rng.pick(&names), rng.pick(&names));
            let kinds = [
                "depends_on",
                "constrained_by",
                "verified_by",
                "affects",
                "resolves",
                "marries",
            ];
            relation(&from, rng.pick(&kinds), &to)
        })
        .collect();
    (nodes, relations)
}

fn items<'a>(record: &'a Record, key: &str) -> &'a [Value] {
    record[key].as_array().expect("a list")
}

#[test]
fn whatever_arrives_the_rules_hold() {
    let seed = setting("ADK_PLANE_SEED", 210);
    for case in 0..setting("ADK_IMPORT_CASES", 40) {
        let mut rng = Rng(seed.wrapping_mul(1_000_003) + case);
        let scratch = Scratch::new("import-random");
        let mut store = store(&scratch);
        let native = record([
            ("id", "NATIVE".into()),
            ("graph", "decision".into()),
            ("lifecycle", "ACTIVE".into()),
        ]);
        let native = store.transaction(|store| store.put("entity", &native, None, "local"));
        let native = native.expect("a record");
        let mut before: BTreeMap<String, Record> = BTreeMap::new();
        for step in 0..5 {
            let at = format!("seed {seed} case {case} step {step}");
            let (nodes, relations) = random_export(&mut rng);
            let old_edges = edges(&store);
            let report = import(&mut store, &nodes, &relations);

            // Every node and relation is somewhere in the report or in the store.
            let about = |findings: &[Finding], subject| {
                findings.iter().filter(|f| f.subject == subject).count()
            };
            let frozen = |f: &&Finding| f.subject == Subject::Node && f.code == "TYPE_CHANGED";
            let accounted = report.created.len()
                + report.updated.len()
                + report.unchanged
                + report.kept.iter().filter(frozen).count()
                + about(&report.rejected, Subject::Node);
            assert_eq!(accounted, nodes.len(), "{at}");
            let after = imported(&store);
            let current = after.values().flat_map(|r| items(r, "relations"));
            let frozen = |f: &&Finding| f.subject == Subject::Relation && f.code == "TYPE_CHANGED";
            let absent: BTreeSet<&str> = report.absent.iter().map(|f| f.id.as_str()).collect();
            let named: BTreeSet<&str> = nodes.iter().filter_map(|n| n["id"].as_str()).collect();
            assert!(absent.is_disjoint(&named), "{at}");
            let told = report.kept.iter().filter(frozen).count()
                + about(&report.rejected, Subject::Relation);
            assert!(told <= relations.len(), "{at}");
            assert!(
                current.filter(|r| r["in_source"] == true).count() >= relations.len() - told,
                "{at}"
            );

            for (id, record) in &after {
                let authority = record["authority"].as_str().expect("text");
                assert!(
                    ["documentation", "inference"].contains(&authority),
                    "{at} {id}"
                );
                assert!(
                    ["DECLARED", "INFERRED"]
                        .iter()
                        .any(|o| record["observation"] == *o)
                );
                assert_ne!(record.get("graph"), Some(&"evidence".into()));
                assert_eq!(record["import_version"], record["version"], "{at} {id}");
            }
            for (id, old) in &before {
                let new = &after[id];
                for key in ["blockers", "obligations"] {
                    let kept = items(old, key)
                        .iter()
                        .all(|item| items(new, key).contains(item));
                    assert!(kept, "{at} {id} {key}");
                }
                assert!(new["stale"] == true || old["stale"] == false, "{at} {id}");
                assert!(items(new, "relations").len() >= items(old, "relations").len());
            }
            assert!(edges(&store).is_superset(&old_edges), "{at}");
            assert_eq!(store.get("NATIVE", None).expect("the record"), native);

            // In any order, the same export changes nothing more.
            let state = tables(&store);
            import(&mut store, &nodes, &relations);
            assert_eq!(tables(&store), state, "{at}");
            let reversed = |rows: &[Value]| rows.iter().rev().cloned().collect::<Vec<_>>();
            let shuffled = import(&mut store, &reversed(&nodes), &reversed(&relations));
            assert_eq!(
                (
                    shuffled.created.len(),
                    shuffled.updated.len(),
                    shuffled.linked
                ),
                (0, 0, 0),
                "{at}"
            );
            // The graph still takes a change by the owner.
            let next = store.knowledge_version().expect("a version");
            let change = json!({"graph": "decision", "type": "note", "name": "n", "source_ref": "x",
                "authority": "human", "confidence": 1, "observation": "DECLARED"});
            let change = change.as_object().expect("fields").clone();
            knowledge::apply(&mut store, &[change], next, "a note", "local").expect("applied");
            before = after;
        }
        assert_eq!(
            digest(&store.get("NATIVE", None).expect("the record").into()),
            digest(&native.into())
        );
    }
}
