//! Faults and recovery: interrupted writes, concurrent and blocked writers, tampering,
//! and reopening after a crash or an abandoned transaction.

use crate::common::{rows, scratch};
use adk_assurance_store::{Record, Store, StoreError};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

fn record(value: Value) -> Record {
    value.as_object().cloned().expect("object")
}

fn seeded(label: &str) -> (PathBuf, Store) {
    let path = scratch(label).join("state.db");
    let mut store = Store::open(&path, true).expect("create");
    store
        .transaction(|s| s.put("task", &record(json!({"id": "T1", "n": 1})), None, "local"))
        .expect("seed");
    (path, store)
}

fn counts(store: &Store) -> Vec<Value> {
    ["records", "revisions", "events", "search"]
        .iter()
        .map(|table| rows(store, &format!("SELECT COUNT(*) AS n FROM {table}"))[0]["n"].clone())
        .collect()
}

fn raw(path: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(path).expect("raw connection")
}

#[test]
fn a_write_interrupted_half_way_leaves_nothing_behind() {
    let (path, mut store) = seeded("interrupted");
    // Without the search table, an entity write stores its row and revision, then fails.
    raw(&path).execute_batch("DROP TABLE search").expect("drop");
    let before = rows(&store, "SELECT * FROM records");
    let result = store.transaction(|s| {
        s.bump()?;
        s.put("entity", &record(json!({"name": "Orders"})), None, "local")
    });
    assert!(matches!(result, Err(StoreError::Sqlite(_))), "{result:?}");
    assert!(!store.in_transaction());
    assert_eq!(rows(&store, "SELECT * FROM records"), before);
    assert_eq!(store.knowledge_version().expect("kv"), 0);
    assert_eq!(store.audit().expect("audit").records, 1);
}

#[test]
fn a_panic_inside_a_transaction_rolls_back_and_the_store_stays_usable() {
    let (_, mut store) = seeded("panic");
    let before = counts(&store);
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = store.transaction(|s| -> Result<(), StoreError> {
            s.put("task", &record(json!({"id": "T2"})), None, "local")?;
            panic!("agent crashed mid-write");
        });
    }));
    assert!(caught.is_err());
    assert!(!store.in_transaction());
    assert_eq!(counts(&store), before);
    store
        .transaction(|s| s.put("task", &record(json!({"id": "T2"})), None, "local"))
        .expect("usable after the panic");
    assert_eq!(store.audit().expect("audit").status, "PASS");
}

#[test]
fn concurrent_writers_from_the_same_version_get_exactly_one_conflict() {
    let (path, store) = seeded("concurrent");
    store.close().expect("close");
    let writers = 4;
    let barrier = Arc::new(Barrier::new(writers));
    let handles: Vec<_> = (0..writers)
        .map(|n| {
            let path = path.clone();
            let barrier = Arc::clone(&barrier);
            std::thread::spawn(move || {
                let mut store = Store::open(&path, false).expect("open");
                let current = store.get("T1", Some("task")).expect("read");
                let version = current["version"].as_i64();
                let mut changed = current.clone();
                changed.insert("n".into(), json!(100 + n));
                barrier.wait();
                store
                    .transaction(|s| s.put("task", &changed, version, &format!("agent-{n}")))
                    .map(|_| ())
                    .map_err(|e| e.code())
            })
        })
        .collect();
    let outcomes: Vec<_> = handles
        .into_iter()
        .map(|h| h.join().expect("thread"))
        .collect();
    let wins = outcomes.iter().filter(|o| o.is_ok()).count();
    let conflicts = outcomes
        .iter()
        .filter(|o| **o == Err(Some("VERSION_CONFLICT")))
        .count();
    assert_eq!((wins, conflicts), (1, writers - 1), "{outcomes:?}");
    let store = Store::open(&path, false).expect("reopen");
    assert_eq!(store.get("T1", None).expect("get")["version"], 2);
    let audit = store.audit().expect("audit");
    assert_eq!((audit.records, audit.status), (2, "PASS"));
}

#[test]
fn a_writer_waits_for_a_short_lock_and_fails_cleanly_on_a_long_one() {
    let (path, mut store) = seeded("busy");
    // Short: another connection holds the write lock for 300 ms; busy_timeout waits.
    let holder = std::thread::spawn({
        let path = path.clone();
        move || {
            let other = raw(&path);
            other.execute_batch("BEGIN IMMEDIATE").expect("lock");
            std::thread::sleep(Duration::from_millis(300));
            other.execute_batch("COMMIT").expect("release");
        }
    });
    std::thread::sleep(Duration::from_millis(50));
    store.transaction(|s| s.bump()).expect("waits for the lock");
    holder.join().expect("holder");

    // Long: the lock outlives busy_timeout (5 s); the write fails and nothing is held.
    let other = raw(&path);
    other.execute_batch("BEGIN IMMEDIATE").expect("lock");
    let started = Instant::now();
    let blocked = store.transaction(|s| s.bump());
    assert!(matches!(blocked, Err(StoreError::Sqlite(_))), "{blocked:?}");
    assert!(
        started.elapsed() >= Duration::from_secs(4),
        "waited busy_timeout"
    );
    assert!(!store.in_transaction());
    other.execute_batch("ROLLBACK").expect("release");
    assert_eq!(store.transaction(|s| s.bump()).expect("retry"), 2);
}

#[test]
fn the_audit_log_is_append_only() {
    let (path, mut store) = seeded("tamper");
    store
        .transaction(|s| s.put("task", &record(json!({"id": "T2"})), None, "local"))
        .expect("second");
    let guard = raw(&path);
    assert!(
        guard
            .execute_batch("UPDATE events SET actor='x' WHERE seq=1")
            .is_err()
    );
    assert!(
        guard
            .execute_batch("DELETE FROM events WHERE seq=1")
            .is_err()
    );
    assert_eq!(store.audit().expect("intact").status, "PASS");
}

#[test]
fn tampering_any_link_of_a_longer_chain_is_detected() {
    for tamper in [
        "UPDATE events SET payload='{}' WHERE seq=2",
        "UPDATE events SET timestamp=timestamp+1 WHERE seq=2",
        "UPDATE events SET actor='mallory' WHERE seq=3",
        "UPDATE events SET previous_hash=NULL WHERE seq=2",
        "UPDATE events SET hash='0' WHERE seq=2",
        "DELETE FROM events WHERE seq=2",
        "DELETE FROM events WHERE seq=1",
        "UPDATE events SET seq=9 WHERE seq=3",
    ] {
        let (path, mut store) = seeded("chain");
        for id in ["T2", "T3"] {
            store
                .transaction(|s| s.put("task", &record(json!({"id": id})), None, "local"))
                .expect("write");
        }
        assert_eq!(store.audit().expect("intact").records, 3);
        raw(&path)
            .execute_batch(&format!(
                "DROP TRIGGER events_no_update; DROP TRIGGER events_no_delete; {tamper};"
            ))
            .expect("tamper");
        assert_eq!(
            store.audit().err().and_then(|e| e.code()),
            Some("AUDIT_CORRUPT"),
            "{tamper}"
        );
    }
}

fn copy_files(from: &Path, to: &Path, suffixes: &[&str]) {
    for suffix in suffixes {
        let source = PathBuf::from(format!("{}{suffix}", from.display()));
        if source.exists() {
            std::fs::copy(&source, format!("{}{suffix}", to.display())).expect("copy");
        }
    }
}

#[test]
fn a_crash_image_keeps_committed_writes_and_drops_uncommitted_ones() {
    let (path, mut store) = seeded("crash");
    store
        .transaction(|s| s.put("task", &record(json!({"id": "T2"})), None, "local"))
        .expect("committed");
    assert!(
        PathBuf::from(format!("{}-wal", path.display())).exists(),
        "committed frames still in the WAL"
    );
    // An open writer with an uncommitted change when the machine dies.
    let writer = raw(&path);
    writer
        .execute_batch("BEGIN IMMEDIATE; INSERT INTO records VALUES ('GHOST','task',1,'{}');")
        .expect("uncommitted");
    let image = scratch("crash-image").join("state.db");
    copy_files(&path, &image, &["", "-wal"]);
    drop(writer);

    let recovered = Store::open(&image, false).expect("reopens");
    assert_eq!(
        recovered.get("T2", Some("task")).expect("committed")["version"],
        1
    );
    assert_eq!(
        recovered.get("GHOST", None).err().and_then(|e| e.code()),
        Some("NOT_FOUND")
    );
    let audit = recovered.audit().expect("audit");
    assert_eq!((audit.records, audit.status), (2, "PASS"));
}

#[test]
fn reopening_after_an_abandoned_transaction_sees_only_committed_state() {
    let (path, store) = seeded("abandoned");
    store.close().expect("close");
    {
        let mut abandoned = Store::open(&path, false).expect("open");
        let _ = abandoned.transaction(|s| -> Result<(), StoreError> {
            s.put("task", &record(json!({"id": "T2"})), None, "local")?;
            Err(adk_assurance::ControlError::new("CRASH", "gone").into())
        });
    }
    {
        let other = raw(&path);
        other
            .execute_batch("BEGIN IMMEDIATE; INSERT INTO records VALUES ('GHOST','task',1,'{}');")
            .expect("uncommitted");
        // Dropped without COMMIT: SQLite rolls the transaction back on close.
    }
    let mut reopened = Store::open(&path, false).expect("reopen");
    assert_eq!(counts(&reopened)[0], json!(1));
    reopened
        .transaction(|s| s.put("task", &record(json!({"id": "T2"})), None, "local"))
        .expect("writable");
    assert_eq!(reopened.audit().expect("audit").records, 2);
}
