//! What `tests/control/test_store_records.py` pins for v2, asserted on the Rust store.

use crate::common::{open_deterministic, rows, scratch};
use adk_assurance::json::{digest, encode};
use adk_assurance_store::{Record, Store, StoreError};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

fn record(value: Value) -> Record {
    value.as_object().cloned().expect("object")
}

fn refused<T: std::fmt::Debug>(result: Result<T, StoreError>, code: &str, message: &str) {
    match result {
        Err(StoreError::Control(error)) => {
            assert_eq!((error.code, error.message.as_str()), (code, message));
        }
        other => panic!("expected {code}, got {other:?}"),
    }
}

fn put(store: &mut Store, kind: &str, data: Value) -> Record {
    store
        .transaction(|s| s.put(kind, &record(data), None, "local"))
        .expect("put")
}

fn fresh(label: &str) -> (std::path::PathBuf, Store) {
    let path = scratch(label).join("state.db");
    let store = Store::open(&path, true).expect("create");
    (path, store)
}

fn names(store: &Store) -> BTreeSet<String> {
    rows(store, "SELECT name FROM sqlite_master")
        .into_iter()
        .map(|row| row["name"].as_str().expect("name").to_owned())
        .collect()
}

fn pragma(store: &Store, name: &str) -> Value {
    rows(store, &format!("PRAGMA {name}"))[0][name].clone()
}

#[test]
fn missing_database_is_not_created_without_adoption() {
    let path = scratch("missing").join("state.db");
    refused(
        Store::open(&path, false),
        "NOT_ADOPTED",
        "Run agentic adopt first",
    );
    assert!(!path.exists());
}

#[test]
fn new_database_gets_the_schema_and_connection_settings() {
    let path = scratch("new").join("nested").join("state.db");
    let store = Store::open(&path, true).expect("create");
    let expected: BTreeSet<String> = [
        "meta",
        "records",
        "records_kind",
        "revisions",
        "edges",
        "edge_source",
        "edge_target",
        "search",
        "events",
        "events_no_update",
        "events_no_delete",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert!(names(&store).is_superset(&expected), "{:?}", names(&store));
    assert_eq!(
        rows(&store, "SELECT * FROM meta ORDER BY key DESC"),
        vec![
            json!({"key": "schema_version", "value": "2"}),
            json!({"key": "knowledge_version", "value": "0"}),
        ]
    );
    assert_eq!(pragma(&store, "foreign_keys"), json!(1));
    assert_eq!(pragma(&store, "journal_mode"), json!("wal"));
    assert_eq!(
        rows(&store, "PRAGMA busy_timeout")[0]["timeout"],
        json!(5000)
    );
    assert_eq!(store.schema_version(), 2);
    assert_eq!(store.knowledge_version().expect("kv"), 0);
    assert_eq!(
        store.audit().expect("audit").to_json(),
        json!({"records": 0, "head_hash": null, "status": "UNKNOWN"})
    );
}

#[test]
fn reopening_keeps_existing_state() {
    let (path, mut store) = fresh("reopen");
    let created = put(&mut store, "task", json!({"objective": "Ship"}));
    store.close().expect("close");
    let reopened = Store::open(&path, false).expect("reopen");
    assert_eq!(
        reopened
            .get(created["id"].as_str().expect("id"), Some("task"))
            .expect("get"),
        created
    );
}

#[test]
fn unsupported_schema_versions_are_refused_and_two_point_zero_opens() {
    for change in [
        "UPDATE meta SET value='3' WHERE key='schema_version'",
        "UPDATE meta SET value='' WHERE key='schema_version'",
        "DELETE FROM meta WHERE key='schema_version'",
    ] {
        let (path, store) = fresh("version");
        store.connection().execute_batch(change).expect("change");
        store.close().expect("close");
        refused(
            Store::open(&path, false),
            "SCHEMA_VERSION",
            "Unsupported database version; restore or upgrade explicitly",
        );
    }
    let (path, store) = fresh("version-one");
    store
        .connection()
        .execute_batch("UPDATE meta SET value='1' WHERE key='schema_version'")
        .expect("downgrade");
    store.close().expect("close");
    assert_eq!(Store::open(&path, false).expect("open").schema_version(), 1);
}

#[test]
fn failed_schema_creation_leaves_no_partial_schema() {
    // A file holding a `records` table but no `meta`: the schema transaction creates
    // `meta`, then fails on `records`, and must roll the whole schema back.
    let path = scratch("schema").join("state.db");
    {
        let raw = rusqlite::Connection::open(&path).expect("raw");
        raw.execute_batch("CREATE TABLE records (x)").expect("seed");
    }
    match Store::open(&path, true) {
        Err(StoreError::Sqlite(_)) => {}
        other => panic!("expected a SQLite error, got {:?}", other.err()),
    }
    let raw = rusqlite::Connection::open(&path).expect("raw");
    let left: Vec<String> = raw
        .prepare("SELECT name FROM sqlite_master")
        .expect("query")
        .query_map([], |row| row.get(0))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("names");
    assert_eq!(left, vec!["records".to_owned()]);
    drop(raw);
    // The store closed its connection, so the file can be removed.
    std::fs::remove_file(&path).expect("remove");
}

#[cfg(unix)]
#[test]
fn symlinked_database_is_refused() {
    let folder = scratch("symlink");
    let real = folder.join("real.db");
    Store::open(&real, true)
        .expect("create")
        .close()
        .expect("close");
    let link = folder.join("state.db");
    std::os::unix::fs::symlink(&real, &link).expect("link");
    refused(
        Store::open(&link, false),
        "INVALID_PATH",
        "Database must not be a symlink",
    );
}

#[test]
fn transactions_commit_roll_back_and_do_not_nest() {
    let (path, mut store) = fresh("tx");
    store
        .transaction(|s| {
            refused(
                s.transaction(|_| Ok(())),
                "NESTED_TRANSACTION",
                "Transaction already open",
            );
            s.bump()
        })
        .expect("commit");
    let failed: Result<(), StoreError> = store.transaction(|s| {
        s.bump()?;
        Err(adk_assurance::ControlError::new("STOP", "stop").into())
    });
    assert_eq!(failed.err().and_then(|e| e.code()), Some("STOP"));
    assert!(!store.in_transaction());
    let other = rusqlite::Connection::open(&path).expect("other");
    let value: String = other
        .query_row(
            "SELECT value FROM meta WHERE key='knowledge_version'",
            [],
            |row| row.get(0),
        )
        .expect("value");
    assert_eq!(value, "1");
}

#[test]
fn writes_require_a_transaction() {
    let (_, mut store) = fresh("required");
    refused(
        store.put("task", &Record::new(), None, "local"),
        "TRANSACTION_REQUIRED",
        "Record write needs a transaction",
    );
    refused(
        store.bump(),
        "TRANSACTION_REQUIRED",
        "Knowledge write needs a transaction",
    );
    refused(
        store.event("a", "b", &Record::new()),
        "TRANSACTION_REQUIRED",
        "Audit write needs a transaction",
    );
}

#[test]
fn new_record_row_revision_and_event() {
    let (_, mut store) = fresh("record");
    let created = store
        .transaction(|s| {
            s.bump()?;
            s.put(
                "task",
                &record(json!({"objective": "Ship", "id": null, "version": 9})),
                None,
                "agent",
            )
        })
        .expect("put");
    let id = created["id"].as_str().expect("id").to_owned();
    assert!(id.starts_with("TASK-"));
    let hex = &id["TASK-".len()..];
    assert_eq!(hex.len(), 32, "uuid4().hex");
    assert!(
        hex.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(&hex[12..13], "4", "uuid4 version digit");
    assert!("89ab".contains(&hex[16..17]), "uuid4 variant digit");
    assert_eq!(
        Value::Object(created),
        json!({"objective": "Ship", "id": id, "version": 1})
    );
    let payload = encode(&json!({"objective": "Ship"}));
    assert_eq!(
        rows(&store, "SELECT * FROM records"),
        vec![json!({"id": id, "kind": "task", "version": 1, "payload": payload})]
    );
    assert_eq!(
        rows(&store, "SELECT * FROM revisions"),
        vec![json!({"id": id, "version": 1, "payload": payload, "knowledge_version": 1})]
    );
    let timeline = store.timeline(None, 100).expect("timeline");
    assert_eq!(timeline.len(), 1);
    assert_eq!(
        (
            &timeline[0]["actor"],
            &timeline[0]["action"],
            &timeline[0]["payload"]
        ),
        (
            &json!("agent"),
            &json!("task.write"),
            &json!({"id": id, "version": 1, "payload_hash": digest(&json!({"objective": "Ship"}))})
        )
    );
    assert!(rows(&store, "SELECT * FROM search").is_empty());
}

#[test]
fn kind_prefix_uses_the_first_four_letters() {
    let (_, mut store) = fresh("prefix");
    assert!(
        put(&mut store, "evidence", json!({}))["id"]
            .as_str()
            .expect("id")
            .starts_with("EVID-")
    );
    assert!(
        put(&mut store, "run", json!({}))["id"]
            .as_str()
            .expect("id")
            .starts_with("RUN-")
    );
    assert_eq!(
        put(&mut store, "task", json!({"id": "TASK-given"}))["id"],
        "TASK-given"
    );
    assert_eq!(
        store.timeline(None, 1).expect("timeline")[0]["actor"],
        "local"
    );
}

#[test]
fn updates_add_revisions_and_keep_search_current() {
    let (_, mut store) = fresh("update");
    let created = put(&mut store, "entity", json!({"name": "Orders"}));
    let id = created["id"].as_str().expect("id").to_owned();
    let mut changed = created.clone();
    changed.insert("name".into(), json!("Invoices"));
    let updated = store
        .transaction(|s| {
            s.bump()?;
            s.put("entity", &changed, Some(1), "local")
        })
        .expect("update");
    assert_eq!(
        Value::Object(updated.clone()),
        json!({"name": "Invoices", "id": id, "version": 2})
    );
    assert_eq!(store.get(&id, Some("entity")).expect("get"), updated);
    assert_eq!(
        Value::Array(
            store
                .history(&id)
                .expect("history")
                .into_iter()
                .map(Value::Object)
                .collect()
        ),
        json!([
            {"id": id, "version": 1, "knowledge_version": 0, "payload": {"name": "Orders"}},
            {"id": id, "version": 2, "knowledge_version": 1, "payload": {"name": "Invoices"}},
        ])
    );
    assert_eq!(
        rows(&store, "SELECT * FROM search"),
        vec![json!({"id": id, "content": encode(&json!({"name": "Invoices"}))})]
    );
    assert_eq!(store.entities_at(0).expect("at 0")[0]["name"], "Orders");
    assert_eq!(store.entities_at(1).expect("at 1")[0]["name"], "Invoices");
}

#[test]
fn version_kind_and_secret_refusals_write_nothing() {
    let (_, mut store) = fresh("conflict");
    let created = put(&mut store, "task", json!({"objective": "Ship"}));
    let id = created["id"].as_str().expect("id").to_owned();
    let before = (
        rows(&store, "SELECT * FROM records"),
        rows(&store, "SELECT * FROM events"),
    );
    let message = format!("Concurrent write to {id}");
    store
        .transaction(|s| {
            refused(
                s.put("task", &created, Some(2), "local"),
                "VERSION_CONFLICT",
                &message,
            );
            refused(
                s.put("entity", &created, Some(1), "local"),
                "VERSION_CONFLICT",
                &message,
            );
            refused(
                s.put("task", &created, None, "local"),
                "VERSION_CONFLICT",
                &message,
            );
            refused(
                s.put("task", &record(json!({"id": "NEW"})), Some(1), "local"),
                "VERSION_CONFLICT",
                "Expected record does not exist",
            );
            let secret = s.put("task", &record(json!({"password": "x"})), None, "local");
            assert_eq!(secret.err().and_then(|e| e.code()), Some("SECRET_REJECTED"));
            let event = s.event("a", "b", &record(json!({"secret": "x"})));
            assert_eq!(event.err().and_then(|e| e.code()), Some("SECRET_REJECTED"));
            Ok(())
        })
        .expect("transaction");
    let after = (
        rows(&store, "SELECT * FROM records"),
        rows(&store, "SELECT * FROM events"),
    );
    assert_eq!(before, after);
    refused(
        store.get(&id, Some("entity")),
        "NOT_FOUND",
        &format!("Record not found: {id}"),
    );
    refused(store.history("nope"), "NOT_FOUND", "Record not found: nope");
}

#[test]
fn timeline_filters_and_limits() {
    let (_, mut store) = fresh("timeline");
    put(&mut store, "task", json!({"id": "T1"}));
    store
        .transaction(|s| s.event("T1", "lease.join", &Record::new()))
        .expect("event");
    put(&mut store, "task", json!({"id": "T2"}));
    let seqs =
        |items: Vec<Record>| -> Vec<Value> { items.iter().map(|r| r["seq"].clone()).collect() };
    assert_eq!(
        seqs(store.timeline(None, 100).expect("all")),
        vec![json!(3), json!(2), json!(1)]
    );
    assert_eq!(
        seqs(store.timeline(Some("T1"), 100).expect("T1")),
        vec![json!(2), json!(1)]
    );
    assert_eq!(
        seqs(store.timeline(Some("T2"), 1).expect("limited")),
        vec![json!(3)]
    );
    assert_eq!(
        seqs(store.timeline(Some("T1"), 1).expect("filter after limit")),
        Vec::<Value>::new()
    );
    for limit in [0, 1001] {
        refused(
            store.timeline(None, limit),
            "INVALID_LIMIT",
            "Limit must be 1..1000",
        );
    }
    assert_eq!(store.audit().expect("audit").records, 3);
}

#[test]
fn backup_copies_and_refuses_to_overwrite() {
    let (path, mut store) = fresh("backup");
    put(&mut store, "task", json!({"id": "T1"}));
    let target = path.with_file_name("backup.db");
    store.backup(&target).expect("backup");
    refused(
        store.backup(&target),
        "ALREADY_EXISTS",
        "Backup destination already exists",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&target)
            .expect("meta")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let copy = Store::open(&target, false).expect("open copy");
    assert_eq!(copy.get("T1", Some("task")).expect("get")["version"], 1);
    assert_eq!(copy.audit().expect("audit"), store.audit().expect("audit"));
}

#[test]
fn list_orders_by_id_and_filters_by_kind() {
    let (_, mut store) = fresh("list");
    for id in ["b", "a", "c"] {
        put(&mut store, "task", json!({"id": id}));
    }
    put(&mut store, "entity", json!({"id": "d"}));
    let ids: Vec<Value> = store
        .list("task")
        .expect("list")
        .iter()
        .map(|r| r["id"].clone())
        .collect();
    assert_eq!(ids, vec![json!("a"), json!("b"), json!("c")]);
    assert!(store.list("claim").expect("empty").is_empty());
}

#[test]
fn deterministic_inputs_give_identical_databases() {
    let one = scratch("same").join("a.db");
    let two = scratch("same").join("b.db");
    for path in [&one, &two] {
        let mut store = open_deterministic(path, 1.5, 0.25);
        put(&mut store, "task", json!({"objective": "Ship"}));
        store.close().expect("close");
    }
    let dump = |path: &Path| {
        let store = Store::open(path, false).expect("open");
        rows(&store, "SELECT * FROM events")
    };
    assert_eq!(dump(&one), dump(&two));
    assert_eq!(dump(&one)[0]["timestamp"], json!(1.5));
}

#[test]
fn identifiers_time_and_messages_come_from_the_system() {
    let (path, mut store) = fresh("system");
    let mut variants = BTreeSet::new();
    for _ in 0..200 {
        let id = store.uid("T").expect("an identifier");
        let hex = id.strip_prefix("T-").expect("the prefix").as_bytes();
        assert_eq!((hex.len(), hex[12]), (32, b'4'), "{id}");
        assert!(b"89ab".contains(&hex[16]), "{id}");
        variants.insert((hex[16], hex[17]));
    }
    assert!(variants.len() > 20, "{variants:?}");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("after 1970")
        .as_secs_f64();
    assert!((store.now() - now).abs() < 60.0);
    let shown = format!("{store:?}");
    let name = path.file_name().expect("a name").to_string_lossy();
    assert!(shown.contains(&*name) && shown.contains("schema_version"));
    let refusal = store.get("missing", Some("task")).expect_err("nothing");
    let code = refusal.code().expect("a refusal");
    assert!(refusal.to_string().starts_with(&format!("{code}: ")));
}
