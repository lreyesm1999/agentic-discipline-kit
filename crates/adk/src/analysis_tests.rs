//! Session analysis (ADK3-132): bounded, indexed reads that report only what events establish.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::super::{import, setup};
use super::*;

fn event(
    id: &str,
    session: &str,
    adapter: &str,
    kind: &str,
    at: &str,
    attributes: Value,
    measurement: Value,
) -> Value {
    json!({
        "schema_version": 1, "event_id": id, "event_type": kind, "timestamp": at,
        "received_at": "2026-12-05T00:00:00Z", "session_id": session, "project_id": "kit",
        "source": {"adapter": adapter, "adapter_version": "1"},
        "attributes": attributes, "measurement": measurement,
    })
}

fn delta(id: &str, at: &str, model: Option<&str>, metric: &str, value: u64) -> Value {
    let attributes = model.map_or_else(|| json!({}), |model| json!({ "model": model }));
    event(
        id,
        "chat",
        "claude-code",
        "agent.usage.reported",
        at,
        attributes,
        json!({
            "provenance": "REPORTED", "metric": metric, "value": value, "unit": "tokens",
            "method": "fixture-counter", "coverage": "complete", "semantics": "DELTA_COUNTER",
        }),
    )
}

fn cumulative(id: &str, at: &str, value: u64, provenance: &str) -> Value {
    event(
        id,
        "thread",
        "codex",
        if provenance == "INFERRED" {
            "agent.usage.baseline"
        } else {
            "agent.usage.reported"
        },
        at,
        json!({}),
        json!({
            "provenance": provenance, "metric": "input_tokens", "value": value, "unit": "tokens",
            "method": "fixture-counter",
            "coverage": if provenance == "INFERRED" { "complete" } else { "partial" },
            "semantics": "CUMULATIVE_COUNTER", "counter_id": "thread",
        }),
    )
}

fn plain(id: &str, session: &str, kind: &str, at: &str, status: Option<&str>) -> Value {
    let attributes = status.map_or_else(|| json!({}), |status| json!({ "status": status }));
    event(
        id,
        session,
        "claude-code",
        kind,
        at,
        attributes,
        json!({"provenance": "UNKNOWN"}),
    )
}

fn duration(id: &str, at: &str, value: u64, provenance: &str) -> Value {
    event(
        id,
        "tools",
        "claude-code",
        "agent.tool.completed",
        at,
        json!({"status": "ok"}),
        json!({
            "provenance": provenance, "metric": "duration", "value": value,
            "unit": "milliseconds", "method": "fixture-clock", "coverage": "complete",
        }),
    )
}

fn store(root: &Path, events: &[Value]) -> PathBuf {
    let path = root.join("observer.sqlite3");
    setup(&path).unwrap();
    let lines: String = events.iter().map(|event| format!("{event}\n")).collect();
    import(&path, lines.as_bytes()).unwrap();
    path
}

fn analysis(path: &Path, adapter: &str, session: &str, project: Option<&str>) -> Value {
    serde_json::to_value(session_analysis(path, adapter, session, project).unwrap()).unwrap()
}

fn codes(analysis: &Value) -> Vec<(String, u64)> {
    analysis["health"]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| {
            (
                finding["code"].as_str().unwrap().to_owned(),
                finding["count"].as_u64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn usage_is_split_by_the_model_each_response_names_and_unnamed_usage_is_flagged() {
    let root = TempDir::new().unwrap();
    let path = store(
        root.path(),
        &[
            plain(
                "seen",
                "chat",
                "agent.session.observed",
                "2026-12-01T10:00:00Z",
                None,
            ),
            delta(
                "a-in",
                "2026-12-01T10:00:05Z",
                Some("opus"),
                "input_tokens",
                100,
            ),
            delta(
                "a-out",
                "2026-12-01T10:00:05Z",
                Some("opus"),
                "output_tokens",
                40,
            ),
            delta(
                "b-in",
                "2026-12-01T10:02:05Z",
                Some("haiku"),
                "input_tokens",
                7,
            ),
            delta("c-in", "2026-12-01T10:02:10Z", None, "input_tokens", 3),
            // Another session and another adapter never reach this one.
            plain(
                "other",
                "else",
                "agent.session.observed",
                "2026-12-01T10:00:01Z",
                None,
            ),
        ],
    );
    let page = analysis(&path, "claude-code", "chat", None);

    assert_eq!(page["session"]["events"], 5);
    assert_eq!(page["session"]["status"], "UNKNOWN");
    assert_eq!(page["analysed_events"], 5);
    assert_eq!(page["truncated"], false);
    assert_eq!(page["resources"]["totals"]["input_tokens"]["value"], "110");
    assert_eq!(page["resources"]["totals"]["output_tokens"]["value"], "40");
    let models = page["resources"]["models"].as_array().unwrap();
    let by_name = |name: Value| {
        models
            .iter()
            .find(|entry| entry["model"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(by_name(json!(null))["usage"]["input_tokens"]["value"], "3");
    assert_eq!(
        by_name(json!("haiku"))["usage"]["input_tokens"]["value"],
        "7"
    );
    assert_eq!(
        by_name(json!("opus"))["usage"]["input_tokens"]["value"],
        "100"
    );
    assert_eq!(
        by_name(json!("opus"))["usage"]["output_tokens"]["value"],
        "40"
    );

    // Time: what the signals establish, and nothing about active work.
    let time = &page["time"];
    assert_eq!(time["span_milliseconds"], 130_000);
    assert_eq!(time["signal_instants"], 4);
    assert_eq!(time["usage_instants"], 3);
    assert_eq!(time["first_usage"], "2026-12-01T10:00:05.000Z");
    assert_eq!(time["last_usage"], "2026-12-01T10:02:10.000Z");
    let gaps = time["longest_gaps"].as_array().unwrap();
    let lengths: Vec<_> = gaps.iter().map(|gap| gap["milliseconds"].clone()).collect();
    assert_eq!(lengths, [json!(120_000), json!(5_000), json!(5_000)]);
    assert_eq!(gaps[0]["from"], "2026-12-01T10:00:05.000Z");
    assert_eq!(gaps[0]["to"], "2026-12-01T10:02:05.000Z");
    assert_eq!(time["durations"], json!([]));

    assert_eq!(page["health"]["state"], "qualified");
    assert_eq!(
        codes(&page),
        [
            ("model_unreported".to_owned(), 1),
            ("lifecycle_unknown".to_owned(), 1)
        ]
    );
}

#[test]
fn a_codex_thread_reports_its_restart_and_partial_coverage_but_not_a_baseline_it_has() {
    let root = TempDir::new().unwrap();
    let path = store(
        root.path(),
        &[
            cumulative("t0", "2026-12-01T10:00:00Z", 0, "INFERRED"),
            cumulative("t1", "2026-12-01T10:00:01Z", 100, "REPORTED"),
            cumulative("t2", "2026-12-01T10:00:02Z", 30, "REPORTED"),
            cumulative("t3", "2026-12-01T10:00:03Z", 50, "REPORTED"),
        ],
    );
    let page = analysis(&path, "codex", "thread", Some("kit"));

    let input = &page["resources"]["totals"]["input_tokens"];
    assert_eq!(input["value"], "120");
    assert_eq!(input["resets"], 1);
    assert_eq!(input["missing_baselines"], 0);
    assert_eq!(page["resources"]["models"][0]["model"], json!(null));
    assert_eq!(
        page["resources"]["models"][0]["usage"]["input_tokens"]["value"],
        "120"
    );
    assert_eq!(page["health"]["state"], "qualified");
    assert_eq!(
        codes(&page),
        [
            ("resets".to_owned(), 1),
            // The restart has no delta, so it is left out of the sum.
            ("excluded_readings".to_owned(), 1),
            ("partial_coverage".to_owned(), 3),
            ("model_unreported".to_owned(), 3),
            ("lifecycle_unknown".to_owned(), 1)
        ]
    );
}

#[test]
fn a_series_without_a_baseline_is_reported_as_missing_one() {
    let root = TempDir::new().unwrap();
    let path = store(
        root.path(),
        &[
            cumulative("t1", "2026-12-01T10:00:01Z", 100, "REPORTED"),
            cumulative("t2", "2026-12-01T10:00:02Z", 130, "REPORTED"),
        ],
    );
    let page = analysis(&path, "codex", "thread", None);
    assert_eq!(page["resources"]["totals"]["input_tokens"]["value"], "30");
    assert!(codes(&page).contains(&("missing_baselines".to_owned(), 1)));
}

#[test]
fn errors_and_failures_ask_for_attention_and_only_trusted_durations_are_summed() {
    let root = TempDir::new().unwrap();
    let path = store(
        root.path(),
        &[
            plain(
                "start",
                "tools",
                "agent.session.started",
                "2026-12-01T10:00:00Z",
                None,
            ),
            duration("d1", "2026-12-01T10:00:01Z", 800, "MEASURED"),
            duration("d2", "2026-12-01T10:00:02Z", 1_200, "REPORTED"),
            duration("d3", "2026-12-01T10:00:03Z", 9_000, "ESTIMATED"),
            plain(
                "broken",
                "tools",
                "agent.tool.completed",
                "2026-12-01T10:00:04Z",
                Some("error"),
            ),
            plain(
                "end",
                "tools",
                "agent.session.failed",
                "2026-12-01T10:00:05Z",
                None,
            ),
        ],
    );
    let page = analysis(&path, "claude-code", "tools", None);

    assert_eq!(page["session"]["status"], "FAILED");
    assert_eq!(
        page["time"]["durations"],
        json!([{
            "kind": "agent.tool.completed", "counted": 2, "excluded": 1,
            "total_milliseconds": 2000.0, "longest_milliseconds": 1200.0,
        }])
    );
    assert_eq!(page["health"]["state"], "attention");
    assert_eq!(page["health"]["errors"], 2);
    assert_eq!(
        codes(&page),
        [("failed".to_owned(), 1), ("errors".to_owned(), 2)]
    );
    assert_eq!(page["resources"]["totals"], json!({}));
}

#[test]
fn a_session_longer_than_the_bound_is_read_up_to_it_and_reported_as_truncated() {
    let root = TempDir::new().unwrap();
    let events: Vec<Value> = (0..6)
        .map(|second| {
            delta(
                &format!("r{second}"),
                &format!("2026-12-01T10:00:0{second}Z"),
                Some("opus"),
                "input_tokens",
                10,
            )
        })
        .collect();
    let path = store(root.path(), &events);
    let database = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let page =
        serde_json::to_value(analyse(&database, "claude-code", "chat", None, 4).unwrap()).unwrap();

    assert_eq!(page["session"]["events"], 6);
    assert_eq!(page["analysed_events"], 4);
    assert_eq!(page["limit"], 4);
    assert_eq!(page["truncated"], true);
    // The oldest events are the ones read.
    assert_eq!(page["resources"]["totals"]["input_tokens"]["value"], "40");
    assert_eq!(page["time"]["last_usage"], "2026-12-01T10:00:03.000Z");
    assert!(codes(&page).contains(&("truncated".to_owned(), 2)));
}

#[test]
fn an_unknown_session_or_another_project_gives_no_session_and_no_findings() {
    let root = TempDir::new().unwrap();
    let path = store(
        root.path(),
        &[delta(
            "a",
            "2026-12-01T10:00:00Z",
            Some("opus"),
            "input_tokens",
            1,
        )],
    );
    for page in [
        analysis(&path, "claude-code", "missing", None),
        analysis(&path, "codex", "chat", None),
        analysis(&path, "claude-code", "chat", Some("elsewhere")),
    ] {
        assert_eq!(page["session"], json!(null));
        assert_eq!(page["analysed_events"], 0);
        assert_eq!(page["health"]["state"], "clear");
        assert_eq!(page["health"]["findings"], json!([]));
    }
}

fn plan(database: &Connection, sql: &str) -> String {
    let mut statement = database
        .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
        .unwrap();
    let rows = statement
        .query_map(params!["chat", "claude-code", None::<String>, 10], |row| {
            row.get::<_, String>(3)
        })
        .unwrap();
    rows.map(|row| row.unwrap()).collect::<Vec<_>>().join("\n")
}

#[test]
fn every_analysis_read_uses_the_session_index_and_an_older_store_gets_it_back() {
    let root = TempDir::new().unwrap();
    let path = store(
        root.path(),
        &[delta(
            "a",
            "2026-12-01T10:00:00Z",
            Some("opus"),
            "input_tokens",
            1,
        )],
    );
    let database = Connection::open(&path).unwrap();
    for sql in [
        "SELECT count(*), max(sequence), min(instant), max(instant), max(project)
         FROM facts WHERE session = ?1 AND adapter = ?2 AND (?3 IS NULL OR project IS ?3) AND ?4",
        "SELECT kind, status FROM facts
         WHERE session = ?1 AND adapter = ?2 AND (?3 IS NULL OR project IS ?3) AND ?4
           AND kind IN ('agent.session.completed', 'agent.session.failed',
                        'agent.session.interrupted', 'agent.session.started')
         ORDER BY instant DESC, sequence DESC LIMIT 1",
        "SELECT sequence FROM facts WHERE session = ?1 AND adapter = ?2
           AND (?3 IS NULL OR project IS ?3) ORDER BY instant, sequence LIMIT ?4",
    ] {
        let plan = plan(&database, sql);
        assert!(plan.contains("USING INDEX facts_session"), "{plan}");
        assert!(!plan.contains("USE TEMP B-TREE"), "{plan}");
    }

    // A store written before the index existed gets it the next time it is set up.
    database.execute_batch("DROP INDEX facts_session").unwrap();
    drop(database);
    setup(&path).unwrap();
    let database = Connection::open(&path).unwrap();
    let indexed: bool = database
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'index' AND name = 'facts_session'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(indexed);
}
