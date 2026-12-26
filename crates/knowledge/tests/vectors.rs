//! Replays the cases in `tests/vectors/`, recorded from the Python source by
//! `generate.py`, which is in the history of the repository. A case either gives what Python gave, or names a listed deviation.

use adk_knowledge::ControlError;
use adk_knowledge::constraints::compile;
use adk_knowledge::contract::ContextContract;
use adk_knowledge::contradictions::{Detection, NoticeKind, detect};
use adk_knowledge::firewall::{FirewallRules, exclusion};
use adk_knowledge::model::{KnowledgeEdge, KnowledgeNode, Ratio};
use adk_knowledge::scoring::{ApplicabilityFactors, EvidenceFactors};
use adk_knowledge::select::{Reason, Refusal, Request, select};
use adk_knowledge::view::{Level, at_level};
use adk_knowledge::window::Window;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const COMMIT: &str = "c888bb0799f16c50fe188d5c0deef50f2b59641b";

fn load(kind: &str) -> Value {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors");
    let text = fs::read_to_string(folder.join(format!("{kind}.json"))).expect("vector file");
    let suite: Value = serde_json::from_str(&text).expect("vector JSON");
    assert_eq!(suite["format"], "adk-knowledge-vectors/1");
    assert_eq!(suite["kind"], kind);
    assert_eq!(suite["source"]["commit"], COMMIT);
    suite
}

/// Replays every case and returns the deviations it met.
fn replay(kind: &str, minimum: usize, run: fn(&Value) -> Value) -> BTreeSet<String> {
    let suite = load(kind);
    let cases = suite["cases"].as_array().expect("cases");
    assert!(cases.len() >= minimum, "{kind} has {} cases", cases.len());
    let mut deviations = BTreeSet::new();
    let mut failures = Vec::new();
    for case in cases {
        let expected = match case.get("deviation") {
            None => &case["python"],
            Some(id) => {
                assert_ne!(case["rust"], case["python"], "{}", case["name"]);
                deviations.insert(id.as_str().expect("deviation id").to_owned());
                &case["rust"]
            }
        };
        let actual = run(&case["input"]);
        if &actual != expected {
            failures.push(format!("{}: {actual} != {expected}", case["name"]));
        }
    }
    assert!(failures.is_empty(), "{kind}:\n{}", failures.join("\n"));
    deviations
}

fn node(record: &Value) -> KnowledgeNode {
    KnowledgeNode::from_json(record).expect("a valid node")
}

fn refusal(error: ControlError) -> Value {
    json!({"error": error.message})
}

fn texts(value: &Value) -> Vec<String> {
    let items = value.as_array().expect("a list").iter();
    items
        .map(|i| i.as_str().expect("text").to_owned())
        .collect()
}

fn firewall(input: &Value) -> Value {
    let rules = &input["rules"];
    let ratio = |key: &str| rules[key].as_f64().and_then(Ratio::new).expect("a ratio");
    let rules = FirewallRules {
        excluded_types: texts(&rules["excluded_types"]),
        min_confidence: ratio("min_confidence"),
        min_applicability: ratio("min_applicability"),
        allow_stale: rules["allow_stale"] == true,
        allowed_domains: texts(&rules["allowed_domains"]),
        allowed_technologies: texts(&rules["allowed_technologies"]),
        require_provenance: rules["require_provenance"] == true,
    };
    match exclusion(&node(&input["node"]), &rules) {
        None => json!({"allowed": true, "reason": "allowed"}),
        Some(reason) => json!({"allowed": false, "reason": reason.to_string()}),
    }
}

fn scoring(input: &Value) -> Value {
    let factor = |index: usize| input[index].as_f64().expect("a factor");
    let evidence = EvidenceFactors {
        authority: factor(0),
        recency: factor(1),
        corroboration: factor(2),
        relevance: factor(3),
        maintenance: factor(4),
    };
    let applicability = ApplicabilityFactors {
        domain_match: factor(0),
        architecture_match: factor(1),
        scale_match: factor(2),
        technology_match: factor(3),
        problem_match: factor(4),
    };
    let shown = |score: Result<f64, ControlError>| match score {
        Ok(score) => json!({"score": score}),
        Err(error) => refusal(error),
    };
    json!({"evidence": shown(evidence.score()), "applicability": shown(applicability.score())})
}

fn constraints(input: &Value) -> Value {
    match compile(&node(input)) {
        Ok(None) => Value::Null,
        Ok(Some(constraint)) => constraint.to_json(),
        Err(error) => refusal(error),
    }
}

fn windows(input: &Value) -> Value {
    let window = |side: &str| Window::of(input[side].as_object().expect("a payload"));
    window("left").overlaps(&window("right")).into()
}

fn graph(input: &Value) -> (Vec<KnowledgeNode>, Vec<KnowledgeEdge>) {
    let records = |key: &str| input[key].as_array().expect("a list").iter();
    let edges = records("edges").map(|e| KnowledgeEdge::from_json(e).expect("a valid edge"));
    (records("nodes").map(node).collect(), edges.collect())
}

fn detection(input: &Value) -> Detection {
    let (nodes, edges) = graph(input);
    detect(&nodes, &edges).expect("unique ids")
}

fn contradictions(input: &Value) -> Value {
    let conflicts = detection(input).conflicts;
    conflicts.iter().map(|c| c.to_json()).collect()
}

/// The words of Python for the reasons both sides have.
fn python_reason(reason: &Reason) -> String {
    match reason {
        Reason::Duplicate { .. } => "semantic duplicate".into(),
        other => other.to_string(),
    }
}

fn selection(input: &Value) -> Value {
    let (nodes, edges) = graph(input);
    let contract = ContextContract::from_json(&input["contract"]).expect("a valid contract");
    let selected = select(&Request {
        root: "T",
        nodes: &nodes,
        edges: &edges,
        mandatory: &BTreeMap::new(),
        contract: &contract,
        budget_bytes: contract.budget_bytes(),
        level: Level::L2,
    });
    let selected = match selected {
        Ok(selected) => selected,
        Err(Refusal::Excluded(items)) => {
            let items = items
                .iter()
                .map(|(id, reason)| json!([id, reason.to_string()]));
            return json!({"refused": items.collect::<Value>()});
        }
        Err(other) => panic!("{other:?}"),
    };
    let optional = selected.items.iter().filter(|i| i.mandatory.is_none());
    let scores: BTreeMap<&str, Option<f64>> = optional.map(|i| (i.id.as_str(), i.score)).collect();
    let excluded = selected.excluded.iter();
    let mut excluded: Vec<[String; 2]> = excluded
        .map(|(id, reason)| [id.clone(), python_reason(reason)])
        .collect();
    for unmet in &selected.unmet {
        assert!(!unmet.by_budget);
        let reason = "required type missing from reachable graph";
        excluded.push([format!("TYPE:{}", unmet.kind), reason.into()]);
    }
    excluded.sort();
    json!({
        "scores": scores,
        "excluded": excluded,
        "blocking_unknowns": selected.blocking_unknowns,
    })
}

/// Without the title and the authority, which only ADK shows.
fn view(input: &Value) -> Value {
    let level = Level::parse(input["level"].as_str().expect("a level")).expect("a known level");
    let mut view = at_level(&node(&input["node"]), level);
    let fields = view.as_object_mut().expect("an object");
    assert!(fields.remove("title").is_some() && fields.remove("authority").is_some());
    view
}

#[test]
fn every_vector_gives_the_recorded_result() {
    let mut met = BTreeSet::new();
    met.extend(replay("firewall", 250, firewall));
    met.extend(replay("scoring", 400, scoring));
    met.extend(replay("constraints", 100, constraints));
    met.extend(replay("windows", 300, windows));
    met.extend(replay("contradictions", 90, contradictions));
    met.extend(replay("selection", 85, selection));
    met.extend(replay("views", 14, view));

    // Nothing deviates without a listed reason, and no listed deviation is imaginary.
    let list = load("deviations");
    let list = list["deviations"].as_array().expect("deviations");
    assert!(
        list.iter()
            .all(|d| d["reason"].as_str().is_some_and(|r| r.len() > 40))
    );
    let shown = list.iter().filter(|d| d["in_vectors"] == true);
    let shown: BTreeSet<String> = shown
        .map(|d| d["id"].as_str().expect("id").to_owned())
        .collect();
    assert_eq!(met, shown);
}

#[test]
fn what_is_not_a_conflict_is_still_reported() {
    let suite = load("contradictions");
    let notices = |name: &str| {
        let mut cases = suite["cases"].as_array().expect("cases").iter();
        let case = cases.find(|c| c["name"] == name).expect("a named case");
        let kinds = detection(&case["input"]).notices.into_iter();
        kinds.map(|n| (n.kind, n.node_ids)).collect::<Vec<_>>()
    };
    let ids = |ids: &[&str]| ids.iter().map(|i| (*i).to_owned()).collect::<Vec<_>>();
    for name in ["an unreadable window", "a reversed window"] {
        assert_eq!(notices(name), [(NoticeKind::MalformedWindow, ids(&["A"]))]);
    }
    for name in ["an approved model review", "a model review of other text"] {
        let expected = (NoticeKind::ModelReviewNotEvaluated, ids(&["A", "B"]));
        assert_eq!(notices(name), [expected]);
    }
    let settled = notices("a recorded decision");
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].0, NoticeKind::ResolutionNotAccepted);
    assert!(settled[0].1[0].starts_with("ADR-CONFLICT-"));
    let stale = |id: &str| (NoticeKind::StaleNotCompared, ids(&[id]));
    for (name, id) in [
        ("value with status stale", "A"),
        ("value with status needs_revalidation", "A"),
        ("a stale denial", "B"),
        ("edge to a stale or absent node", "C"),
    ] {
        assert_eq!(notices(name), [stale(id)], "{name}");
    }
    assert_eq!(notices("both values stale"), [stale("A"), stale("B")]);
    for name in [
        "three values",
        "no other value for a stale node",
        "value with status unsupported",
    ] {
        assert_eq!(notices(name), [], "{name}");
    }
}
