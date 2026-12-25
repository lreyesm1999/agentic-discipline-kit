//! Invariants of the knowledge core, checked on generated knowledge.

use adk_assurance::authority::{Authority, Disposition, decide_claim};
use adk_knowledge::constraints::compile;
use adk_knowledge::contradictions::{Contradiction, NoticeKind, detect};
use adk_knowledge::firewall::{FirewallRules, exclusion, screen};
use adk_knowledge::model::{
    EXTRACTED, EpistemicType, Freshness, KnowledgeEdge, KnowledgeNode, NodeStatus, Ratio, Tier,
};
use adk_knowledge::scoring::{ApplicabilityFactors, EvidenceFactors};
use adk_knowledge::window::Window;
use proptest::prelude::*;
use proptest::sample::{select, subsequence};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

const DOMAINS: [&str; 2] = ["orders", "billing"];
const KINDS: [&str; 6] = [
    "note",
    "task",
    "acceptance_test",
    "constraint",
    "evidence",
    "decision",
];

/// Payload keys that mean something to this crate, and some that pretend to.
fn payload() -> impl Strategy<Value = Value> {
    let entries = vec![
        ("origin", json!(EXTRACTED)),
        ("technology", json!("java")),
        ("effective_from", json!("2026-01-01")),
        ("effective_to", json!("2025-01-01")),
        ("authority", json!("human")),
        ("observation", json!("VERIFIED")),
        ("decision_authority", json!("explicit_user_answer")),
        ("evidence_refs", json!(["E-1"])),
        (
            "constraint",
            json!({"scope": "s", "rule": "r", "severity": "mandatory", "verification": "v"}),
        ),
    ];
    let count = entries.len();
    (
        subsequence(entries, 0..=count),
        proptest::option::of((select(vec!["fee", "limit"]), 0..3_i64)),
        proptest::option::of(any::<bool>()),
    )
        .prop_map(|(entries, topic, polarity)| {
            let mut map: Map<String, Value> = entries
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect();
            if let Some((topic, value)) = topic {
                map.insert("topic".into(), topic.into());
                map.insert("value".into(), value.into());
            }
            if let Some(polarity) = polarity {
                for key in ["subject", "predicate", "object"] {
                    map.insert(key.into(), key.into());
                }
                map.insert("polarity".into(), polarity.into());
            }
            Value::Object(map)
        })
}

prop_compose! {
    fn record()(
        kind in select(KINDS.to_vec()),
        domain in select(DOMAINS.to_vec()),
        tier in select(Tier::ALL),
        status in select(NodeStatus::ALL),
        epistemic in select(EpistemicType::ALL),
        freshness in select(Freshness::ALL),
        confidence in 0.0..=1.0_f64,
        applicability in 0.0..=1.0_f64,
        sources in proptest::collection::vec("[A-Z]{1,4}", 0..3),
        superseded in proptest::option::weighted(0.2, "[A-Z]{0,3}"),
        payload in payload(),
    ) -> Value {
        json!({
            "id": "N", "type": kind, "title": "t", "statement": "s", "domain": domain,
            "tier": tier.as_str(), "scope_id": "TASK-1", "status": status.as_str(),
            "epistemic_type": epistemic.as_str(), "freshness": freshness.as_str(),
            "confidence": confidence, "applicability": applicability,
            "source_ids": sources, "superseded_by": superseded, "payload": payload,
        })
    }
}

fn node() -> impl Strategy<Value = KnowledgeNode> {
    record().prop_map(|r| KnowledgeNode::from_json(&r).expect("a valid record"))
}

/// Nodes with the ids N0, N1... and edges between them.
fn graph() -> impl Strategy<Value = (Vec<KnowledgeNode>, Vec<KnowledgeEdge>)> {
    let edge = (
        0..9_usize,
        0..9_usize,
        select(vec!["contradicts", "depends_on"]),
        select(vec![
            json!({}),
            json!({"origin": "semantic_conflict_review"}),
        ]),
    );
    (
        proptest::collection::vec(node(), 0..9),
        proptest::collection::vec(edge, 0..12),
    )
        .prop_map(|(mut nodes, edges)| {
            for (index, node) in nodes.iter_mut().enumerate() {
                node.id = format!("N{index}");
            }
            let edges = edges
                .into_iter()
                .map(|(source, target, relation, payload)| {
                    let record = json!({
                        "source": format!("N{source}"), "target": format!("N{target}"),
                        "relation": relation, "payload": payload,
                    });
                    KnowledgeEdge::from_json(&record).expect("a valid edge")
                });
            (nodes, edges.collect())
        })
}

prop_compose! {
    fn rules()(
        excluded_types in subsequence(KINDS.to_vec(), 0..=2),
        confidence in 0.0..=1.0_f64,
        applicability in 0.0..=1.0_f64,
        allow_stale in any::<bool>(),
        allowed_domains in subsequence(DOMAINS.to_vec(), 0..=2),
        technology in proptest::option::of(select(vec!["rust", "java"])),
        require_provenance in any::<bool>(),
    ) -> FirewallRules {
        let texts = |items: Vec<&str>| items.into_iter().map(str::to_owned).collect();
        FirewallRules {
            excluded_types: texts(excluded_types),
            min_confidence: Ratio::new(confidence).expect("a ratio"),
            min_applicability: Ratio::new(applicability).expect("a ratio"),
            allow_stale,
            allowed_domains: texts(allowed_domains),
            allowed_technologies: texts(technology.into_iter().collect()),
            require_provenance,
        }
    }
}

fn is_agent_statement(node: &KnowledgeNode) -> bool {
    matches!(
        node.epistemic_type,
        EpistemicType::Inference | EpistemicType::Assumption | EpistemicType::Recommendation
    ) || node.payload.get("origin") == Some(&json!(EXTRACTED))
}

fn pairs(conflicts: &[Contradiction]) -> BTreeSet<[String; 2]> {
    conflicts.iter().map(|c| c.node_ids.clone()).collect()
}

proptest! {
    #[test]
    fn no_field_raises_authority(
        mut record in record(),
        key in "[a-z_]{1,12}",
        value in select(vec![json!("human"), json!("VERIFIED"), json!(1), json!(true)]),
    ) {
        let before = KnowledgeNode::from_json(&record).expect("a valid record");
        let standing = before.standing();
        prop_assert!(standing.authority <= Authority::Documentation);
        prop_assert!(["DECLARED", "INFERRED"].contains(&standing.observation));
        if is_agent_statement(&before) {
            prop_assert_eq!(standing.authority, Authority::Inference);
            prop_assert_eq!(standing.observation, "INFERRED");
        }

        // Claims of authority, known or invented, at either level, change nothing.
        for name in ["authority", "observation", "disposition", "verified", key.as_str()] {
            if record.get(name).is_none() {
                record[name] = value.clone();
            }
            if name != "origin" {
                record["payload"][name] = value.clone();
            }
        }
        // "origin" is a real field with its own shape; an arbitrary value is refused.
        if let Ok(after) = KnowledgeNode::from_json(&record) {
            prop_assert_eq!(after.standing(), standing);
        }
    }

    #[test]
    fn only_kind_of_statement_and_extraction_decide_standing(a in node(), b in node()) {
        let mut moved = b.clone();
        moved.epistemic_type = a.epistemic_type;
        match a.payload.get("origin") {
            Some(origin) => moved.payload.insert("origin".into(), origin.clone()),
            None => moved.payload.remove("origin"),
        };
        prop_assert_eq!(moved.standing(), a.standing());
    }

    /// The control plane's own rule, fed with a node's standing: it is never canonical.
    #[test]
    fn a_claim_made_from_knowledge_is_never_canonical(node in node()) {
        let standing = node.standing();
        let claim = json!({
            "subject": "S", "predicate": "p", "value": node.statement,
            "source_ref": "knowledge", "authority": standing.authority.as_str(),
            "confidence": node.confidence.get(), "observation": standing.observation,
        });
        let claim = claim.as_object().expect("an object");
        let decision = decide_claim(claim, Some("ACTIVE"), &[], &|_| Ok(())).expect("a claim");
        prop_assert_eq!(decision.disposition, Disposition::Candidate);
    }

    #[test]
    fn an_agent_statement_is_never_normative(node in node()) {
        if let Ok(Some(constraint)) = compile(&node) {
            let decided = node.epistemic_type == EpistemicType::UserDecision
                && node.status == NodeStatus::Approved;
            prop_assert_eq!(constraint.normative, decided);
        }
    }

    #[test]
    fn every_node_is_admitted_or_excluded_with_a_reason(
        (nodes, _) in graph(),
        rules in rules(),
    ) {
        let screening = screen(&nodes, &rules);
        prop_assert_eq!(screening.admitted.len() + screening.excluded.len(), nodes.len());
        for node in &screening.admitted {
            prop_assert_eq!(exclusion(node, &rules), None);
            prop_assert!(node.applicability >= rules.min_applicability);
            prop_assert!(node.status != NodeStatus::Contradicted);
        }
        for (node, reason) in &screening.excluded {
            prop_assert_eq!(exclusion(node, &rules), Some(*reason));
            prop_assert!(!reason.to_string().trim().is_empty());
        }
    }

    /// What the firewall admits, the detector compares or reports. The rules exclude as
    /// little as possible: stricter ones admit fewer nodes, never others.
    #[test]
    fn an_admitted_node_is_compared_or_reported(
        mut node in node(),
        allow_stale in any::<bool>(),
        route in select(vec!["topic", "claim", "edge"]),
    ) {
        let any = Ratio::new(0.0).expect("a ratio");
        let rules = FirewallRules {
            excluded_types: Vec::new(),
            min_confidence: any,
            min_applicability: any,
            allow_stale,
            allowed_domains: Vec::new(),
            allowed_technologies: Vec::new(),
            require_provenance: false,
        };
        if exclusion(&node, &rules).is_some() {
            return Ok(());
        }
        node.payload = Map::new();
        let mut rival = node.clone();
        rival.id = "RIVAL".into();
        rival.status = NodeStatus::Approved;
        let mut edges = Vec::new();
        if route == "edge" {
            let edge = json!({"source": "N", "target": "RIVAL", "relation": "contradicts"});
            edges.push(KnowledgeEdge::from_json(&edge).expect("a valid edge"));
        } else {
            for (side, differs) in [(&mut node, true), (&mut rival, false)] {
                let payload = if route == "topic" {
                    json!({"topic": "fee", "value": differs})
                } else {
                    json!({"subject": "s", "predicate": "p", "object": "o", "polarity": differs})
                };
                side.payload = payload.as_object().expect("an object").clone();
            }
        }
        let found = detect(&[node.clone(), rival], &edges).expect("unique ids");
        if node.status.is_stale() {
            prop_assert!(allow_stale);
            prop_assert!(found.conflicts.is_empty());
            prop_assert_eq!(found.notices.len(), 1);
            prop_assert_eq!(found.notices[0].kind, NoticeKind::StaleNotCompared);
            prop_assert_eq!(&found.notices[0].node_ids, &vec![node.id]);
        } else {
            prop_assert_eq!(found.conflicts.len(), 1);
            prop_assert!(found.notices.is_empty());
        }
    }

    #[test]
    fn input_order_does_not_matter(
        ((nodes, edges), (other_nodes, other_edges)) in graph().prop_flat_map(|(nodes, edges)| {
            let shuffled = (Just(nodes.clone()).prop_shuffle(), Just(edges.clone()).prop_shuffle());
            (Just((nodes, edges)), shuffled)
        }),
        rules in rules(),
    ) {
        prop_assert_eq!(screen(&nodes, &rules), screen(&other_nodes, &rules));
        prop_assert_eq!(detect(&nodes, &edges), detect(&other_nodes, &other_edges));
    }

    /// More knowledge can add conflicts and never settles one.
    #[test]
    fn added_knowledge_never_removes_a_conflict((nodes, edges) in graph(), extra in node()) {
        let before = detect(&nodes, &edges).expect("unique ids").conflicts;
        let mut more = nodes.clone();
        for (index, conflict) in before.iter().enumerate() {
            let mut decision = extra.clone();
            decision.id = format!("ADR-{}", conflict.id());
            decision.kind = "decision".into();
            decision.status = NodeStatus::Approved;
            decision.epistemic_type = EpistemicType::UserDecision;
            decision.payload.insert("conflict_id".into(), conflict.id().into());
            let chosen = conflict.node_ids[index % 2].as_str();
            decision.payload.insert("chosen_node_id".into(), chosen.into());
            more.push(decision);
        }
        let after = detect(&more, &edges).expect("unique ids");
        prop_assert!(pairs(&before).is_subset(&pairs(&after.conflicts)));
        prop_assert!(after.notices.len() >= before.len());
    }

    #[test]
    fn two_nodes_with_one_id_are_refused(node in node()) {
        let refusal = detect(&[node.clone(), node], &[]).expect_err("a refusal");
        prop_assert_eq!(refusal.code, "DUPLICATE_NODE");
    }

    #[test]
    fn scores_stay_in_range_and_follow_their_factors(
        factors in proptest::array::uniform5(0.0..=1.0_f64),
        position in 0..5_usize,
    ) {
        let scores = |[a, b, c, d, e]: [f64; 5]| {
            let evidence = EvidenceFactors {
                authority: a, recency: b, corroboration: c, relevance: d, maintenance: e,
            };
            let applicability = ApplicabilityFactors {
                domain_match: a, architecture_match: b, scale_match: c, technology_match: d,
                problem_match: e,
            };
            [evidence.score(), applicability.score()]
        };
        let mut raised = factors;
        raised[position] = 1.0;
        for (low, high) in scores(factors).into_iter().zip(scores(raised)) {
            let (low, high) = (low.expect("in range"), high.expect("in range"));
            prop_assert!((0.0..=1.0).contains(&low) && low <= high);
        }
        for wrong in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
            raised[position] = wrong;
            prop_assert!(scores(raised).iter().all(Result::is_err));
        }
    }

    #[test]
    fn any_window_text_is_read_or_reported(text in "\\PC{0,24}|[0-9TZ:.,+é-]{0,32}") {
        let payload = json!({"effective_from": text});
        let window = Window::of(payload.as_object().expect("an object"));
        let open = Window::of(&Map::new());
        prop_assert!(window.malformed || window.from != open.from || text.is_empty()
            || text.starts_with("0001-01-01"));
        prop_assert!(!window.malformed || window.from == open.from || window.from > window.to);
    }

    #[test]
    fn a_record_without_a_deciding_field_is_refused(
        mut record in record(),
        field in select(vec![
            "id", "type", "domain", "status", "epistemic_type", "confidence", "applicability",
            "freshness",
        ]),
        wrong in select(vec![json!(null), json!("verified!"), json!(2), json!([])]),
    ) {
        if field != "id" && field != "type" && field != "domain" {
            record[field] = wrong;
            prop_assert!(KnowledgeNode::from_json(&record).is_err());
        }
        record.as_object_mut().expect("an object").remove(field);
        let refusal = KnowledgeNode::from_json(&record).expect_err("a refusal");
        prop_assert_eq!(refusal.code, "INVALID_KNOWLEDGE");
    }
}

#[test]
fn an_origin_is_exact_or_refused() {
    let base = json!({
        "id": "N", "type": "note", "title": "t", "statement": "s", "domain": "orders",
        "status": "verified", "epistemic_type": "fact", "confidence": 1, "applicability": 1,
        "freshness": "high",
    });
    let with = |origin: Value| {
        let mut record = base.clone();
        record["origin"] = origin;
        KnowledgeNode::from_json(&record)
    };
    let good = json!({
        "repo": "example", "commit": "a".repeat(40), "node_id": "X",
        "content_hash": "0".repeat(64),
    });
    let node = with(good.clone()).expect("an exact origin");
    assert_eq!(
        node.origin.as_ref().map(|o| o.to_json()),
        Some(good.clone())
    );
    assert_eq!(node.standing().authority, Authority::Documentation);
    for (key, value) in [
        ("repo", json!(" ")),
        ("commit", json!("main")),
        ("commit", json!("A".repeat(40))),
        ("node_id", json!("")),
        ("content_hash", json!("0".repeat(63))),
        ("content_hash", json!(null)),
    ] {
        let mut origin = good.clone();
        origin[key] = value;
        assert!(with(origin).is_err(), "{key}");
    }
}

#[test]
fn knowledge_has_an_id_and_a_type() {
    let good = json!({
        "id": "N", "type": "note", "title": "t", "statement": "s", "domain": "orders",
        "status": "understood", "epistemic_type": "fact", "confidence": 1,
        "applicability": 1, "freshness": "high",
    });
    assert!(KnowledgeNode::from_json(&good).is_ok());
    for key in ["id", "type"] {
        let mut record = good.clone();
        record[key] = "".into();
        assert!(KnowledgeNode::from_json(&record).is_err(), "{key}");
    }
}

/// The bounds a payload with these dates has, and whether they could be read.
fn window(from: Value, to: Value) -> Window {
    let payload = json!({"effective_from": from, "effective_to": to});
    Window::of(payload.as_object().expect("an object"))
}

#[test]
fn a_window_goes_from_its_first_instant_to_its_last() {
    // No date is the first or the last one there is.
    let whole = window(json!("0001-01-01"), json!("9999-12-31T23:59:59.999999"));
    assert_eq!(window(Value::Null, Value::Null), whole);
    assert!(!whole.malformed);
    // One instant is a window, and it does not go backwards.
    let instant = window(json!("2026-04-30"), json!("2026-04-30"));
    assert!(!instant.malformed && instant.from == instant.to);
    let next = window(json!("2026-05-01"), json!("2026-05-01"));
    assert_eq!(next.from - instant.to, 86_400_000_000);
    assert!(window(json!("2026-04-30"), json!("2026-04-29")).malformed);
    // A date is written in one way, and has to exist.
    for date in ["2026-04/30", "2026/04-30", "2026-04-31", "2026-13-01"] {
        assert!(window(json!(date), Value::Null).malformed, "{date}");
    }
}

#[test]
fn task_knowledge_names_its_scope() {
    let mut record = json!({
        "id": "N", "type": "note", "title": "t", "statement": "s", "domain": "orders",
        "tier": "task", "status": "understood", "epistemic_type": "fact", "confidence": 1,
        "applicability": 1, "freshness": "high",
    });
    assert!(KnowledgeNode::from_json(&record).is_err());
    record["scope_id"] = json!("");
    assert!(KnowledgeNode::from_json(&record).is_err());
    record["scope_id"] = json!("TASK-1");
    assert!(KnowledgeNode::from_json(&record).is_ok());
}
