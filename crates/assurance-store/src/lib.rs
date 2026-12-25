//! The v2 control-plane store (`src/agentic_discipline/control/store.py`) over `rusqlite`.
//!
//! Same file, same schema, same pragmas, same JSON bytes and the same audit hash chain as
//! v2, so a database written here is read and audited by v2 and the other way round
//! (`tests/cross_runtime.rs` checks both directions against the real v2 `Store`). Error
//! codes and the order of the checks follow `store.py` line by line.
//!
//! The two inputs v2 takes from the world are injectable: the clock (`time.time()` in
//! `Store.event`) and the identifier generator (`contracts.uid`). By default they are the
//! system clock and SQLite's own random source shaped like `uuid.uuid4().hex`.

use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::json::{digest, encode};
use adk_assurance::secrets::safe_data;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Number, Value};
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// `store.SUPPORTED_VERSIONS`: schema 1 is 2.0, schema 2 adds the assurance engine.
pub const SUPPORTED_VERSIONS: [&str; 2] = ["1", "2"];
/// `store.CURRENT_VERSION`.
pub const CURRENT_VERSION: &str = "2";
/// `store.SCHEMA`, statement for statement.
pub const SCHEMA: [&str; 12] = [
    "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
    "INSERT INTO meta VALUES ('schema_version','2'),('knowledge_version','0')",
    "CREATE TABLE records (id TEXT PRIMARY KEY, kind TEXT NOT NULL, version INTEGER NOT NULL, payload TEXT NOT NULL)",
    "CREATE INDEX records_kind ON records(kind)",
    "CREATE TABLE revisions (id TEXT NOT NULL, version INTEGER NOT NULL, payload TEXT NOT NULL, knowledge_version INTEGER NOT NULL, PRIMARY KEY(id,version))",
    "CREATE TABLE edges (id TEXT PRIMARY KEY, source TEXT NOT NULL REFERENCES records(id), target TEXT NOT NULL REFERENCES records(id), relation TEXT NOT NULL, UNIQUE(source,target,relation))",
    "CREATE INDEX edge_source ON edges(source,relation)",
    "CREATE INDEX edge_target ON edges(target,relation)",
    "CREATE VIRTUAL TABLE search USING fts5(id UNINDEXED, content)",
    "CREATE TABLE events (seq INTEGER PRIMARY KEY, timestamp REAL NOT NULL, actor TEXT NOT NULL, action TEXT NOT NULL, payload TEXT NOT NULL, previous_hash TEXT, hash TEXT NOT NULL)",
    "CREATE TRIGGER events_no_update BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT,'append-only audit'); END",
    "CREATE TRIGGER events_no_delete BEFORE DELETE ON events BEGIN SELECT RAISE(ABORT,'append-only audit'); END",
];

/// Why a store call failed: a v2 refusal, or a failure v2 would raise as an exception.
#[derive(Debug)]
pub enum StoreError {
    /// A `ControlError` with the v2 code.
    Control(ControlError),
    /// `sqlite3.Error` in v2 (busy, I/O, constraint, malformed SQL).
    Sqlite(rusqlite::Error),
    /// A stored payload that is not JSON (`json.JSONDecodeError` in v2).
    Json(serde_json::Error),
    /// A file-system failure outside SQLite (backup permissions, parent folders).
    Io(std::io::Error),
}

impl StoreError {
    /// The v2 refusal code, when this is a refusal.
    pub fn code(&self) -> Option<&'static str> {
        match self {
            StoreError::Control(error) => Some(error.code),
            _ => None,
        }
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Control(error) => error.fmt(formatter),
            StoreError::Sqlite(error) => write!(formatter, "sqlite: {error}"),
            StoreError::Json(error) => write!(formatter, "stored JSON: {error}"),
            StoreError::Io(error) => write!(formatter, "io: {error}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<ControlError> for StoreError {
    fn from(error: ControlError) -> Self {
        StoreError::Control(error)
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(error: rusqlite::Error) -> Self {
        StoreError::Sqlite(error)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        StoreError::Json(error)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        StoreError::Io(error)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// A JSON object, the shape of every v2 record.
pub type Record = Map<String, Value>;

/// `time.time()`.
pub type Clock = Box<dyn FnMut() -> f64 + Send>;
/// `contracts.uid(prefix)`.
pub type Ids = Box<dyn FnMut(&str) -> String + Send>;

/// `Store.audit()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audit {
    pub records: u64,
    pub head_hash: Option<String>,
    /// `PASS`, or `UNKNOWN` when there are no events.
    pub status: &'static str,
}

impl Audit {
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        map.insert("records".into(), Value::from(self.records));
        map.insert(
            "head_hash".into(),
            self.head_hash.clone().map_or(Value::Null, Value::String),
        );
        map.insert("status".into(), Value::from(self.status));
        Value::Object(map)
    }
}

pub struct Store {
    connection: Connection,
    path: PathBuf,
    schema_version: i64,
    clock: Option<Clock>,
    ids: Option<Ids>,
}

impl fmt::Debug for Store {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Store")
            .field("path", &self.path)
            .field("schema_version", &self.schema_version)
            .finish_non_exhaustive()
    }
}

fn system_clock() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64())
}

/// Python's `str.upper()` then `[:4]`.
fn kind_prefix(kind: &str) -> String {
    kind.to_uppercase().chars().take(4).collect()
}

/// Python truthiness of `data.get("id")`.
fn falsy(value: Option<&Value>) -> bool {
    value.is_none_or(|value| !adk_assurance::json::truthy(value))
}

/// A column as Python's `sqlite3` returns it, as JSON.
fn column(value: ValueRef<'_>) -> Result<Value> {
    Ok(match value {
        ValueRef::Null => Value::Null,
        ValueRef::Integer(number) => Value::from(number),
        ValueRef::Real(number) => Number::from_f64(number).map_or(Value::Null, Value::Number),
        ValueRef::Text(bytes) => Value::String(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Blob(bytes) => Value::Array(bytes.iter().map(|b| Value::from(*b)).collect()),
    })
}

fn text(row: &rusqlite::Row<'_>, name: &str) -> Result<String> {
    Ok(row.get::<_, String>(name)?)
}

fn object(text: &str) -> Result<Record> {
    match serde_json::from_str::<Value>(text)? {
        Value::Object(map) => Ok(map),
        // `{**json.loads(...)}` of a non-object raises TypeError in v2.
        other => Err(StoreError::Json(serde_json::Error::io(
            std::io::Error::other(format!("stored payload is not an object: {other}")),
        ))),
    }
}

/// `{**payload, "id": id, "version": version}`.
fn with_identity(mut payload: Record, id: &str, version: i64) -> Record {
    payload.insert("id".into(), Value::from(id));
    payload.insert("version".into(), Value::from(version));
    payload
}

impl Store {
    /// `Store(path, create=create)` with the system clock and random identifiers.
    pub fn open(path: impl AsRef<Path>, create: bool) -> Result<Self> {
        Self::open_with(path, create, None, None)
    }

    /// `Store(path, create=create)` with an injected clock and identifier generator.
    pub fn open_with(
        path: impl AsRef<Path>,
        create: bool,
        clock: Option<Clock>,
        ids: Option<Ids>,
    ) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        require(
            create || path.is_file(),
            "NOT_ADOPTED",
            "Run agentic adopt first",
        )?;
        let symlink = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
        require(!symlink, "INVALID_PATH", "Database must not be a symlink")?;
        if create && let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let connection = Connection::open(&path)?;
        // `sqlite3.connect(path, timeout=5)` before the explicit pragma.
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        connection.execute_batch("PRAGMA foreign_keys=ON")?;
        connection.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()))?;
        connection.execute_batch("PRAGMA busy_timeout=5000")?;
        let mut store = Store {
            connection,
            path,
            schema_version: 0,
            clock,
            ids,
        };
        let adopted = store
            .connection
            .query_row(
                "SELECT name FROM sqlite_master WHERE name='meta'",
                [],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !adopted {
            // On failure the transaction rolls back and the connection closes (drop).
            store.transaction(|store| {
                for statement in SCHEMA {
                    store.connection.execute_batch(statement)?;
                }
                Ok(())
            })?;
        }
        let version: Option<String> = store
            .connection
            .query_row(
                "SELECT value FROM meta WHERE key='schema_version'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let supported = version
            .as_deref()
            .filter(|v| SUPPORTED_VERSIONS.contains(v))
            .ok_or_else(|| {
                ControlError::new(
                    "SCHEMA_VERSION",
                    "Unsupported database version; restore or upgrade explicitly",
                )
            })?;
        store.schema_version = supported.parse().unwrap_or(0);
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn schema_version(&self) -> i64 {
        self.schema_version
    }

    /// Turns the assurance schema on or off (`migration._set_version`).
    pub fn set_schema_version(&mut self, version: i64) -> Result<()> {
        self.connection.execute(
            "UPDATE meta SET value=? WHERE key='schema_version'",
            [version.to_string()],
        )?;
        self.schema_version = version;
        Ok(())
    }

    /// The underlying connection, for read-only inspection.
    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// `self.db.in_transaction`.
    pub fn in_transaction(&self) -> bool {
        !self.connection.is_autocommit()
    }

    /// `Store.close()`.
    pub fn close(self) -> Result<()> {
        self.connection.close().map_err(|(_, error)| error.into())
    }

    /// `with store.transaction():` — `BEGIN IMMEDIATE`, then `COMMIT`, or `ROLLBACK` when
    /// `work` fails or panics (the panic then continues).
    pub fn transaction<T>(&mut self, work: impl FnOnce(&mut Store) -> Result<T>) -> Result<T> {
        require(
            !self.in_transaction(),
            "NESTED_TRANSACTION",
            "Transaction already open",
        )?;
        let outcome = catch_unwind(AssertUnwindSafe(|| -> Result<T> {
            self.connection.execute_batch("BEGIN IMMEDIATE")?;
            let value = work(self)?;
            self.connection.execute_batch("COMMIT")?;
            Ok(value)
        }));
        let failed = !matches!(outcome, Ok(Ok(_)));
        if failed && self.in_transaction() {
            // v2 lets a failing ROLLBACK replace the original error; here the original
            // error wins and a failed rollback leaves the connection to SQLite's cleanup.
            let _ = self.connection.execute_batch("ROLLBACK");
        }
        match outcome {
            Ok(result) => result,
            Err(panic) => resume_unwind(panic),
        }
    }

    /// `Store.knowledge_version`.
    pub fn knowledge_version(&self) -> Result<i64> {
        let value: String = self.connection.query_row(
            "SELECT value FROM meta WHERE key='knowledge_version'",
            [],
            |row| row.get(0),
        )?;
        value.trim().parse::<i64>().map_err(|_| {
            StoreError::Json(serde_json::Error::io(std::io::Error::other(format!(
                "knowledge_version is not an integer: {value}"
            ))))
        })
    }

    /// `Store.bump()`.
    pub fn bump(&mut self) -> Result<i64> {
        require(
            self.in_transaction(),
            "TRANSACTION_REQUIRED",
            "Knowledge write needs a transaction",
        )?;
        let value = self.knowledge_version()? + 1;
        self.connection.execute(
            "UPDATE meta SET value=? WHERE key='knowledge_version'",
            params![value.to_string()],
        )?;
        Ok(value)
    }

    /// `Store.get(identifier, kind)`.
    pub fn get(&self, identifier: &str, kind: Option<&str>) -> Result<Record> {
        let row = self
            .connection
            .query_row(
                "SELECT id,kind,version,payload FROM records WHERE id=?",
                params![identifier],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )
            .optional()?;
        let found = row.filter(|(_, stored, _, _)| kind.is_none_or(|k| k == stored));
        let (id, _, version, payload) = found.ok_or_else(|| {
            ControlError::new("NOT_FOUND", format!("Record not found: {identifier}"))
        })?;
        Ok(with_identity(object(&payload)?, &id, version))
    }

    /// `Store.list(kind)`, ordered by id.
    pub fn list(&self, kind: &str) -> Result<Vec<Record>> {
        let mut statement = self
            .connection
            .prepare("SELECT id,version,payload FROM records WHERE kind=? ORDER BY id")?;
        let mut rows = statement.query(params![kind])?;
        let mut records = Vec::new();
        while let Some(row) = rows.next()? {
            let id = text(row, "id")?;
            records.push(with_identity(
                object(&text(row, "payload")?)?,
                &id,
                row.get("version")?,
            ));
        }
        Ok(records)
    }

    /// `time.time()`, from the injected clock when there is one.
    pub fn now(&mut self) -> f64 {
        match self.clock.as_mut() {
            Some(clock) => clock(),
            None => system_clock(),
        }
    }

    /// `contracts.uid(prefix)`, from the injected generator when there is one.
    pub fn uid(&mut self, prefix: &str) -> Result<String> {
        if let Some(ids) = self.ids.as_mut() {
            return Ok(ids(prefix));
        }
        // `uuid.uuid4().hex`: 122 random bits with the version and variant bits set.
        let mut bytes: Vec<u8> = self
            .connection
            .query_row("SELECT randomblob(16)", [], |row| row.get(0))?;
        bytes[6] = (bytes[6] & 0x0f) | 0x40;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("{prefix}-{hex}"))
    }

    /// `Store.put(kind, data, expected=expected, actor=actor)`.
    ///
    /// A truthy `id` must be a string here; v2 would also bind a number (see the design
    /// note's known differences).
    pub fn put(
        &mut self,
        kind: &str,
        data: &Record,
        expected: Option<i64>,
        actor: &str,
    ) -> Result<Record> {
        require(
            self.in_transaction(),
            "TRANSACTION_REQUIRED",
            "Record write needs a transaction",
        )?;
        safe_data(&Value::Object(data.clone()))?;
        let identifier = if falsy(data.get("id")) {
            self.uid(&kind_prefix(kind))?
        } else {
            match data.get("id") {
                Some(Value::String(id)) => id.clone(),
                _ => {
                    return Err(
                        ControlError::new("INVALID_ID", "Record id must be a string").into(),
                    );
                }
            }
        };
        let current: Option<(i64, String)> = self
            .connection
            .query_row(
                "SELECT version,kind FROM records WHERE id=?",
                params![identifier],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match &current {
            Some((version, stored)) => require(
                stored == kind && Some(*version) == expected,
                "VERSION_CONFLICT",
                &format!("Concurrent write to {identifier}"),
            )?,
            None => require(
                expected.is_none(),
                "VERSION_CONFLICT",
                "Expected record does not exist",
            )?,
        }
        let version = current.map_or(0, |(version, _)| version) + 1;
        let payload: Record = data
            .iter()
            .filter(|(key, _)| key.as_str() != "id" && key.as_str() != "version")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        let payload_value = Value::Object(payload.clone());
        let raw = encode(&payload_value);
        self.connection.execute(
            "INSERT INTO records VALUES (?,?,?,?) ON CONFLICT(id) DO UPDATE SET version=excluded.version,payload=excluded.payload",
            params![identifier, kind, version, raw],
        )?;
        let knowledge = self.knowledge_version()?;
        self.connection.execute(
            "INSERT INTO revisions VALUES (?,?,?,?)",
            params![identifier, version, raw, knowledge],
        )?;
        if kind == "entity" {
            self.connection
                .execute("DELETE FROM search WHERE id=?", params![identifier])?;
            self.connection
                .execute("INSERT INTO search VALUES (?,?)", params![identifier, raw])?;
        }
        let mut event = Map::new();
        event.insert("id".into(), Value::from(identifier.as_str()));
        event.insert("version".into(), Value::from(version));
        event.insert("payload_hash".into(), Value::from(digest(&payload_value)));
        self.event(actor, &format!("{kind}.write"), &event)?;
        Ok(with_identity(payload, &identifier, version))
    }

    /// `Store.event(actor, action, data)`: appends one link of the hash chain.
    pub fn event(&mut self, actor: &str, action: &str, data: &Record) -> Result<()> {
        require(
            self.in_transaction(),
            "TRANSACTION_REQUIRED",
            "Audit write needs a transaction",
        )?;
        let payload = Value::Object(data.clone());
        safe_data(&payload)?;
        let last: Option<(i64, String)> = self
            .connection
            .query_row(
                "SELECT seq,hash FROM events ORDER BY seq DESC LIMIT 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let seq = last.as_ref().map_or(1, |(seq, _)| seq + 1);
        let previous = last.map(|(_, hash)| hash);
        let timestamp = self.now();
        let stamp = Number::from_f64(timestamp).ok_or_else(|| {
            ControlError::new("INVALID_CLOCK", "The clock returned a non-finite time")
        })?;
        let mut record = Map::new();
        record.insert("seq".into(), Value::from(seq));
        record.insert("timestamp".into(), Value::Number(stamp));
        record.insert("actor".into(), Value::from(actor));
        record.insert("action".into(), Value::from(action));
        record.insert("payload".into(), payload.clone());
        record.insert(
            "previous_hash".into(),
            previous.clone().map_or(Value::Null, Value::String),
        );
        self.connection.execute(
            "INSERT INTO events VALUES (?,?,?,?,?,?,?)",
            params![
                seq,
                timestamp,
                actor,
                action,
                encode(&payload),
                previous,
                digest(&Value::Object(record))
            ],
        )?;
        Ok(())
    }

    fn event_rows(&self, sql: &str, parameters: &[&dyn rusqlite::ToSql]) -> Result<Vec<Record>> {
        let mut statement = self.connection.prepare(sql)?;
        let names: Vec<String> = statement
            .column_names()
            .map(|name| name.to_string())
            .collect();
        let mut rows = statement.query(parameters)?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let mut record = Map::new();
            for (index, name) in names.iter().enumerate() {
                record.insert(name.clone(), column(row.get_ref(index)?)?);
            }
            out.push(record);
        }
        Ok(out)
    }

    /// `Store.audit()`: replays the whole hash chain.
    pub fn audit(&self) -> Result<Audit> {
        let mut previous: Option<String> = None;
        let mut count: u64 = 0;
        for mut record in self.event_rows("SELECT * FROM events ORDER BY seq", &[])? {
            count += 1;
            let claimed = record.shift_remove("hash").unwrap_or(Value::Null);
            let payload = match record.get("payload") {
                Some(Value::String(raw)) => serde_json::from_str::<Value>(raw)?,
                _ => Value::Null,
            };
            record.insert("payload".into(), payload);
            let seq_matches = record.get("seq").and_then(Value::as_u64) == Some(count);
            let previous_matches = match (&previous, record.get("previous_hash")) {
                (None, Some(Value::Null)) => true,
                (Some(hash), Some(Value::String(stored))) => hash == stored,
                _ => false,
            };
            let hash_matches = claimed.as_str() == Some(digest(&Value::Object(record)).as_str());
            require(
                seq_matches && previous_matches && hash_matches,
                "AUDIT_CORRUPT",
                "Audit chain does not match",
            )?;
            previous = claimed.as_str().map(str::to_owned);
        }
        Ok(Audit {
            records: count,
            head_hash: previous,
            status: if count > 0 { "PASS" } else { "UNKNOWN" },
        })
    }

    /// `Store.history(identifier)`: every revision, oldest first.
    pub fn history(&self, identifier: &str) -> Result<Vec<Record>> {
        self.get(identifier, None)?;
        let mut statement = self.connection.prepare(
            "SELECT version,knowledge_version,payload FROM revisions WHERE id=? ORDER BY version",
        )?;
        let mut rows = statement.query(params![identifier])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let mut entry = Map::new();
            entry.insert("id".into(), Value::from(identifier));
            entry.insert("version".into(), column(row.get_ref(0)?)?);
            entry.insert("knowledge_version".into(), column(row.get_ref(1)?)?);
            let payload: String = row.get(2)?;
            entry.insert("payload".into(), serde_json::from_str(&payload)?);
            out.push(entry);
        }
        Ok(out)
    }

    /// `Store.entities_at(knowledge_version)`.
    pub fn entities_at(&self, knowledge_version: i64) -> Result<Vec<Record>> {
        let mut statement = self.connection.prepare(
            "SELECT h.* FROM revisions h JOIN records r ON r.id=h.id WHERE r.kind='entity' AND h.version=(SELECT MAX(v.version) FROM revisions v WHERE v.id=h.id AND v.knowledge_version<=?) ORDER BY h.id",
        )?;
        let mut rows = statement.query(params![knowledge_version])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let id = text(row, "id")?;
            out.push(with_identity(
                object(&text(row, "payload")?)?,
                &id,
                row.get("version")?,
            ));
        }
        Ok(out)
    }

    /// `Store.timeline(identifier, limit)`: newest first; `identifier` filters on the raw
    /// payload text or the actor, as v2 does.
    pub fn timeline(&self, identifier: Option<&str>, limit: i64) -> Result<Vec<Record>> {
        require(
            (1..=1000).contains(&limit),
            "INVALID_LIMIT",
            "Limit must be 1..1000",
        )?;
        let rows = self.event_rows("SELECT * FROM events ORDER BY seq DESC LIMIT ?", &[&limit])?;
        let mut out = Vec::new();
        for mut record in rows {
            let raw = record
                .get("payload")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let actor = record
                .get("actor")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let keep = identifier.is_none_or(|id| raw.contains(id) || id == actor);
            if keep {
                record.insert("payload".into(), serde_json::from_str(&raw)?);
                out.push(record);
            }
        }
        Ok(out)
    }

    /// `Store.backup(target)`: an online copy, owner-only on POSIX.
    pub fn backup(&self, target: impl AsRef<Path>) -> Result<()> {
        let target = target.as_ref();
        require(
            !target.exists(),
            "ALREADY_EXISTS",
            "Backup destination already exists",
        )?;
        self.connection
            .backup(rusqlite::MAIN_DB, target, rusqlite::backup::NO_PROGRESS)?;
        restrict(target)?;
        Ok(())
    }
}

#[cfg(unix)]
fn restrict(target: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(target, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

/// `Path.chmod(0o600)` on Windows only clears the read-only flag, which a new file
/// does not have.
#[cfg(not(unix))]
fn restrict(_target: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_is_python_upper_then_four_characters() {
        assert_eq!(kind_prefix("evidence"), "EVID");
        assert_eq!(kind_prefix("run"), "RUN");
        assert_eq!(kind_prefix("straße"), "STRA");
        assert_eq!(kind_prefix("ßa"), "SSA");
    }

    #[test]
    fn falsy_ids_are_generated() {
        for value in [
            None,
            Some(Value::Null),
            Some(Value::from("")),
            Some(Value::from(0)),
            Some(Value::Bool(false)),
        ] {
            assert!(falsy(value.as_ref()), "{value:?}");
        }
        assert!(!falsy(Some(&Value::from("TASK-1"))));
    }
}
