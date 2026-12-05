//! Stores that cannot be written (ADK3-112): a file size limit stands in for a full disk, and
//! a version 1 store is backed up before its upgrade and can be restored from that copy.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::TempDir;

fn adk(directory: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_adk"));
    command.arg("--data-dir").arg(directory);
    command
}

/// Runs `adk` with files limited to `kib` KiB: a write past the limit fails as it would on a
/// full disk, instead of stopping the process with SIGXFSZ.
#[cfg(unix)]
fn limited(directory: &Path, kib: u32, args: &[&str]) -> Output {
    Command::new("bash")
        .args([
            "-c",
            r#"trap '' XFSZ; ulimit -f "$1"; shift; exec "$@""#,
            "limited",
        ])
        .arg(kib.to_string())
        .arg(env!("CARGO_BIN_EXE_adk"))
        .arg("--data-dir")
        .arg(directory)
        .args(args)
        .output()
        .unwrap()
}

fn succeeded(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

fn events(directory: &Path) -> u64 {
    let status: Value =
        serde_json::from_str(&succeeded(adk(directory).arg("status").output().unwrap())).unwrap();
    status["events"].as_u64().unwrap()
}

fn store(directory: &Path) -> PathBuf {
    directory.join("observer.sqlite3")
}

#[cfg(unix)]
fn integrity(directory: &Path) -> String {
    Connection::open(store(directory))
        .unwrap()
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap()
}

fn event(number: usize) -> Value {
    json!({
        "schema_version": 1, "event_id": format!("event-{number}"),
        "event_type": "agent.usage.reported",
        "timestamp": format!("2026-12-01T{:02}:{:02}:{:02}Z", number / 3600 % 24, number / 60 % 60, number % 60),
        "received_at": "2026-12-05T00:00:00Z", "session_id": "storage-session",
        "source": {"adapter": "fixture", "adapter_version": "1"}, "attributes": {},
        "measurement": {
            "provenance": "REPORTED", "metric": "input_tokens", "value": number,
            "unit": "tokens", "method": "fixture-counter", "coverage": "complete",
        },
    })
}

#[cfg(unix)]
fn write_events(file: &Path, range: std::ops::Range<usize>) {
    let text: String = range.map(|number| format!("{}\n", event(number))).collect();
    fs::write(file, text).unwrap();
}

#[cfg(unix)]
#[test]
fn an_import_into_a_full_disk_writes_nothing_and_says_so() {
    let root = TempDir::new().unwrap();
    let data = root.path().join("data");
    let small = root.path().join("small.jsonl");
    let large = root.path().join("large.jsonl");
    write_events(&small, 0..3);
    write_events(&large, 3..3003);
    succeeded(adk(&data).arg("setup").output().unwrap());
    succeeded(
        adk(&data)
            .args(["observe", "--input"])
            .arg(&small)
            .output()
            .unwrap(),
    );

    let refused = limited(&data, 256, &["observe", "--input", large.to_str().unwrap()]);
    assert!(!refused.status.success(), "{refused:?}");
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.starts_with("adk: the Observer store ")
            && message.contains("nothing from this batch was written"),
        "{message}"
    );
    assert!(refused.stdout.is_empty(), "{refused:?}");
    assert_eq!(events(&data), 3);
    assert_eq!(integrity(&data), "ok");

    let imported = succeeded(
        adk(&data)
            .args(["observe", "--input"])
            .arg(&large)
            .output()
            .unwrap(),
    );
    assert_eq!(imported.trim(), r#"{"duplicates":0,"inserted":3000}"#);
    assert_eq!(events(&data), 3003);
}

#[cfg(unix)]
fn rollout(path: &Path, lines: u64) {
    let mut text = json!({
        "type": "session_meta", "timestamp": "2026-12-01T10:00:00Z",
        "payload": {"id": "12345678-1234-4321-9876-0123456789ab", "cli_version": "0.173.0"},
    })
    .to_string()
        + "\n";
    for line in 1..=lines {
        let record = json!({
            "type": "event_msg",
            "timestamp": format!("2026-12-01T10:{:02}:{:02}.000Z", line / 60 % 60, line % 60),
            "payload": {"type": "token_count", "info": {"total_token_usage": {
                "input_tokens": line * 10, "output_tokens": line,
            }}},
        });
        text += &format!("{record}\n");
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[cfg(unix)]
fn cursors(directory: &Path) -> i64 {
    Connection::open(store(directory))
        .unwrap()
        .query_row("SELECT count(*) FROM codex_cursors", [], |row| row.get(0))
        .unwrap()
}

#[cfg(unix)]
fn input_total(directory: &Path) -> u64 {
    let text = succeeded(adk(directory).args(["export", "--all"]).output().unwrap());
    text.lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|event| event["measurement"]["metric"] == "input_tokens")
        .map(|event| event["measurement"]["value"].as_u64().unwrap())
        .max()
        .unwrap()
}

#[cfg(unix)]
#[test]
fn a_rollout_read_into_a_full_disk_keeps_its_cursor_behind_the_unwritten_events() {
    let root = TempDir::new().unwrap();
    let data = root.path().join("data");
    let sessions = root.path().join("sessions");
    let file = sessions.join("rollout-full.jsonl");
    rollout(&file, 600);
    succeeded(adk(&data).arg("setup").output().unwrap());

    // One rollout: the error ends the command.
    let refused = limited(
        &data,
        96,
        &["observe-codex", "--rollout", file.to_str().unwrap()],
    );
    assert!(!refused.status.success(), "{refused:?}");
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.contains("nothing from this batch was written"),
        "{message}"
    );
    assert_eq!((events(&data), cursors(&data)), (0, 0));

    // A directory: the rollout is reported once and left for the next scan.
    let deferred = limited(
        &data,
        96,
        &[
            "observe-codex",
            "--sessions-dir",
            sessions.to_str().unwrap(),
        ],
    );
    assert!(deferred.status.success(), "{deferred:?}");
    let message = String::from_utf8_lossy(&deferred.stderr);
    assert!(
        message.starts_with("adk: will retry rollout-full.jsonl: the Observer store ")
            && message.lines().count() == 1,
        "{message}"
    );
    assert_eq!((events(&data), cursors(&data)), (0, 0));
    assert_eq!(integrity(&data), "ok");

    // With room again, every record is read from the start, once.
    succeeded(
        adk(&data)
            .args(["observe-codex", "--sessions-dir"])
            .arg(&sessions)
            .output()
            .unwrap(),
    );
    // A session event, four baselines and two counters for each of the 600 records.
    assert_eq!(events(&data), 1 + 4 + 1200);
    assert_eq!(cursors(&data), 1);
    assert_eq!(input_total(&data), 6000);
}

/// A version 1 store as earlier releases wrote it, with `count` events.
fn version_one(directory: &Path, count: usize) -> Vec<(String, String)> {
    fs::create_dir_all(directory).unwrap();
    let database = Connection::open(store(directory)).unwrap();
    database
        .execute_batch(
            "PRAGMA page_size = 4096;
             PRAGMA journal_mode = WAL;
             CREATE TABLE events (
                 sequence INTEGER PRIMARY KEY,
                 event_id TEXT NOT NULL UNIQUE,
                 payload TEXT NOT NULL
             ) STRICT;
             PRAGMA application_id = 1094994737;
             PRAGMA user_version = 1;",
        )
        .unwrap();
    for number in 0..count {
        let event = event(number);
        database
            .execute(
                "INSERT INTO events (event_id, payload) VALUES (?1, ?2)",
                rusqlite::params![event["event_id"].as_str().unwrap(), event.to_string()],
            )
            .unwrap();
    }
    rows(&database)
}

fn rows(database: &Connection) -> Vec<(String, String)> {
    database
        .prepare("SELECT event_id, payload FROM events ORDER BY sequence")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn backups(directory: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            let name = path.file_name().unwrap().to_string_lossy();
            name.starts_with("observer.sqlite3.schema1-") && name.ends_with(".bak")
        })
        .collect();
    found.sort();
    found
}

fn header(path: &Path) -> (i32, i32) {
    let database = Connection::open(path).unwrap();
    let read = |name| {
        database
            .pragma_query_value(None, name, |row| row.get(0))
            .unwrap()
    };
    (read("application_id"), read("user_version"))
}

#[test]
fn a_version_one_store_is_backed_up_before_its_upgrade_and_restores_from_the_copy() {
    let root = TempDir::new().unwrap();
    let data = root.path().join("data");
    let original = version_one(&data, 50);

    assert_eq!(events(&data), 50);
    assert_eq!(header(&store(&data)), (1_094_994_737, 2));
    let copies = backups(&data);
    assert_eq!(copies.len(), 1, "{copies:?}");
    // The copy is the store an earlier release reads: version 1, the same events, no facts.
    assert_eq!(header(&copies[0]), (1_094_994_737, 1));
    let copy = Connection::open(&copies[0]).unwrap();
    assert_eq!(rows(&copy), original);
    let tables: i64 = copy
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('facts', 'events_facts')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 0);
    drop(copy);
    let upgraded = succeeded(adk(&data).args(["export", "--all"]).output().unwrap());

    // Restoring: the copy replaces the store, which upgrades again to the same content.
    for suffix in ["", "-wal", "-shm"] {
        let _ = fs::remove_file(data.join(format!("observer.sqlite3{suffix}")));
    }
    fs::copy(&copies[0], store(&data)).unwrap();
    let restored = succeeded(adk(&data).args(["export", "--all"]).output().unwrap());
    assert_eq!(restored, upgraded);
    assert_eq!(header(&store(&data)), (1_094_994_737, 2));
    // The restored store was backed up again; the first copy is untouched.
    assert_eq!(backups(&data).len(), 2);
    assert_eq!(rows(&Connection::open(&copies[0]).unwrap()), original);
}

#[cfg(unix)]
#[test]
fn a_version_one_store_that_cannot_be_backed_up_is_left_unchanged() {
    let root = TempDir::new().unwrap();
    let data = root.path().join("data");
    let original = version_one(&data, 3000);
    // Leave no write-ahead log behind, so the limited command only reads the store file.
    Connection::open(store(&data))
        .unwrap()
        .pragma_update_and_check(None, "journal_mode", "DELETE", |row| {
            row.get::<_, String>(0)
        })
        .unwrap();
    let before: Vec<_> = fs::read_dir(&data)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(before.len(), 1, "{before:?}");

    let refused = limited(&data, 256, &["status"]);
    assert!(!refused.status.success(), "{refused:?}");
    let message = String::from_utf8_lossy(&refused.stderr);
    assert!(
        message.starts_with("adk: cannot back up the version 1 store before upgrading it")
            && message.contains("left unchanged"),
        "{message}"
    );
    let after: Vec<_> = fs::read_dir(&data)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(after, before);
    assert_eq!(header(&store(&data)), (1_094_994_737, 1));
    assert_eq!(rows(&Connection::open(store(&data)).unwrap()), original);
    assert_eq!(integrity(&data), "ok");

    assert_eq!(events(&data), 3000);
    assert_eq!(backups(&data).len(), 1);
}
