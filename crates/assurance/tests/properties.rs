//! Invariants of the ported core, checked on generated inputs (ADK3-210, HIGH risk).

use adk_assurance::ControlError;
use adk_assurance::authority::{
    Authority, DOCUMENTED_AUTHORITY, Disposition, LIFECYCLES, StoredClaim, apply_claim,
    decide_claim, may_override,
};
use adk_assurance::evidence::{Artifact, Evidence, fresh};
use adk_assurance::json::{digest, encode, py_eq, py_float_repr, sha256_hex};
use adk_assurance::ledger::{Run, next_record, verify_records};
use adk_assurance::paths::relative_path;
use adk_assurance::transitions::{READY_SOURCES, TaskState, dispose, ready};
use proptest::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

fn state() -> impl Strategy<Value = TaskState> {
    proptest::sample::select(TaskState::ALL.to_vec())
}

fn reachable(from: TaskState) -> BTreeSet<TaskState> {
    let mut seen = BTreeSet::from([from]);
    let mut frontier = vec![from];
    while let Some(next) = frontier.pop() {
        for &after in next.successors() {
            if seen.insert(after) {
                frontier.push(after);
            }
        }
    }
    seen
}

// --- transition table ----------------------------------------------------------------

#[test]
fn table_shape() {
    let terminal: Vec<TaskState> = TaskState::ALL
        .into_iter()
        .filter(|s| s.is_terminal())
        .collect();
    assert_eq!(terminal, [TaskState::Cancelled, TaskState::Superseded]);
    // Every state is reachable from PLANNED, and from every state a terminal one is.
    assert_eq!(reachable(TaskState::Planned).len(), TaskState::ALL.len());
    for state in TaskState::ALL {
        assert!(
            !state.allows(state),
            "{state:?} loops onto itself in the table"
        );
        assert!(
            state.is_terminal() || state.allows(TaskState::Superseded),
            "{state:?}"
        );
        assert!(
            reachable(state).iter().any(|s| s.is_terminal()),
            "{state:?}"
        );
        assert!(!reachable(state).contains(&TaskState::Planned) || state == TaskState::Planned);
    }
    // COMPLETED is only reached through VERIFYING.
    let into_completed: Vec<TaskState> = TaskState::ALL
        .into_iter()
        .filter(|s| s.allows(TaskState::Completed))
        .collect();
    assert_eq!(into_completed, [TaskState::Verifying]);
}

proptest! {
    #[test]
    fn disposition_is_only_ever_a_terminal_state(
        from in state(),
        to in prop_oneof![
            proptest::sample::select(TaskState::ALL.iter().map(|s| s.as_str().to_string()).collect::<Vec<_>>()),
            "[A-Za-z_ ]{0,12}",
        ],
        reason in "[ \t\u{1c}\u{1f}\u{a0}\u{200b}a-z]{0,6}",
        active_run in any::<bool>(),
    ) {
        match dispose(from, &to, &reason, active_run) {
            Ok(next) => {
                prop_assert!(next.is_terminal());
                prop_assert_eq!(next.as_str(), to.as_str());
                prop_assert!(from.allows(next));
                prop_assert!(!active_run);
                let substantive = reason
                    .chars()
                    .any(|c| !c.is_whitespace() && !('\u{1c}'..='\u{1f}').contains(&c));
                prop_assert!(substantive);
            }
            Err(error) => prop_assert_eq!(error.code, "INVALID_TRANSITION"),
        }
    }

    #[test]
    fn terminal_states_never_move(from in proptest::sample::select(vec![TaskState::Cancelled, TaskState::Superseded]), blocked in any::<bool>()) {
        for to in TaskState::ALL {
            prop_assert!(dispose(from, to.as_str(), "owner decision", false).is_err());
        }
        prop_assert!(ready(from, blocked).is_err());
    }

    #[test]
    fn ready_is_the_fixed_source_set_gated_by_readiness(from in state(), blocked in any::<bool>()) {
        let outcome = ready(from, blocked);
        if !READY_SOURCES.contains(&from) {
            prop_assert_eq!(outcome.unwrap_err().code, "INVALID_TRANSITION");
        } else if blocked {
            prop_assert_eq!(outcome.unwrap_err().code, "NOT_READY");
        } else {
            prop_assert_eq!(outcome.unwrap(), TaskState::Ready);
            // The table agrees except for READY -> READY (ADK3-003 finding 3).
            prop_assert!(from.allows(TaskState::Ready) || from == TaskState::Ready || from == TaskState::Planned);
        }
    }
}

// --- authority order -----------------------------------------------------------------

proptest! {
    #[test]
    fn documented_precedence_is_a_strict_order(
        a in proptest::sample::select(DOCUMENTED_AUTHORITY.to_vec()),
        b in proptest::sample::select(DOCUMENTED_AUTHORITY.to_vec()),
        c in proptest::sample::select(DOCUMENTED_AUTHORITY.to_vec()),
    ) {
        let over = |x: &str, y: &str| may_override(x, y).unwrap();
        prop_assert!(!over(a, a));
        prop_assert!(!(over(a, b) && over(b, a)));
        prop_assert!(a == b || over(a, b) || over(b, a));
        if over(a, b) && over(b, c) {
            prop_assert!(over(a, c));
        }
    }
}

#[test]
fn runtime_ranks_are_distinct_and_ordered() {
    let ranks: Vec<u8> = Authority::ALL.iter().map(|a| a.rank()).collect();
    assert_eq!(ranks, (0..7).collect::<Vec<u8>>());
    assert!(may_override("x", DOCUMENTED_AUTHORITY[0]).is_none());
}

#[derive(Debug, Clone)]
struct Submission {
    authority: &'static str,
    observation: &'static str,
    value: Value,
}

fn submission() -> impl Strategy<Value = Submission> {
    (
        proptest::sample::select(vec![
            "inference",
            "historical",
            "documentation",
            "code",
            "verified",
            "contract",
            "human",
        ]),
        proptest::sample::select(vec!["DECLARED", "INFERRED", "OBSERVED", "VERIFIED"]),
        proptest::sample::select(vec![
            json!(30),
            json!(45),
            json!(30.0),
            json!("30"),
            json!(true),
        ]),
    )
        .prop_map(|(authority, observation, value)| Submission {
            authority,
            observation,
            value,
        })
}

fn with_evidence(_: &Map<String, Value>) -> Result<(), ControlError> {
    Ok(())
}

proptest! {
    #[test]
    fn claim_sequences_keep_authority(
        lifecycle in proptest::sample::select(LIFECYCLES.to_vec()),
        claims in proptest::collection::vec(submission(), 1..7),
    ) {
        let mut stored: Vec<StoredClaim> = Vec::new();
        for (index, claim) in claims.iter().enumerate() {
            let mut data = Map::new();
            data.insert("subject".into(), json!("ENT-1"));
            data.insert("predicate".into(), json!("retention_days"));
            data.insert("value".into(), claim.value.clone());
            data.insert("source_ref".into(), json!("brief.md"));
            data.insert("authority".into(), json!(claim.authority));
            data.insert("confidence".into(), json!(1));
            data.insert("observation".into(), json!(claim.observation));
            data.insert("evidence_refs".into(), json!(["EVD-1"]));
            let before = stored.clone();
            let decision = decide_claim(&data, Some(lifecycle), &stored, &with_evidence).unwrap();
            let rank = decision.authority;
            // CANONICAL needs eligibility, an ACTIVE subject and no open conflict of equal
            // or higher authority.
            if decision.disposition == Disposition::Canonical {
                prop_assert!(lifecycle == "ACTIVE");
                prop_assert!(claim.observation == "VERIFIED" || matches!(rank, Authority::Human | Authority::Contract));
                for id in &decision.conflicts {
                    let old = before.iter().find(|c| &c.id == id).unwrap();
                    prop_assert!(old.authority < rank);
                }
            }
            // REJECTED only under a strictly higher canonical claim.
            if decision.disposition == Disposition::Rejected {
                let outranked = decision.conflicts.iter().any(|id| {
                    let old = before.iter().find(|c| &c.id == id).unwrap();
                    old.disposition == Disposition::Canonical && old.authority > rank
                });
                prop_assert!(outranked);
            }
            // A claim never touches one with higher authority, and agreeing values never conflict.
            for (id, _) in &decision.updates {
                let old = before.iter().find(|c| &c.id == id).unwrap();
                prop_assert!(old.authority <= rank);
                prop_assert_ne!(encode(&old.value), encode(&claim.value));
            }
            apply_claim(&mut stored, format!("CLM-{index:04}"), &data, &decision);
            // At most one canonical value per subject and predicate.
            let canonical: BTreeSet<String> = stored
                .iter()
                .filter(|c| c.disposition == Disposition::Canonical)
                .map(|c| encode(&c.value))
                .collect();
            prop_assert!(canonical.len() <= 1, "two canonical values: {:?}", canonical);
        }
    }
}

// --- paths ---------------------------------------------------------------------------

proptest! {
    #[test]
    fn normalised_paths_are_fixed_points(
        parts in proptest::collection::vec(
            proptest::sample::select(vec!["a", "src", ".", "..", "", "x.py", ".git", ".env", "k.key", ":", "\\", "é"]),
            0..6,
        ),
        leading_slash in any::<bool>(),
    ) {
        let text = format!("{}{}", if leading_slash { "/" } else { "" }, parts.join("/"));
        if let Ok(normal) = relative_path(&text) {
            prop_assert_eq!(relative_path(&normal).unwrap(), normal.clone());
            prop_assert!(!normal.starts_with('/') && !normal.contains('\\') && !normal.contains(':'));
            prop_assert!(!normal.split('/').any(|p| p == ".." || p.is_empty() || p == ".git"));
        }
    }
}

// --- JSON semantics --------------------------------------------------------------------

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>()
            .prop_filter("finite", |f| f.is_finite())
            .prop_map(Value::from),
        "[a-z\u{e9}\u{1F600}\"\\\n\u{7f}]{0,6}".prop_map(Value::from),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::from),
            proptest::collection::btree_map("[a-c]{1,2}", inner, 0..4)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn float_repr_round_trips(value in any::<f64>().prop_filter("finite", |f| f.is_finite())) {
        let text = py_float_repr(value);
        prop_assert_eq!(text.parse::<f64>().unwrap(), value);
        prop_assert!(text.contains('.') || text.contains('e'));
    }

    #[test]
    fn digest_ignores_key_order_and_equality_is_reflexive(value in json_value()) {
        prop_assert!(py_eq(&value, &value));
        let reordered: Value = serde_json::from_str(&encode(&value)).unwrap();
        prop_assert_eq!(digest(&reordered), digest(&value));
        prop_assert!(encode(&value).is_ascii());
    }

    #[test]
    fn freshness_needs_the_same_binding_and_the_same_bytes(
        recorded in json_value(), current in json_value(), bytes in proptest::collection::vec(any::<u8>(), 0..16), tamper in any::<bool>()
    ) {
        let evidence = Evidence {
            id: "EVD-1".into(), verifier: String::new(), result: "PASS".into(), stale: false,
            run_consistent: None, binding: recorded.clone(), artifact_hash: sha256_hex(&bytes),
            exit_code: json!(0), finished_at: json!(0), acceptance: vec![], obligation_ids: vec![],
            obligation_bindings: None, evidence_class: None,
        };
        let mut found = bytes.clone();
        if tamper { found.push(0); }
        let verdict = fresh(&evidence, &current, &Artifact::Present(found));
        prop_assert_eq!(verdict, py_eq(&recorded, &current) && !tamper);
        prop_assert!(!fresh(&evidence, &recorded, &Artifact::Missing));
        prop_assert!(!fresh(&evidence, &recorded, &Artifact::Linked));
    }
}

// --- ledger ----------------------------------------------------------------------------

proptest! {
    #[test]
    fn appended_chains_verify_and_any_edit_breaks_them(
        runs in proptest::collection::vec(("[a-z]{1,6}", -2i64..3), 1..6),
        victim in any::<prop::sample::Index>(),
        field in proptest::sample::select(vec!["tool", "command", "exit_code", "status", "timestamp_utc", "artifact_sha256"]),
    ) {
        let mut records = Vec::new();
        for (tool, exit_code) in &runs {
            let hash = sha256_hex(tool.as_bytes());
            let record = next_record(&records, &Run {
                timestamp_utc: "2026-12-05T00:00:00+00:00", tool, command: tool, exit_code: *exit_code,
                artifact: "artifact.txt", artifact_sha256: &hash,
            }).unwrap();
            prop_assert_eq!(record["status"].as_str().unwrap(), if *exit_code == 0 { "PASS" } else { "FAIL" });
            records.push(record);
        }
        let report = verify_records(&records, None).unwrap();
        prop_assert_eq!(report.status, "PASS");
        prop_assert_eq!(&report.head_sha256, &records.last().unwrap()["record_sha256"]);
        let index = victim.index(records.len());
        records[index].insert(field.to_string(), json!("EDITED!"));
        let broken = verify_records(&records, None).unwrap();
        prop_assert_eq!(broken.status, "FAIL");
        let expected = format!("record {}: record hash does not match", index + 1);
        prop_assert!(broken.errors.contains(&expected));
    }
}
