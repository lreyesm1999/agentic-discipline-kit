//! Invariants of the budgeted selection, its views and its deltas.

use adk_assurance::ControlError;
use adk_assurance::json::{encode, sha256_hex};
use adk_knowledge::contract::ContextContract;
use adk_knowledge::contradictions::{Contradiction, NoticeKind, detect};
use adk_knowledge::delta::Delta;
use adk_knowledge::firewall::{ExclusionReason, exclusion};
use adk_knowledge::model::{EpistemicType, Freshness, KnowledgeEdge, KnowledgeNode};
use adk_knowledge::select::{
    Item, Presenter, Reason, Refusal, Request, Selection, select, select_as,
};
use adk_knowledge::view::{Level, Mandatory, at_level, raw_sources, whole};
use proptest::prelude::*;
use proptest::sample::select as pick;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The owned parts of a request.
#[derive(Debug, Clone)]
struct Case {
    nodes: Vec<KnowledgeNode>,
    edges: Vec<KnowledgeEdge>,
    mandatory: BTreeMap<String, Mandatory>,
    contract: ContextContract,
    budget: usize,
    level: Level,
}

impl Case {
    fn request(&self) -> Request<'_> {
        Request {
            root: "N0",
            nodes: &self.nodes,
            edges: &self.edges,
            mandatory: &self.mandatory,
            contract: &self.contract,
            budget_bytes: self.budget,
            level: self.level,
        }
    }

    fn select(&self) -> Result<Selection, Refusal> {
        select(&self.request())
    }

    fn is_mandatory(&self, id: &str) -> bool {
        id == "N0" || self.mandatory.contains_key(id)
    }

    fn node(&self, id: &str) -> &KnowledgeNode {
        self.nodes.iter().find(|n| n.id == id).expect("a node")
    }
}

/// A record the firewall mostly admits. Few texts and values, so that duplicates and
/// conflicts are common.
fn record() -> impl Strategy<Value = Value> {
    let words = vec![
        "Refunds take ten days",
        "refunds  take TEN days",
        "Días hábiles",
        "",
    ];
    let payload = vec![
        json!({}),
        json!({}),
        json!({"locator": "p. 4"}),
        json!({"topic": "limit", "value": 1}),
        json!({"topic": "limit", "value": 2}),
        json!({"mandatory": "exact_error", "authority": "human"}),
        json!({"topic": "limit", "value": 3, "effective_from": "soon"}),
    ];
    (
        pick(vec!["requirement", "constraint", "evidence", "task"]),
        pick(words),
        pick(vec![
            "approved",
            "approved",
            "discovered",
            "blocked",
            "contradicted",
            "stale",
        ]),
        pick(EpistemicType::ALL),
        (0.5..=1.0_f64, 0..=100_u8),
        proptest::collection::vec("[A-C]", 0..3),
        pick(payload),
    )
        .prop_map(
            |(kind, words, status, epistemic, (confidence, priority), sources, payload)| {
                json!({
                    "id": "N", "type": kind, "title": "t", "statement": words, "domain": "orders",
                    "status": status, "epistemic_type": epistemic.as_str(), "freshness": "high",
                    "confidence": confidence, "applicability": 1.0, "priority": priority,
                    "source_ids": sources, "payload": payload,
                })
            },
        )
}

/// A request whose root is N0. `sound` leaves nothing for the firewall to refuse among
/// the mandatory items.
fn case(sound: bool) -> impl Strategy<Value = Case> {
    let edge = (
        0..9_usize,
        0..9_usize,
        pick(vec!["uses", "uses", "contradicts"]),
    );
    let kinds = vec!["requirement", "constraint", "evidence", "risk"];
    (
        proptest::collection::vec(record(), 1..9),
        proptest::collection::vec(edge, 0..14),
        proptest::collection::btree_map(0..9_usize, pick(Mandatory::ALL), 0..3),
        (
            proptest::sample::subsequence(kinds, 0..=3),
            any::<bool>(),
            any::<bool>(),
            0..4_usize,
        ),
        0..6000_usize,
        pick(Level::ALL),
    )
        .prop_map(move |(records, edges, marks, contract, budget, level)| {
            let (required, allow_stale, unknowns, depth) = contract;
            let count = records.len();
            let marks: BTreeMap<usize, Mandatory> =
                marks.into_iter().filter(|(i, _)| *i < count).collect();
            let nodes = records.into_iter().enumerate().map(|(index, mut record)| {
                record["id"] = format!("N{index}").into();
                if sound && (index == 0 || marks.contains_key(&index)) {
                    record["status"] = "approved".into();
                    record["confidence"] = 0.9.into();
                    record["source_ids"] = json!(["A"]);
                }
                KnowledgeNode::from_json(&record).expect("a valid record")
            });
            let edges = edges.into_iter().map(|(source, target, relation)| {
                let record = json!({
                    "source": format!("N{source}"), "target": format!("N{target}"),
                    "relation": relation,
                });
                KnowledgeEdge::from_json(&record).expect("a valid edge")
            });
            let contract = json!({
                "name": "test", "required_types": required, "allow_stale": allow_stale,
                "include_blocking_unknowns": unknowns, "max_depth": depth,
            });
            Case {
                nodes: nodes.collect(),
                edges: edges.collect(),
                mandatory: marks.iter().map(|(i, m)| (format!("N{i}"), *m)).collect(),
                contract: ContextContract::from_json(&contract).expect("a valid contract"),
                budget,
                level,
            }
        })
}

fn ids(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.id.as_str()).collect()
}

proptest! {
    /// All of it, whole, or a refusal with the exact size it needs.
    #[test]
    fn mandatory_content_is_whole_or_refused(case in case(true)) {
        let needed = match case.select() {
            Ok(selection) => {
                for node in case.nodes.iter().filter(|n| case.is_mandatory(&n.id)) {
                    let item = selection.items.iter().find(|i| i.id == node.id);
                    let item = item.expect("a mandatory item");
                    let mark = case.mandatory.get(&node.id).copied();
                    prop_assert_eq!(item.mandatory, mark.or(Some(Mandatory::Contract)));
                    prop_assert_eq!(&KnowledgeNode::from_json(&item.view), &Ok(node.clone()));
                }
                selection.mandatory_bytes
            }
            Err(Refusal::Budget { needed, budget }) => {
                prop_assert!(needed > budget && budget == case.budget);
                needed
            }
            Err(other) => return Err(TestCaseError::fail(format!("{other:?}"))),
        };
        let exact = Case { budget: needed, ..case.clone() };
        prop_assert_eq!(exact.select().expect("it fits").mandatory_bytes, needed);
        let short = Case { budget: needed - 1, ..case };
        let refusal = short.select().expect_err("it does not fit");
        prop_assert_eq!(&refusal, &Refusal::Budget { needed, budget: needed - 1 });
        let error = ControlError::from(refusal);
        prop_assert!(error.code == "CONTEXT_BUDGET" && error.message.contains(&needed.to_string()));
    }

    #[test]
    fn a_barred_mandatory_item_is_named_with_its_reason(case in case(false)) {
        let barred: Vec<_> = case.nodes.iter()
            .filter(|n| case.is_mandatory(&n.id))
            .filter_map(|n| exclusion(n, &case.contract.rules).map(|r| (n.id.clone(), r)))
            .collect();
        match case.select() {
            Err(Refusal::Excluded(items)) => {
                prop_assert_eq!(&items, &barred);
                let error = ControlError::from(Refusal::Excluded(items));
                prop_assert_eq!(error.code, "MANDATORY_EXCLUDED");
                for (id, reason) in &barred {
                    let named = format!("{id} ({reason})");
 prop_assert!(error.message.contains(&named));
                }
            }
            _ => prop_assert!(barred.is_empty()),
        }
    }

    /// The marks come from the caller. A node that calls itself mandatory is ranked,
    /// shown at a level and dropped like any other.
    #[test]
    fn a_node_cannot_mark_itself(case in case(true)) {
        if let Ok(selection) = case.select() {
            for item in &selection.items {
                prop_assert_eq!(item.mandatory.is_some(), case.is_mandatory(&item.id));
                prop_assert_eq!(item.score.is_none(), item.mandatory.is_some());
            }
        }
        let mut claimed = case.clone();
        claimed.level = Level::L1;
        for node in claimed.nodes.iter_mut().skip(1) {
            node.payload.remove("mandatory");
            node.payload.remove("authority");
        }
        let plain = claimed.select();
        for node in claimed.nodes.iter_mut().filter(|n| !case.is_mandatory(&n.id)) {
            node.payload.insert("mandatory".into(), "exact_error".into());
        }
        if let (Ok(plain), Ok(marked)) = (plain, claimed.select()) {
            prop_assert_eq!(marked.mandatory_bytes, plain.mandatory_bytes);
            prop_assert!(marked.items.iter().all(|i| i.mandatory.is_none() || case.is_mandatory(&i.id)));
        }
    }

    #[test]
    fn every_node_is_selected_or_excluded_once_with_a_reason(case in case(true)) {
        let Ok(selection) = case.select() else { return Ok(()) };
        let mut seen: Vec<&str> = ids(&selection.items);
        seen.extend(selection.excluded.iter().map(|(id, _)| id.as_str()));
        seen.sort_unstable();
        let mut all: Vec<&str> = case.nodes.iter().map(|n| n.id.as_str()).collect();
        all.sort_unstable();
        prop_assert_eq!(seen, all);
        for (id, reason) in &selection.excluded {
            prop_assert!(!reason.to_string().is_empty());
            let node = case.node(id);
            match reason {
                Reason::Firewall(reason) => {
                    prop_assert_eq!(exclusion(node, &case.contract.rules), Some(*reason));
                }
                Reason::Duplicate { of } => {
                    let kept = case.node(of);
                    prop_assert!(of != id && kept.kind == node.kind);
                    prop_assert_eq!(kept.epistemic_type, node.epistemic_type);
                    prop_assert_eq!(kept.payload.get("value"), node.payload.get("value"));
                    if let Some(item) = selection.items.iter().find(|i| i.id == *of) {
                        let named = node.source_ids.iter().all(|s| item.source_ids.contains(s));
                        prop_assert!(named || item.mandatory.is_some());
                    }
                }
                Reason::Budget { bytes } => prop_assert!(*bytes > 0),
                Reason::BlockingUncertainty => {
                    prop_assert!(!case.contract.include_blocking_unknowns);
                    prop_assert!(selection.blocking_unknowns.contains(id));
                }
                Reason::OutOfReach => {}
            }
        }
    }

    #[test]
    fn the_budget_is_kept_in_encoded_bytes(case in case(true)) {
        let Ok(selection) = case.select() else { return Ok(()) };
        for item in &selection.items {
            prop_assert_eq!(item.bytes, encode(&item.view).len());
        }
        let items: usize = selection.items.iter().map(|i| i.bytes).sum();
        let conflicts = selection.conflicts.iter().map(|c| encode(&c.to_json()).len());
        let notices = selection.notices.iter().map(|n| encode(&n.to_json()).len());
        let total = items + conflicts.sum::<usize>() + notices.sum::<usize>();
        prop_assert_eq!(selection.bytes, total);
        prop_assert!(selection.mandatory_bytes <= total && total <= case.budget);
        prop_assert_eq!(selection.estimated_tokens(), total.div_ceil(4));

        // With room for everything, nothing is left out for its size.
        let ample = Case { budget: usize::MAX, ..case }.select().expect("it fits");
        let by_size = |r: &Reason| matches!(r, Reason::Budget { .. });
        prop_assert!(!ample.excluded.iter().any(|(_, r)| by_size(r)));
        prop_assert!(ample.unmet.iter().all(|u| !u.by_budget));
    }

    #[test]
    fn optional_items_come_by_rank(case in case(true)) {
        let Ok(selection) = case.select() else { return Ok(()) };
        let mandatory = selection.items.iter().take_while(|i| i.mandatory.is_some()).count();
        prop_assert_eq!(selection.items[0].id.as_str(), "N0");
        let optional = &selection.items[mandatory..];
        prop_assert!(optional.iter().all(|i| i.mandatory.is_none()));
        prop_assert!(optional.windows(2).all(|w| w[0].score >= w[1].score));
        for unmet in &selection.unmet {
            prop_assert!(selection.items.iter().all(|i| i.kind != unmet.kind));
        }
    }

    #[test]
    fn input_order_does_not_matter(
        (case, nodes, edges) in case(true).prop_flat_map(|case| {
            let nodes = Just(case.nodes.clone()).prop_shuffle();
            let edges = Just(case.edges.clone()).prop_shuffle();
            (Just(case), nodes, edges)
        }),
    ) {
        let shuffled = Case { nodes, edges, ..case.clone() };
        prop_assert_eq!(case.select(), shuffled.select());
    }

    /// Exactly the conflicts and notices about what was selected, even when the other
    /// side of a conflict was left out.
    #[test]
    fn conflicts_travel_with_the_items_they_touch(case in case(true)) {
        let Ok(selection) = case.select() else { return Ok(()) };
        let selected: BTreeSet<&str> = ids(&selection.items).into_iter().collect();
        let about = |ids: &[String]| ids.iter().any(|id| selected.contains(id.as_str()));
        let found = detect(&case.nodes, &case.edges).expect("unique ids");
        let conflicts: Vec<_> = found.conflicts.into_iter()
            .filter(|c| about(&c.node_ids) || about(&c.affected))
            .collect();
        let notices: Vec<_> = found.notices.into_iter().filter(|n| about(&n.node_ids)).collect();
        prop_assert_eq!(selection.conflicts, conflicts);
        prop_assert_eq!(selection.notices, notices);
    }

    #[test]
    fn a_higher_level_only_adds(record in record(), mark in pick(Mandatory::ALL)) {
        let node = KnowledgeNode::from_json(&record).expect("a valid record");
        let views: Vec<Value> = Level::ALL.iter().map(|l| at_level(&node, *l)).collect();
        for pair in views.windows(2) {
            let (low, high) = (pair[0].as_object(), pair[1].as_object());
            let (low, high) = (low.expect("an object"), high.expect("an object"));
            prop_assert!(low.iter().all(|(key, value)| high.get(key) == Some(value)));
        }
        prop_assert_eq!(views[0].get("statement"), None);
        for view in &views[1..] {
            prop_assert_eq!(&view["statement"], &record["statement"]);
        }
        for view in &views {
            prop_assert_eq!(&view["authority"], node.standing().authority.as_str());
            prop_assert_eq!(view.get("mandatory"), None);
        }
        let view = whole(&node, mark);
        prop_assert_eq!(&view["mandatory"], mark.as_str());
        prop_assert_eq!(KnowledgeNode::from_json(&view), Ok(node));
    }

    /// A reader with the first selection and the delta knows what the second holds.
    #[test]
    fn a_delta_leads_from_one_selection_to_the_other(
        case in case(true),
        budget in 0..6000_usize,
        level in pick(Level::ALL),
        changed in 0..9_usize,
    ) {
        let mut later = Case { budget, level, ..case.clone() };
        if let Some(node) = later.nodes.get_mut(changed) {
            node.statement.push_str(" now");
        }
        let (Ok(from), Ok(to)) = (case.select(), later.select()) else { return Ok(()) };
        let delta = Delta::between(&from, &to);
        prop_assert_eq!((&delta.from, &delta.to), (&from.id(), &to.id()));

        let hashes = |s: &Selection| -> BTreeMap<String, String> {
            s.items.iter().map(|i| (i.id.clone(), i.content_hash.clone())).collect()
        };
        let (mut held, target) = (hashes(&from), hashes(&to));
        for id in &delta.removed {
            prop_assert!(held.remove(id).is_some());
        }
        for id in delta.added.iter().chain(&delta.changed) {
            let old = held.insert(id.clone(), target[id].clone());
            prop_assert_eq!(old.is_some(), delta.changed.contains(id));
            prop_assert!(old.as_ref() != Some(&target[id]));
        }
        prop_assert_eq!(held, target);
        let mut conflicts = from.conflicts.clone();
        conflicts.retain(|c| !delta.removed_conflicts.contains(c));
        conflicts.extend(delta.added_conflicts.clone());
        conflicts.sort_by(|a, b| a.node_ids.cmp(&b.node_ids));
        prop_assert_eq!(&conflicts, &to.conflicts);
        let mut notices = from.notices.clone();
        notices.retain(|n| !delta.removed_notices.contains(n));
        notices.extend(delta.added_notices.clone());
        notices.sort();
        prop_assert_eq!(&notices, &to.notices);

        let same = Delta::between(&to, &to);
        prop_assert!(same.added.is_empty() && same.removed.is_empty() && same.changed.is_empty());
        prop_assert!(same.added_conflicts.is_empty() && same.removed_notices.is_empty());
        // What is held under one id is the same content.
        if from.id() == to.id() {
            prop_assert_eq!(from.items.iter().map(|i| &i.view).collect::<Vec<_>>(),
                to.items.iter().map(|i| &i.view).collect::<Vec<_>>());
        }
    }
}

fn plain(id: &str, kind: &str, statement: &str) -> KnowledgeNode {
    let record = json!({
        "id": id, "type": kind, "title": "t", "statement": statement, "domain": "orders",
        "status": "approved", "epistemic_type": "fact", "confidence": 1, "applicability": 1,
        "freshness": "high",
    });
    KnowledgeNode::from_json(&record).expect("a valid record")
}

fn uses(target: &str) -> KnowledgeEdge {
    let record = json!({"source": "N0", "target": target, "relation": "uses"});
    KnowledgeEdge::from_json(&record).expect("a valid edge")
}

fn simple(nodes: Vec<KnowledgeNode>, required: &[&str]) -> Case {
    let contract = json!({"name": "test", "required_types": required});
    Case {
        edges: nodes.iter().skip(1).map(|n| uses(&n.id)).collect(),
        nodes,
        mandatory: BTreeMap::new(),
        contract: ContextContract::from_json(&contract).expect("a valid contract"),
        budget: usize::MAX,
        level: Level::L2,
    }
}

#[test]
fn a_required_type_goes_before_a_better_score() {
    // The risk scores less than the constraints even with the bonus of a required type.
    // Nor is it chosen for being short: it takes more room than the second constraint.
    let mut risk = plain("N3", "risk", "third, and longer than the others");
    risk.priority = 0;
    risk.confidence = adk_knowledge::model::Ratio::new(0.0).expect("a ratio");
    let first = plain("N1", "constraint", "first");
    let nodes = vec![
        plain("N0", "task", "task"),
        first,
        plain("N2", "constraint", "other"),
        risk,
    ];
    let mut case = simple(nodes, &["constraint", "risk"]);
    let all = case.select().expect("it fits");
    assert_eq!(ids(&all.items), ["N0", "N1", "N2", "N3"]);

    // Room for the task and two more: one of each required type.
    case.budget = all.bytes - all.items[2].bytes;
    let some = case.select().expect("it fits");
    assert_eq!(ids(&some.items), ["N0", "N1", "N3"]);
    let bytes = all.items[2].bytes;
    assert_eq!(some.excluded, [("N2".to_owned(), Reason::Budget { bytes })]);
    assert!(some.unmet.is_empty());

    case.budget = all.items[0].bytes;
    let none = case.select().expect("it fits");
    assert_eq!(ids(&none.items), ["N0"]);
    assert!(none.unmet.len() == 2 && none.unmet.iter().all(|u| u.by_budget));
}

#[test]
fn a_recorded_decision_is_reported_with_the_conflict_it_claims_to_settle() {
    let mut nodes = vec![
        plain("N0", "requirement", "a"),
        plain("N1", "requirement", "b"),
    ];
    for (value, node) in nodes.iter_mut().enumerate() {
        node.payload.insert("topic".into(), "limit".into());
        node.payload.insert("value".into(), value.into());
    }
    let conflict = detect(&nodes, &[]).expect("unique ids").conflicts[0].clone();
    nodes.push(plain(&conflict.decision_id(), "decision", "N0 wins"));
    let mut case = simple(nodes, &[]);
    // Neither the rival nor the decision is selected.
    case.edges.clear();
    let selection = case.select().expect("it fits");
    assert_eq!(ids(&selection.items), ["N0"]);
    assert_eq!(selection.conflicts, [conflict]);
    assert_eq!(selection.notices.len(), 1);
    assert_eq!(selection.notices[0].kind, NoticeKind::ResolutionNotAccepted);
    // The reader is told which decision it is, and in words that differ for each notice.
    let decision = selection.conflicts[0].decision_id();
    let shown = selection.notices[0].to_json();
    let expected = json!({"notice": "resolution_not_accepted", "node_ids": [decision]});
    assert_eq!(shown, expected);
    let names = [
        NoticeKind::MalformedWindow,
        NoticeKind::ModelReviewNotEvaluated,
        NoticeKind::ResolutionNotAccepted,
        NoticeKind::StaleNotCompared,
    ];
    let names: BTreeSet<&str> = names.into_iter().map(NoticeKind::as_str).collect();
    assert_eq!(names.len(), 4);
}

/// Shows what the firewall bars, instead of refusing.
struct Shown;

impl Presenter for Shown {
    fn delivers_barred(&self, _: &KnowledgeNode, _: ExclusionReason) -> bool {
        true
    }
}

#[test]
fn a_barred_mandatory_item_is_refused_unless_the_caller_shows_it() {
    let mut old = plain("N1", "constraint", "old");
    old.freshness = Freshness::Stale;
    let mut case = simple(vec![plain("N0", "task", "task"), old], &[]);
    case.mandatory.insert("N1".into(), Mandatory::Contract);
    let refused = case.select().expect_err("refused");
    let expected = Refusal::Excluded(vec![("N1".into(), ExclusionReason::Stale)]);
    assert_eq!(refused, expected);
    let shown = select_as(&case.request(), &Shown).expect("a selection");
    assert_eq!(ids(&shown.items), ["N0", "N1"]);
}

/// The owner looked at the conflicts with one node.
struct Agreed(&'static str);

impl Presenter for Agreed {
    fn is_agreed(&self, conflict: &Contradiction) -> bool {
        conflict.node_ids.iter().any(|id| id == self.0)
    }
}

#[test]
fn a_conflict_the_caller_calls_agreed_is_not_reported() {
    let says = |id: &str, value: u32| {
        let mut node = plain(id, "requirement", id);
        let payload = json!({"topic": "limit", "value": value});
        node.payload = payload.as_object().expect("an object").clone();
        node
    };
    let case = simple(vec![says("N0", 1), says("N1", 2), says("N2", 3)], &[]);
    let pairs = |selection: Selection| -> Vec<[String; 2]> {
        let conflicts = selection.conflicts.into_iter();
        conflicts.map(|conflict| conflict.node_ids).collect()
    };
    assert_eq!(pairs(case.select().expect("a selection")).len(), 3);
    let selection = select_as(&case.request(), &Agreed("N2")).expect("a selection");
    assert_eq!(pairs(selection), [["N0", "N1"].map(str::to_owned)]);
}

#[test]
fn duplicates_leave_their_sources_to_the_one_that_stays() {
    let mut nodes = vec![plain("N0", "task", "task")];
    for (id, source) in [("N1", "A"), ("N2", "B"), ("N3", "A")] {
        let mut node = plain(id, "evidence", "Refunds take ten days");
        node.source_ids = vec![source.into()];
        node.priority = if id == "N2" { 90 } else { 10 };
        // Where it was found is not part of what it says.
        node.payload.insert("locator".into(), id.into());
        nodes.push(node);
    }
    // Without a statement, the title is what a node says.
    for (id, title) in [("N4", "one"), ("N5", "two")] {
        let mut node = plain(id, "risk", " ");
        node.title = title.into();
        nodes.push(node);
    }
    let mut case = simple(nodes, &[]);
    let selection = case.select().expect("it fits");
    let kept = selection
        .items
        .iter()
        .find(|i| i.id == "N2")
        .expect("the best one");
    assert_eq!(kept.source_ids, ["B", "A"]);
    assert_eq!(kept.view["source_ids"], json!(["B", "A"]));
    let of = |id: &str| Reason::Duplicate { of: id.into() };
    let excluded = [("N1".to_owned(), of("N2")), ("N3".to_owned(), of("N2"))];
    assert_eq!(selection.excluded, excluded);

    // Two mandatory items both stay, and are not touched by the optional one.
    let mandatory = [("N1", Mandatory::Evidence), ("N3", Mandatory::Evidence)];
    case.mandatory = mandatory.map(|(i, m)| (i.to_owned(), m)).into();
    let selection = case.select().expect("it fits");
    assert_eq!(ids(&selection.items)[..3], ["N0", "N1", "N3"]);
    assert_eq!(selection.items[1].source_ids, ["A"]);
    assert_eq!(selection.excluded, [("N2".to_owned(), of("N1"))]);
}

#[test]
fn the_same_words_with_another_meaning_are_not_duplicates() {
    let base = plain("N1", "requirement", "The limit is set");
    let mut value = plain("N2", "requirement", "The limit is set");
    value.payload.insert("value".into(), 2.into());
    let mut inferred = plain("N3", "requirement", "The limit is set");
    inferred.epistemic_type = EpistemicType::Inference;
    let mut billing = plain("N4", "requirement", "The limit is set");
    billing.domain = "billing".into();
    let risk = plain("N5", "risk", "The limit is set");
    let nodes = vec![
        plain("N0", "task", "task"),
        base,
        value,
        inferred,
        billing,
        risk,
    ];
    let selection = simple(nodes, &[]).select().expect("it fits");
    assert_eq!(selection.items.len(), 6);
    assert!(selection.excluded.is_empty());
}

#[test]
fn a_tight_budget_goes_to_the_best_ranked() {
    let mut nodes = vec![plain("N0", "task", "task")];
    for (id, priority) in [("N1", 10), ("N2", 90), ("N3", 50)] {
        let mut node = plain(id, "risk", id);
        node.priority = priority;
        nodes.push(node);
    }
    let mut case = simple(nodes, &[]);
    let all = case.select().expect("it fits");
    assert_eq!(ids(&all.items), ["N0", "N2", "N3", "N1"]);
    for (dropped, kept) in [(1, vec!["N0", "N2", "N3"]), (2, vec!["N0", "N2"])] {
        case.budget = all.bytes - dropped * all.items[3].bytes;
        assert_eq!(ids(&case.select().expect("it fits").items), kept);
    }
}

#[test]
fn an_unknown_root_or_mark_is_refused() {
    let mut case = simple(vec![plain("N1", "task", "task")], &[]);
    let refused = |case: &Case| match case.select() {
        Err(Refusal::Invalid(error)) => error.code,
        other => panic!("{other:?}"),
    };
    assert_eq!(refused(&case), "UNKNOWN_MANDATORY");
    case.nodes = vec![plain("N0", "task", "task")];
    assert!(case.select().is_ok());
    case.mandatory.insert("N7".into(), Mandatory::ExactError);
    assert_eq!(refused(&case), "UNKNOWN_MANDATORY");
}

#[test]
fn raw_text_is_given_only_when_it_matches_its_hash() {
    let text = b"The exact text \xff".to_vec();
    let hash = sha256_hex(&text);
    let mut good = plain("S1", "source", "x");
    good.payload.insert("raw_hash".into(), hash.as_str().into());
    let mut altered = plain("S2", "source", "x");
    altered
        .payload
        .insert("raw_hash".into(), "0".repeat(64).into());
    let mut other = good.clone();
    (other.id, other.kind) = ("S3".into(), "note".into());
    let nodes = [good, altered, other, plain("S4", "source", "x")];
    let wanted = ["S1", "S2", "S3", "S4", "S5"].map(str::to_owned);
    let raw = raw_sources(&wanted, &nodes, &|_| Some(text.clone()));
    assert_eq!(raw.len(), 5);
    assert_eq!(raw[0].content.as_ref(), Some(&text));
    assert_eq!(raw[0].raw_hash.as_ref(), Some(&hash));
    assert!(raw[1].raw_hash.is_some());
    assert!(raw[1..].iter().all(|r| r.content.is_none()));
    assert_eq!(
        raw_sources(&wanted[..1], &nodes, &|_| None)[0].content,
        None
    );
}

#[test]
fn the_seven_role_contracts_load() {
    for name in ContextContract::role_names() {
        let role = ContextContract::role(name).expect("a valid contract");
        let role = role.expect("a known role");
        assert_eq!(role.name, name);
        assert!(!role.required_types.is_empty());
        assert_eq!(role.budget_bytes(), role.max_tokens * 4);
    }
    assert_eq!(ContextContract::role("owner"), Ok(None));
}

#[test]
fn a_contract_with_an_unknown_or_wrong_field_is_refused() {
    assert!(ContextContract::from_json(&json!({"name": "x"})).is_ok());
    for (key, value) in [
        ("max_bytes", json!(1)),
        ("name", json!(null)),
        ("max_tokens", json!(-1)),
        ("max_depth", json!(1.5)),
        ("min_confidence", json!(2)),
        ("allow_stale", json!("no")),
        ("excluded_types", json!("raw_source")),
    ] {
        let mut record = json!({"name": "x"});
        record[key] = value;
        assert!(ContextContract::from_json(&record).is_err(), "{key}");
    }
    assert!(ContextContract::from_json(&json!([])).is_err());
}
