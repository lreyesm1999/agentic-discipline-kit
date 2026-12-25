//! Seeded scripts of store calls run by the Rust store and by the real v2 `Store`.
//!
//! 1. Same script, fresh databases: every result and the whole snapshot (reads plus raw
//!    tables, event hashes included) must be equal byte for byte.
//! 2. Each runtime reads the database the other wrote: same snapshot, audit PASS.
//! 3. Each runtime extends the database the other wrote, against a copy extended by
//!    itself: same results and snapshot, so the hash chain continues across runtimes.
//!
//! `ADK_STORE_SEED` (default 210) and `ADK_STORE_CASES` (default 40) size the run.

use crate::common::{open_deterministic, oracle, oracle_path, run_step, setting, shared, snapshot};
use adk_assurance::json::encode;
use adk_assurance_store::Store;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// SplitMix64: small, seeded and identical on every platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next() % bound
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }
}

const KINDS: [&str; 5] = ["entity", "task", "claim", "evidence", "run"];
const IDS: [&str; 6] = [
    "E1",
    "E2",
    "TASK-1",
    "Ω-ß",
    "x y",
    "ENTI-00000000000000000000000000000000",
];
const KEYS: [&str; 10] = [
    "name",
    "objective",
    "state",
    "nested",
    "n",
    "f",
    "flag",
    "list",
    "note",
    "Ünï",
];
const PIECES: [&str; 14] = [
    "a",
    "Orders",
    " ",
    "é",
    "\u{1F600}",
    "\u{7f}",
    "\u{1c}",
    "\"",
    "\\",
    "\n",
    "E1",
    "TASK",
    "x y",
    "password",
];

fn text(rng: &mut Rng) -> String {
    (0..rng.below(5)).map(|_| *rng.pick(&PIECES)).collect()
}

fn float(rng: &mut Rng) -> f64 {
    let nice = [
        0.1,
        1.5,
        -0.0,
        1e16,
        1e-5,
        0.0001,
        123456789.125,
        1e300,
        5e-324,
    ];
    if rng.chance(50) {
        return *rng.pick(&nice);
    }
    if rng.chance(50) {
        // A clock, often halfway between two texts.
        return 1.7e9 + rng.below(1 << 27) as f64 + rng.below(1 << 10) as f64 / 1024.0;
    }
    loop {
        let value = f64::from_bits(rng.next());
        if value.is_finite() {
            return value;
        }
    }
}

fn value(rng: &mut Rng, depth: u32) -> Value {
    match rng.below(if depth >= 2 { 6 } else { 8 }) {
        0 => Value::Null,
        1 => Value::Bool(rng.chance(50)),
        2 => json!(*rng.pick(&[0i64, 1, -7, i64::MAX, i64::MIN, 4096])),
        3 => json!(rng.next()),
        4 => json!(float(rng)),
        5 => Value::from(text(rng)),
        6 => Value::Array((0..rng.below(3)).map(|_| value(rng, depth + 1)).collect()),
        _ => Value::Object(data(rng, depth + 1)),
    }
}

fn data(rng: &mut Rng, depth: u32) -> Map<String, Value> {
    let mut map = Map::new();
    for _ in 0..rng.below(4) {
        map.insert(rng.pick(&KEYS).to_string(), value(rng, depth));
    }
    if rng.chance(5) {
        map.insert("password".into(), Value::from("hunter2"));
    }
    if rng.chance(5) {
        map.insert("note".into(), Value::from("api_key=abcdefgh12345678"));
    }
    map
}

fn put(rng: &mut Rng) -> Value {
    let mut record = data(rng, 0);
    match rng.below(6) {
        0 => {}
        1 => {
            let falsy = [json!(null), json!(""), json!(0), json!(false)];
            record.insert("id".into(), rng.pick(&falsy).clone());
        }
        _ => {
            record.insert("id".into(), Value::from(*rng.pick(&IDS)));
        }
    }
    if rng.chance(20) {
        record.insert("version".into(), json!(rng.below(4)));
    }
    let expected = if rng.chance(40) {
        Value::Null
    } else {
        json!(rng.below(4))
    };
    json!({
        "do": "put",
        "kind": *rng.pick(&KINDS),
        "data": record,
        "expected": expected,
        "actor": *rng.pick(&["local", "agent", "E1"]),
    })
}

fn write(rng: &mut Rng, depth: u32) -> Value {
    match rng.below(if depth > 0 { 9 } else { 10 }) {
        0..=4 => put(rng),
        5 => json!({
            "do": "event",
            "actor": *rng.pick(&["local", "agent", "E1"]),
            "action": *rng.pick(&["task.claim", "lease.heartbeat", "x"]),
            "data": data(rng, 0),
        }),
        6 | 7 => json!({"do": "bump"}),
        8 => read(rng),
        _ => transaction(rng, depth + 1),
    }
}

fn read(rng: &mut Rng) -> Value {
    let id = *rng.pick(&IDS);
    match rng.below(7) {
        0 => {
            let kind = if rng.chance(50) {
                Value::Null
            } else {
                Value::from(*rng.pick(&KINDS))
            };
            json!({"do": "get", "id": id, "kind": kind})
        }
        1 => json!({"do": "list", "kind": *rng.pick(&KINDS)}),
        2 => json!({"do": "history", "id": id}),
        3 => json!({"do": "entities_at", "version": rng.below(4)}),
        4 => {
            let filter = if rng.chance(50) {
                Value::Null
            } else {
                Value::from(*rng.pick(&["E1", "agent", "", "TASK"]))
            };
            let limit = *rng.pick(&[0i64, 1, 3, 1000, 1001]);
            json!({"do": "timeline", "id": filter, "limit": limit})
        }
        5 => json!({"do": "audit"}),
        _ => json!({"do": "knowledge_version"}),
    }
}

fn transaction(rng: &mut Rng, depth: u32) -> Value {
    let steps: Vec<Value> = (0..1 + rng.below(4)).map(|_| write(rng, depth)).collect();
    json!({"do": "tx", "fail": rng.chance(25), "steps": steps})
}

fn script(rng: &mut Rng) -> Vec<Value> {
    (0..1 + rng.below(8))
        .map(|_| match rng.below(10) {
            0..=5 => transaction(rng, 0),
            6 | 7 => read(rng),
            _ => write(rng, 0),
        })
        .collect()
}

struct Case {
    start: f64,
    step: f64,
    script: Vec<Value>,
    extension: Vec<Value>,
}

fn cases() -> Vec<Case> {
    let seed = setting("ADK_STORE_SEED", 210);
    let mut rng = Rng(seed);
    (0..setting("ADK_STORE_CASES", 40))
        .map(|index| Case {
            start: 1_700_000_000.0 + index as f64 * 1000.123,
            step: *rng.pick(&[0.001, 0.25, 1.0, 1e-7]),
            script: script(&mut rng),
            extension: script(&mut rng),
        })
        .collect()
}

fn store_request(path: &Path, start: f64, step: f64, script: &[Value]) -> Value {
    json!({
        "op": "store",
        "path": oracle_path(path),
        "clock": {"start": start, "step": step},
        "script": script,
    })
}

/// Runs `script` in Rust on `path` and answers what the oracle's `store` op answers.
fn run_rust(path: &Path, start: f64, step: f64, script: &[Value]) -> Value {
    let mut store = open_deterministic(path, start, step);
    let results: Vec<Value> = script.iter().map(|s| run_step(&mut store, s)).collect();
    let answer = json!({"results": results, "snapshot": snapshot(&store)});
    store.close().expect("close");
    answer
}

fn read_rust(path: &Path) -> Value {
    let store = Store::open(path, false).expect("opens");
    let answer = json!({"snapshot": snapshot(&store)});
    store.close().expect("close");
    answer
}

/// Copies a closed database (and any leftover WAL) to `target`.
fn copy_database(source: &Path, target: &Path) {
    std::fs::copy(source, target).expect("copy database");
    for suffix in ["-wal", "-shm"] {
        let side = PathBuf::from(format!("{}{suffix}", source.display()));
        if side.exists() {
            std::fs::copy(&side, format!("{}{suffix}", target.display())).expect("copy side file");
        }
    }
}

fn compare(label: &str, index: usize, rust: &Value, python: &Value, script: &[Value]) -> bool {
    let same = encode(rust) == encode(python);
    if !same {
        eprintln!(
            "{label} case {index} differs\nscript: {}\nrust:   {}\npython: {}",
            encode(&Value::Array(script.to_vec())),
            encode(rust),
            encode(python)
        );
    }
    same
}

/// Every `error` code in a run's results, nested transactions included.
fn codes(value: &Value, found: &mut std::collections::BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(code)) = map.get("error") {
                found.insert(code.clone());
            }
            if map.contains_key("ok") || map.contains_key("error") {
                for child in map.values() {
                    codes(child, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| codes(item, found)),
        _ => {}
    }
}

fn audit_passes(answer: &Value) -> bool {
    let audit = &answer["snapshot"]["audit"];
    audit["ok"]["status"] == "PASS" || audit["ok"]["status"] == "UNKNOWN"
}

#[test]
fn rust_and_v2_write_read_and_extend_each_others_databases() {
    let folder = shared("cross");
    let cases = cases();
    let rust_paths: Vec<PathBuf> = (0..cases.len())
        .map(|i| folder.join(format!("rust-{i}.db")))
        .collect();
    let python_paths: Vec<PathBuf> = (0..cases.len())
        .map(|i| folder.join(format!("python-{i}.db")))
        .collect();

    // 1. Same script on fresh databases.
    let rust_runs: Vec<Value> = cases
        .iter()
        .zip(&rust_paths)
        .map(|(case, path)| run_rust(path, case.start, case.step, &case.script))
        .collect();
    let requests: Vec<Value> = cases
        .iter()
        .zip(&python_paths)
        .map(|(case, path)| store_request(path, case.start, case.step, &case.script))
        .collect();
    let python_runs = oracle(&requests);
    let mut mismatches = 0;
    for (index, case) in cases.iter().enumerate() {
        if !compare(
            "fresh",
            index,
            &rust_runs[index],
            &python_runs[index],
            &case.script,
        ) {
            mismatches += 1;
        }
        assert!(audit_passes(&rust_runs[index]), "case {index}: own audit");
    }

    // 2. Each reads the other's database.
    let requests: Vec<Value> = rust_paths
        .iter()
        .map(|path| json!({"op": "store_read", "path": oracle_path(path)}))
        .collect();
    let python_reads = oracle(&requests);
    for (index, case) in cases.iter().enumerate() {
        let rust_snapshot = json!({"snapshot": rust_runs[index]["snapshot"].clone()});
        if !compare(
            "v2 reads Rust",
            index,
            &rust_snapshot,
            &python_reads[index],
            &case.script,
        ) {
            mismatches += 1;
        }
        let python_snapshot = json!({"snapshot": python_runs[index]["snapshot"].clone()});
        let rust_read = read_rust(&python_paths[index]);
        if !compare(
            "Rust reads v2",
            index,
            &rust_read,
            &python_snapshot,
            &case.script,
        ) {
            mismatches += 1;
        }
    }

    // 3. Each extends the other's database; the twin copy is extended by the writer's
    //    own runtime. The clock restarts later so the chain keeps increasing.
    let mut requests = Vec::new();
    let mut rust_extensions = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let start = case.start + 500.0;
        let rust_twin = folder.join(format!("rust-{index}-twin.db"));
        copy_database(&rust_paths[index], &rust_twin);
        rust_extensions.push(run_rust(&rust_twin, start, case.step, &case.extension));
        requests.push(store_request(
            &rust_paths[index],
            start,
            case.step,
            &case.extension,
        ));

        let python_twin = folder.join(format!("python-{index}-twin.db"));
        copy_database(&python_paths[index], &python_twin);
        requests.push(store_request(
            &python_twin,
            start,
            case.step,
            &case.extension,
        ));
        rust_extensions.push(run_rust(
            &python_paths[index],
            start,
            case.step,
            &case.extension,
        ));
    }
    let python_extensions = oracle(&requests);
    for (index, case) in cases.iter().enumerate() {
        // v2 extends the Rust database / Rust extends a copy of it.
        if !compare(
            "v2 extends Rust",
            index,
            &rust_extensions[2 * index],
            &python_extensions[2 * index],
            &case.extension,
        ) {
            mismatches += 1;
        }
        // Rust extends the v2 database / v2 extends a copy of it.
        if !compare(
            "Rust extends v2",
            index,
            &rust_extensions[2 * index + 1],
            &python_extensions[2 * index + 1],
            &case.extension,
        ) {
            mismatches += 1;
        }
        assert!(audit_passes(&python_extensions[2 * index]), "case {index}");
        assert!(
            audit_passes(&rust_extensions[2 * index + 1]),
            "case {index}"
        );
    }
    assert_eq!(mismatches, 0, "{mismatches} mismatches; see stderr");

    // The generated scripts reach every refusal the store has, not only the happy path.
    let mut found = std::collections::BTreeSet::new();
    for run in rust_runs.iter().chain(&rust_extensions) {
        codes(&run["results"], &mut found);
    }
    if cases.len() >= 40 {
        for code in [
            "INVALID_LIMIT",
            "NESTED_TRANSACTION",
            "NOT_FOUND",
            "ROLLED_BACK",
            "SECRET_REJECTED",
            "TRANSACTION_REQUIRED",
            "VERSION_CONFLICT",
        ] {
            assert!(found.contains(code), "no case reached {code}: {found:?}");
        }
    }
    std::fs::remove_dir_all(&folder).ok();
}

#[test]
fn v2_refuses_and_accepts_what_rust_refuses_and_accepts_on_open() {
    let folder = shared("open");
    let missing = folder.join("missing.db");
    let answers = oracle(&[json!({"op": "store_read", "path": oracle_path(&missing)})]);
    assert_eq!(answers[0], json!({"error": "NOT_ADOPTED"}));
    assert_eq!(
        Store::open(&missing, false).err().and_then(|e| e.code()),
        Some("NOT_ADOPTED")
    );
    assert!(
        !missing.exists(),
        "neither runtime creates an unadopted database"
    );

    let old = folder.join("future.db");
    Store::open(&old, true)
        .expect("create")
        .close()
        .expect("close");
    {
        let raw = rusqlite::Connection::open(&old).expect("raw");
        raw.execute_batch("UPDATE meta SET value='3' WHERE key='schema_version'")
            .expect("set");
    }
    let answers = oracle(&[json!({"op": "store_read", "path": oracle_path(&old)})]);
    assert_eq!(answers[0], json!({"error": "SCHEMA_VERSION"}));
    assert_eq!(
        Store::open(&old, false).err().and_then(|e| e.code()),
        Some("SCHEMA_VERSION")
    );
    std::fs::remove_dir_all(&folder).ok();
}
