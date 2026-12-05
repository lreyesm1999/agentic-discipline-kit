//! Counter replay rules (ADK3-111) and writes that the store cannot take (ADK3-112).

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

fn reading(id: &str, adapter: &str, at: &str, value: u64, provenance: &str) -> Value {
    json!({
        "schema_version": 1, "event_id": id, "event_type": "agent.usage.reported",
        "timestamp": at, "received_at": "2026-12-05T00:00:00Z", "session_id": "thread",
        "source": {"adapter": adapter, "adapter_version": "1"}, "attributes": {},
        "measurement": {
            "provenance": provenance, "metric": "input_tokens", "value": value,
            "unit": "tokens", "method": "fixture-counter", "coverage": "complete",
            "semantics": "CUMULATIVE_COUNTER", "counter_id": "thread",
        },
    })
}

fn jsonl(events: &[Value]) -> String {
    events.iter().map(|event| format!("{event}\n")).collect()
}

fn store(root: &Path, name: &str, events: &[Value]) -> PathBuf {
    let path = root.join(name).join("observer.sqlite3");
    setup(&path).unwrap();
    import(&path, jsonl(events).as_bytes()).unwrap();
    path
}

fn usage(path: &Path) -> Value {
    let page = dashboard(
        path,
        TimelineFilter {
            adapter: None,
            session: None,
            project: None,
            source: None,
            errors_only: false,
            before: None,
            search: None,
            trace: None,
            task: None,
            kind: None,
            day: None,
            from: None,
            include_sessions: false,
        },
    )
    .unwrap();
    serde_json::to_value(page).unwrap()["totals"]["usage"]["input_tokens"].clone()
}

/// The readings a Codex thread and an imported series with no reset rule both report: a
/// baseline, a rise, a drop and a rise again.
fn rise_drop_rise(adapter: &str) -> Vec<Value> {
    vec![
        reading(
            &format!("{adapter}-a0"),
            adapter,
            "2026-12-01T10:00:00Z",
            0,
            "INFERRED",
        ),
        reading(
            &format!("{adapter}-a1"),
            adapter,
            "2026-12-01T10:00:01Z",
            100,
            "REPORTED",
        ),
        reading(
            &format!("{adapter}-a2"),
            adapter,
            "2026-12-01T10:00:02Z",
            30,
            "REPORTED",
        ),
        reading(
            &format!("{adapter}-a3"),
            adapter,
            "2026-12-01T10:00:03Z",
            50,
            "REPORTED",
        ),
    ]
}

#[test]
fn a_codex_counter_that_drops_restarts_and_counts_on_from_the_drop() {
    let root = TempDir::new().unwrap();
    let total = usage(&store(root.path(), "codex", &rise_drop_rise("codex")));
    // 100, then a restart whose own delta is unknown, then 20 more from the restart.
    assert_eq!(total["value"], "120", "{total}");
    assert_eq!(total["resets"], 1, "{total}");
    assert_eq!(total["decreases"], 0, "{total}");
    assert_eq!(total["excluded"], 1, "{total}");
    assert_eq!(total["missing_baselines"], 0, "{total}");
    assert_eq!(total["partial"], true, "{total}");
}

#[test]
fn a_drop_without_a_provider_reset_rule_is_left_out_and_never_lowers_the_series() {
    let root = TempDir::new().unwrap();
    let total = usage(&store(root.path(), "fixture", &rise_drop_rise("fixture")));
    // Both readings below 100 contradict the series; nothing is counted twice.
    assert_eq!(total["value"], "100", "{total}");
    assert_eq!(total["decreases"], 2, "{total}");
    assert_eq!(total["resets"], 0, "{total}");
    assert_eq!(total["excluded"], 2, "{total}");
    assert_eq!(total["partial"], true, "{total}");
}

#[test]
fn claude_code_has_no_cumulative_reset_rule() {
    // Claude Code reports delta counters per response; a cumulative series under its name is
    // an import, and a drop in it is a conflict, not a restart.
    let root = TempDir::new().unwrap();
    let total = usage(&store(
        root.path(),
        "claude",
        &rise_drop_rise("claude-code"),
    ));
    assert_eq!(total["value"], "100", "{total}");
    assert_eq!(total["decreases"], 2, "{total}");
    assert_eq!(total["resets"], 0, "{total}");
}

#[test]
fn a_series_without_a_baseline_reports_its_first_reading_as_missing_one() {
    let root = TempDir::new().unwrap();
    let total = usage(&store(
        root.path(),
        "unbaselined",
        &[
            reading("b1", "codex", "2026-12-01T10:00:01Z", 10, "REPORTED"),
            reading("b2", "codex", "2026-12-01T10:00:02Z", 25, "REPORTED"),
            reading("b3", "codex", "2026-12-01T10:00:03Z", 25, "REPORTED"),
        ],
    ));
    assert_eq!(total["value"], "15", "{total}");
    assert_eq!(total["missing_baselines"], 1, "{total}");
    assert_eq!(total["excluded"], 1, "{total}");
    assert_eq!(total["ambiguous"], 0, "{total}");
    assert_eq!(total["partial"], true, "{total}");
}

#[test]
fn readings_at_one_instant_are_ordered_the_same_way_and_reported_as_ambiguous() {
    let root = TempDir::new().unwrap();
    let readings = [
        reading("c0", "fixture", "2026-12-01T10:00:00Z", 0, "INFERRED"),
        reading("c1", "fixture", "2026-12-01T10:00:01Z", 10, "REPORTED"),
        reading("c2", "fixture", "2026-12-01T10:00:02Z", 40, "REPORTED"),
        reading("c3", "fixture", "2026-12-01T10:00:02.000Z", 25, "REPORTED"),
        // The same value again at the same instant is a repeat, not an ambiguity.
        reading("c4", "fixture", "2026-12-01T10:00:02Z", 40, "REPORTED"),
        reading("c5", "fixture", "2026-12-01T10:00:03Z", 50, "REPORTED"),
    ];
    let forward = usage(&store(root.path(), "forward", &readings));
    let mut reversed = readings.to_vec();
    reversed.reverse();
    let backward = usage(&store(root.path(), "backward", &reversed));
    // Every order of storage gives the same deltas: 10, 15, 15, 0, 10.
    assert_eq!(forward, backward);
    assert_eq!(forward["value"], "50", "{forward}");
    assert_eq!(forward["ambiguous"], 1, "{forward}");
    assert_eq!(forward["excluded"], 0, "{forward}");
    assert_eq!(forward["partial"], true, "{forward}");
}

#[test]
fn an_inferred_baseline_at_the_first_reading_instant_is_not_ambiguous() {
    let root = TempDir::new().unwrap();
    let total = usage(&store(
        root.path(),
        "baseline",
        &[
            reading("d0", "codex", "2026-12-01T10:00:00Z", 0, "INFERRED"),
            reading("d1", "codex", "2026-12-01T10:00:00Z", 7, "REPORTED"),
        ],
    ));
    assert_eq!(total["value"], "7", "{total}");
    assert_eq!(total["ambiguous"], 0, "{total}");
    assert_eq!(total["partial"], false, "{total}");
}

/// A version 1 store as earlier releases wrote it: the events table only.
fn version_one(path: &Path, events: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let database = Connection::open(path).unwrap();
    database
        .execute_batch(
            "PRAGMA page_size = 4096;
             CREATE TABLE events (
                 sequence INTEGER PRIMARY KEY,
                 event_id TEXT NOT NULL UNIQUE,
                 payload TEXT NOT NULL
             ) STRICT;
             PRAGMA application_id = 1094994737;
             PRAGMA user_version = 1;",
        )
        .unwrap();
    for event in events {
        let payload =
            serde_json::to_string(&event::decode(event.to_string().as_bytes()).unwrap()).unwrap();
        database
            .execute(
                "INSERT INTO events (event_id, payload) VALUES (?1, ?2)",
                params![event["event_id"].as_str().unwrap(), payload],
            )
            .unwrap();
    }
}

#[test]
fn version_one_readings_give_the_same_deltas_after_the_upgrade() {
    let root = TempDir::new().unwrap();
    let mut readings = rise_drop_rise("codex");
    readings.extend(rise_drop_rise("fixture"));
    readings.push(reading(
        "e1",
        "fixture",
        "2026-12-01T10:00:02Z",
        120,
        "REPORTED",
    ));
    let old = root.path().join("old").join("observer.sqlite3");
    version_one(&old, &readings);
    let fresh = store(root.path(), "fresh", &readings);
    let mut exported = [Vec::new(), Vec::new()];
    export(&old, -1, &mut exported[0]).unwrap();
    export(&fresh, -1, &mut exported[1]).unwrap();
    assert_eq!(exported[0], exported[1]);
    assert_eq!(usage(&old), usage(&fresh));
}

fn usage_event(number: usize) -> event::Event {
    let mut value = reading(
        &format!("bulk-{number}"),
        "codex",
        "2026-12-01T10:00:00Z",
        number as u64,
        "REPORTED",
    );
    value["timestamp"] = json!(format!(
        "2026-12-01T10:{:02}:{:02}Z",
        number / 60 % 60,
        number % 60
    ));
    event::decode(value.to_string().as_bytes()).unwrap()
}

fn cursor(offset: i64) -> Cursor {
    Cursor {
        offset,
        anchor: format!("anchor-{offset}"),
        signature: "signature".into(),
    }
}

fn integrity(path: &Path) -> String {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap()
}

/// Lets the store grow by `pages` pages at most from now on, as a full disk would.
fn fill(database: &Connection, pages: u32) {
    let used: u32 = database
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .unwrap();
    database
        .pragma_update(None, "max_page_count", used + pages)
        .unwrap();
}

#[test]
fn a_batch_the_full_store_refuses_leaves_events_and_cursor_as_they_were() {
    let root = TempDir::new().unwrap();
    let path = root.path().join("observer.sqlite3");
    setup(&path).unwrap();
    let mut codex = CodexStore::open(&path).unwrap();
    let first = (0..3).map(usage_event).collect();
    codex
        .commit("rollout", None, &cursor(10), first, BatchCounts::default())
        .unwrap()
        .unwrap();

    fill(&codex.0, 1);
    let batch = || (3..600).map(usage_event).collect::<Vec<_>>();
    let error = codex
        .commit(
            "rollout",
            Some(&cursor(10)),
            &cursor(20),
            batch(),
            BatchCounts::default(),
        )
        .err()
        .expect("the full store refuses the batch")
        .to_string();
    assert!(
        error.contains("the Observer store could not be written (the disk is full"),
        "{error}"
    );
    assert!(
        error.contains("nothing from this batch was written"),
        "{error}"
    );
    assert!(codex.cursor("rollout").unwrap() == Some(cursor(10)));
    assert_eq!(event_count(&path).unwrap(), 3);
    assert_eq!(integrity(&path), "ok");

    // Once there is room, the same batch is read again from the unmoved cursor.
    codex
        .0
        .pragma_update(None, "max_page_count", MAX_PAGES)
        .unwrap();
    let counts = codex
        .commit(
            "rollout",
            Some(&cursor(10)),
            &cursor(20),
            batch(),
            BatchCounts::default(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(counts.inserted, 597);
    assert!(codex.cursor("rollout").unwrap() == Some(cursor(20)));
    assert_eq!(event_count(&path).unwrap(), 600);
}

#[test]
fn an_import_the_full_store_refuses_stores_none_of_its_events() {
    let root = TempDir::new().unwrap();
    let path = root.path().join("observer.sqlite3");
    setup(&path).unwrap();
    let mut database = writer(&path).unwrap();
    fill(&database, 1);
    let input = jsonl(
        &(0..600)
            .map(|number| serde_json::to_value(usage_event(number)).unwrap())
            .collect::<Vec<_>>(),
    );
    let error = import_into(&mut database, input.as_bytes())
        .map_err(unwritten)
        .expect_err("the full store refuses the import")
        .to_string();
    assert!(
        error.contains("the Observer store could not be written (the disk is full"),
        "{error}"
    );
    drop(database);
    assert_eq!(event_count(&path).unwrap(), 0);
    assert_eq!(integrity(&path), "ok");
    assert_eq!(import(&path, input.as_bytes()).unwrap(), (600, 0));
}

#[test]
fn an_upgrade_the_full_store_refuses_leaves_a_version_one_store() {
    let root = TempDir::new().unwrap();
    let path = root.path().join("observer.sqlite3");
    let events: Vec<Value> = (0..400)
        .map(|number| serde_json::to_value(usage_event(number)).unwrap())
        .collect();
    version_one(&path, &events);
    let mut database = Connection::open(&path).unwrap();
    fill(&database, 0);
    let error = upgrade(&mut database).map_err(unwritten).unwrap_err();
    assert!(error.to_string().contains("the disk is full"), "{error}");
    drop(database);
    let database = Connection::open(&path).unwrap();
    let version: i32 = database
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let facts: i64 = database
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('facts', 'events_facts')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!((version, facts), (1, 0));
    assert_eq!(integrity(&path), "ok");
    drop(database);
    // The next open backs it up and upgrades it.
    assert_eq!(event_count(&path).unwrap(), 400);
}
