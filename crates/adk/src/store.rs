use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{Result, event};

const APPLICATION_ID: i32 = i32::from_be_bytes(*b"ADK1");
const SCHEMA_VERSION: i32 = 2;
/// Fields that reads filter, group or sum by, copied out of each payload into the narrow `facts`
/// table when it is stored, so a read neither parses the JSON of every event again nor reads
/// the payloads it does not show. `{p}` stands for the payload.
const FACTS: [(&str, &str); 18] = [
    ("kind", "{p} ->> '$.event_type'"),
    ("stamp", "{p} ->> '$.timestamp'"),
    // The timestamp in UTC with a fixed width, so text order is time order.
    (
        "instant",
        "coalesce(strftime('%Y-%m-%dT%H:%M:%fZ', {p} ->> '$.timestamp'), {p} ->> '$.timestamp')",
    ),
    ("day", "date({p} ->> '$.timestamp')"),
    ("session", "{p} ->> '$.session_id'"),
    ("adapter", "{p} ->> '$.source.adapter'"),
    ("adapter_version", "{p} ->> '$.source.adapter_version'"),
    ("project", "{p} ->> '$.project_id'"),
    ("status", "{p} ->> '$.attributes.status'"),
    ("metric", "{p} ->> '$.measurement.metric'"),
    ("value", "{p} -> '$.measurement.value'"),
    ("provenance", "{p} ->> '$.measurement.provenance'"),
    ("coverage", "{p} ->> '$.measurement.coverage'"),
    ("semantics", "{p} ->> '$.measurement.semantics'"),
    ("counter", "{p} ->> '$.measurement.counter_id'"),
    ("trace", "{p} ->> '$.trace_id'"),
    ("task", "{p} ->> '$.task_id'"),
    ("model", "{p} ->> '$.attributes.model'"),
];
/// The index that keeps every read of one session to the rows of that session, in time order.
/// Every writer adds it, so a store written before it existed gets it on its next write.
const SESSION_INDEX: &str =
    "CREATE INDEX IF NOT EXISTS facts_session ON facts (session, adapter, instant)";
const PAGE_SIZE: u32 = 4096;
const MAX_PAGES: u32 = 131_072;
const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_BATCH_LINES: usize = 10_000;

pub fn setup(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(_) => {
            open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            // A store that cannot be written is still read; its session reads then scan it.
            if let Err(error) = writer(path) {
                eprintln!("adk: the session index could not be added ({error})");
            }
            return Ok(());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    let directory = path.parent().ok_or("database directory is missing")?;
    fs::create_dir_all(directory)?;
    let fresh = tempfile::NamedTempFile::new_in(directory)?;
    {
        let mut database = Connection::open(fresh.path())?;
        database.pragma_update(None, "page_size", PAGE_SIZE)?;
        database
            .pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
        let transaction = database.transaction()?;
        transaction.execute_batch(
            "CREATE TABLE events (
                sequence INTEGER PRIMARY KEY,
                event_id TEXT NOT NULL UNIQUE,
                payload TEXT NOT NULL
            ) STRICT;",
        )?;
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
        transaction.pragma_update(None, "user_version", 1)?;
        transaction.commit()?;
        upgrade(&mut database)?;
    }
    match fresh.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
            open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            Ok(())
        }
        Err(error) => Err(error.error.into()),
    }
}

pub fn event_count(path: &Path) -> Result<i64> {
    let database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    Ok(database.query_row("SELECT count(*) FROM events", [], |row| row.get(0))?)
}

pub fn revision(path: &Path) -> Result<i64> {
    let database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    Ok(
        database.query_row("SELECT coalesce(max(sequence), 0) FROM events", [], |row| {
            row.get(0)
        })?,
    )
}

pub fn event_json(path: &Path, sequence: i64) -> Result<Option<String>> {
    use rusqlite::OptionalExtension;
    let database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let payload: Option<String> = database
        .query_row(
            "SELECT payload FROM events WHERE sequence = ?1",
            [sequence],
            |row| row.get(0),
        )
        .optional()?;
    payload
        .map(|payload| {
            let event = event::decode(payload.as_bytes()).map_err(|_| "unreadable stored event")?;
            Ok(serde_json::to_string(&event)? + "\n")
        })
        .transpose()
}

#[derive(serde::Serialize)]
pub struct Context {
    pub bytes_used: u64,
    pub byte_limit: u64,
    pub projects: Vec<String>,
    pub projects_truncated: bool,
    pub sources: Vec<ObservedSource>,
    pub sources_truncated: bool,
}

#[derive(serde::Serialize)]
pub struct ObservedSource {
    id: String,
    observed_versions: i64,
    events: i64,
    sessions: i64,
    last_signal: String,
}

pub fn context(path: &Path, project: Option<&str>) -> Result<Context> {
    let mut database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let snapshot = database.transaction()?;
    let pages: u32 = snapshot.pragma_query_value(None, "page_count", |row| row.get(0))?;
    let size: u32 = snapshot.pragma_query_value(None, "page_size", |row| row.get(0))?;
    let mut projects = snapshot
        .prepare(
            "SELECT DISTINCT project FROM facts
         WHERE project IS NOT NULL ORDER BY project LIMIT 101",
        )?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    let mut sources = snapshot
        .prepare(
            "SELECT adapter, count(DISTINCT adapter_version), count(*),
                count(DISTINCT session), max(sequence) AS last
         FROM facts WHERE (?1 IS NULL OR project = ?1)
         GROUP BY adapter ORDER BY last DESC LIMIT 101",
        )?
        .query_map([project], |row| {
            Ok((
                row.get(3)?,
                row.get::<_, i64>(4)?,
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let projects_truncated = projects.len() > 100;
    let sources_truncated = sources.len() > 100;
    projects.truncate(100);
    sources.truncate(100);
    let mut stamp = snapshot.prepare("SELECT stamp FROM facts WHERE sequence = ?1")?;
    let sources = sources
        .into_iter()
        .map(|(sessions, last, id, observed_versions, events)| {
            Ok(ObservedSource {
                id,
                observed_versions,
                events,
                sessions,
                last_signal: stamp.query_row([last], |row| row.get(0))?,
            })
        })
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Context {
        bytes_used: u64::from(pages) * u64::from(size),
        byte_limit: u64::from(MAX_PAGES) * u64::from(PAGE_SIZE),
        projects,
        projects_truncated,
        sources,
        sources_truncated,
    })
}

pub fn import(path: &Path, input: impl BufRead) -> Result<(usize, usize)> {
    import_into(&mut writer(path)?, input).map_err(unwritten)
}

fn import_into(database: &mut Connection, mut input: impl BufRead) -> Result<(usize, usize)> {
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut line = Vec::new();
    let mut inserted = 0;
    let mut duplicates = 0;

    {
        let mut insert = transaction.prepare(
            "INSERT INTO events (event_id, payload) VALUES (?1, ?2)
             ON CONFLICT(event_id) DO NOTHING",
        )?;
        let mut existing = transaction.prepare("SELECT payload FROM events WHERE event_id = ?1")?;
        for number in 1..=MAX_BATCH_LINES + 1 {
            line.clear();
            let read = input
                .by_ref()
                .take((MAX_LINE_BYTES + 1) as u64)
                .read_until(b'\n', &mut line)?;
            if read == 0 {
                break;
            }
            if number > MAX_BATCH_LINES {
                return Err("import exceeds the event limit".into());
            }
            if read > MAX_LINE_BYTES {
                return Err(format!("line {number}: event exceeds the byte limit").into());
            }
            let event = event::decode(&line).map_err(|error| format!("line {number}: {error}"))?;
            let payload = serde_json::to_string(&event)?;
            if insert.execute(params![event.event_id, payload])? == 1 {
                inserted += 1;
            } else {
                let previous: String = existing.query_row([&event.event_id], |row| row.get(0))?;
                if !matches_replay(&event, &payload, &previous)? {
                    return Err(
                        format!("line {number}: event ID conflicts with stored content").into(),
                    );
                }
                duplicates += 1;
            }
        }
    }
    transaction.commit()?;
    Ok((inserted, duplicates))
}

pub fn export(path: &Path, limit: i64, mut output: impl Write) -> Result<()> {
    let database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut query = database.prepare("SELECT payload FROM events ORDER BY sequence LIMIT ?1")?;
    let mut rows = query.query([limit])?;
    while let Some(row) = rows.next()? {
        let payload: String = row.get(0)?;
        let event = event::decode(payload.as_bytes()).map_err(|_| "unreadable stored event")?;
        serde_json::to_writer(&mut output, &event)?;
        output.write_all(b"\n")?;
    }
    output.flush()?;
    Ok(())
}

/// Why SQLite could not write a file: the disk is full, or the store reached its own page
/// limit, or the write failed, which is also how a full disk or a file size limit can show.
fn write_failure(error: &(dyn std::error::Error + 'static)) -> Option<&'static str> {
    match error
        .downcast_ref::<rusqlite::Error>()
        .and_then(rusqlite::Error::sqlite_error_code)?
    {
        rusqlite::ErrorCode::DiskFull => Some("the disk is full or the store reached its limit"),
        rusqlite::ErrorCode::SystemIoFailure => Some("disk I/O error; the disk may be full"),
        _ => None,
    }
}

/// A batch the store could not take, told as such: its transaction was rolled back, so none
/// of its events and no cursor were stored. Other errors pass unchanged.
fn unwritten(error: Box<dyn std::error::Error>) -> Box<dyn std::error::Error> {
    match write_failure(&*error) {
        Some(reason) => format!(
            "the Observer store could not be written ({reason}); \
             nothing from this batch was written"
        )
        .into(),
        None => error,
    }
}

fn matches_replay(event: &event::Event, payload: &str, previous: &str) -> Result<bool> {
    Ok(previous == payload || event.matches_replay(event::decode(previous.as_bytes())?))
}

fn writer(path: &Path) -> Result<Connection> {
    let database = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let page_count: u32 = database.pragma_query_value(None, "page_count", |row| row.get(0))?;
    let page_size: u32 = database.pragma_query_value(None, "page_size", |row| row.get(0))?;
    if page_size != PAGE_SIZE || page_count > MAX_PAGES {
        return Err("database exceeds the Observer storage configuration".into());
    }
    database.pragma_update(None, "max_page_count", MAX_PAGES)?;
    // Write-ahead logging lets the dashboard read while an importer writes.
    database.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get::<_, String>(0))?;
    database.execute_batch(SESSION_INDEX)?;
    Ok(database)
}

#[derive(PartialEq, Eq)]
pub struct Cursor {
    pub offset: i64,
    pub anchor: String,
    pub signature: String,
}

pub struct CodexStore(Connection);

#[derive(Default, serde::Serialize)]
pub struct BatchCounts {
    pub inserted: usize,
    pub duplicates: usize,
    pub conflicts: usize,
    pub invalid: usize,
    pub skipped: usize,
    pub restarted: bool,
}

impl CodexStore {
    pub fn open(path: &Path) -> Result<Self> {
        let database = writer(path)?;
        database.execute_batch(
            "CREATE TABLE IF NOT EXISTS codex_cursors (
                source_key TEXT PRIMARY KEY NOT NULL,
                offset INTEGER NOT NULL CHECK (offset > 0),
                anchor TEXT NOT NULL,
                signature TEXT NOT NULL
            ) STRICT;",
        )?;
        Ok(Self(database))
    }

    pub fn contains(&self, event_id: &str) -> Result<bool> {
        Ok(self
            .0
            .prepare_cached("SELECT 1 FROM events WHERE event_id = ?1")?
            .exists([event_id])?)
    }

    pub fn cursor(&self, source_key: &str) -> Result<Option<Cursor>> {
        Self::read_cursor(&self.0, source_key)
    }

    fn read_cursor(database: &Connection, source_key: &str) -> Result<Option<Cursor>> {
        use rusqlite::OptionalExtension;
        Ok(database
            .query_row(
                "SELECT offset, anchor, signature FROM codex_cursors WHERE source_key = ?1",
                [source_key],
                |row| {
                    Ok(Cursor {
                        offset: row.get(0)?,
                        anchor: row.get(1)?,
                        signature: row.get(2)?,
                    })
                },
            )
            .optional()?)
    }

    /// Stores a batch of events and moves the cursor of their source past them, in one
    /// transaction: when the store cannot take the batch, neither the events nor the cursor
    /// are written, so the next read starts again from the previous cursor.
    pub fn commit(
        &mut self,
        source_key: &str,
        previous: Option<&Cursor>,
        next: &Cursor,
        events: Vec<event::Event>,
        counts: BatchCounts,
    ) -> Result<Option<BatchCounts>> {
        self.write_batch(source_key, previous, next, events, counts)
            .map_err(unwritten)
    }

    fn write_batch(
        &mut self,
        source_key: &str,
        previous: Option<&Cursor>,
        next: &Cursor,
        events: Vec<event::Event>,
        mut counts: BatchCounts,
    ) -> Result<Option<BatchCounts>> {
        let transaction = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if Self::read_cursor(&transaction, source_key)?.as_ref() != previous {
            return Ok(None);
        }
        {
            let mut insert = transaction.prepare(
                "INSERT INTO events (event_id, payload) VALUES (?1, ?2)
                 ON CONFLICT(event_id) DO NOTHING",
            )?;
            let mut lookup =
                transaction.prepare("SELECT payload FROM events WHERE event_id = ?1")?;
            for event in events {
                let payload = serde_json::to_string(&event)?;
                if insert.execute(params![event.event_id, payload])? == 1 {
                    counts.inserted += 1;
                } else {
                    let stored: String = lookup.query_row([&event.event_id], |row| row.get(0))?;
                    if matches_replay(&event, &payload, &stored)?
                        || event.matches_copy(event::decode(stored.as_bytes())?)
                    {
                        counts.duplicates += 1;
                    } else {
                        counts.conflicts += 1;
                    }
                }
            }
        }
        transaction.execute(
            "INSERT INTO codex_cursors (source_key, offset, anchor, signature) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(source_key) DO UPDATE
             SET offset = excluded.offset, anchor = excluded.anchor, signature = excluded.signature",
            params![source_key, next.offset, next.anchor, next.signature],
        )?;
        transaction.commit()?;
        Ok(Some(counts))
    }
}

fn fact_values(payload: &str) -> String {
    FACTS
        .iter()
        .map(|(_, expression)| expression.replace("{p}", payload))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Brings a version 1 store to version 2: it adds the `facts` table, fills it for the events
/// already stored and keeps it filled for every event inserted later, by any writer.
fn upgrade(database: &mut Connection) -> Result<()> {
    let transaction = database.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let version: i32 = transaction.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version != 1 {
        return Ok(());
    }
    let names = FACTS.map(|(column, _)| column).join(", ");
    let declarations = FACTS.map(|(column, _)| format!("{column} ANY")).join(", ");
    transaction.execute_batch(&format!(
        "CREATE TABLE facts (sequence INTEGER PRIMARY KEY, {declarations}) STRICT;
         INSERT INTO facts (sequence, {names}) SELECT sequence, {} FROM events;
         CREATE TRIGGER events_facts AFTER INSERT ON events BEGIN
             INSERT INTO facts (sequence, {names}) VALUES (NEW.sequence, {});
         END;
         {SESSION_INDEX};",
        fact_values("payload"),
        fact_values("NEW.payload")
    ))?;
    transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    transaction.commit()?;
    Ok(())
}

/// Copies a version 1 store, as it is, next to it before it is upgraded: an earlier release
/// reads only version 1, and the copy is what it can be given back. The copy is written to a
/// temporary file first and named only once complete, so a failed copy leaves nothing behind.
fn backup_version_one(path: &Path, database: &Connection) -> Result<std::path::PathBuf> {
    let directory = path.parent().ok_or("database directory is missing")?;
    let name = path.file_name().ok_or("database name is missing")?;
    let copy = tempfile::NamedTempFile::new_in(directory)?;
    let target = copy
        .path()
        .to_str()
        .ok_or("database path is not valid UTF-8")?;
    database.execute("VACUUM INTO ?1", [target])?;
    let stamp = OffsetDateTime::now_utc().unix_timestamp_nanos();
    let mut backup = name.to_os_string();
    backup.push(format!(".schema1-{stamp}.bak"));
    let backup = directory.join(backup);
    copy.persist_noclobber(&backup)
        .map_err(|error| error.error)?;
    Ok(backup)
}

fn open(path: &Path, flags: OpenFlags) -> Result<Connection> {
    if !path.symlink_metadata()?.file_type().is_file() {
        return Err("Observer database must be a regular file".into());
    }
    let connect = |flags| -> Result<Connection> {
        let connection = Connection::open_with_flags(path, flags)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.pragma_update(None, "trusted_schema", false)?;
        Ok(connection)
    };
    let mut connection = connect(flags)?;
    let header = |connection: &Connection| {
        connection.pragma_query_value(None, "application_id", |row| row.get::<_, i32>(0))
    };
    let header = match header(&connection) {
        // A process stopped in the middle of a write leaves a journal that only a writer can
        // roll back; do that once, then read as asked.
        Err(rusqlite::Error::SqliteFailure(failure, _))
            if failure.code == rusqlite::ErrorCode::ReadOnly
                && flags.contains(OpenFlags::SQLITE_OPEN_READ_ONLY) =>
        {
            drop(connection);
            header(&connect(OpenFlags::SQLITE_OPEN_READ_WRITE)?)?;
            connection = connect(flags)?;
            header(&connection)?
        }
        result => result?,
    };
    let mut version: i32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if header == APPLICATION_ID && version == 1 {
        backup_version_one(path, &connection).map_err(|error| {
            let reason = write_failure(&*error).map_or_else(|| error.to_string(), str::to_owned);
            format!(
                "cannot back up the version 1 store before upgrading it, so it was left \
                 unchanged: the backup could not be written ({reason})"
            )
        })?;
        drop(connection);
        upgrade(&mut connect(OpenFlags::SQLITE_OPEN_READ_WRITE)?).map_err(|error| {
            match write_failure(&*error) {
                Some(reason) => format!(
                    "the version 1 store could not be upgraded ({reason}); \
                     it was left at version 1"
                )
                .into(),
                None => error,
            }
        })?;
        connection = connect(flags)?;
        version = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    }
    if header != APPLICATION_ID || version != SCHEMA_VERSION {
        return Err("database is not a supported Observer store".into());
    }
    Ok(connection)
}

#[derive(serde::Serialize)]
pub struct DashboardPage {
    sessions: Vec<Session>,
    session: Option<Session>,
    totals: Totals,
    events: Vec<TimelineEvent>,
    next_before: Option<i64>,
    kinds: Vec<String>,
    activity: Vec<Day>,
    usage_activity: Vec<UsageDay>,
    usage_by_source: Vec<UsageSource>,
}

#[derive(serde::Serialize)]
struct Session {
    id: String,
    adapter: String,
    project: Option<String>,
    events: i64,
    last_sequence: i64,
    last_signal: String,
    first_signal: String,
    status: &'static str,
}

#[derive(serde::Serialize)]
struct Day {
    date: String,
    events: u64,
}

#[derive(serde::Serialize)]
struct UsageDay {
    date: String,
    input_tokens: Option<String>,
    output_tokens: Option<String>,
    partial: bool,
}

#[derive(serde::Serialize)]
struct UsageSource {
    adapter: String,
    input_tokens: Option<String>,
    output_tokens: Option<String>,
    partial: bool,
}

#[derive(serde::Serialize)]
pub struct SessionPage {
    sessions: Vec<Session>,
    next_before: Option<i64>,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOrder {
    #[default]
    Recent,
    Events,
    Name,
}

impl SessionOrder {
    fn sql_key(self) -> &'static str {
        match self {
            Self::Recent => "recent",
            Self::Events => "events",
            Self::Name => "name",
        }
    }
}

pub struct TimelineFilter<'a> {
    pub adapter: Option<&'a str>,
    pub session: Option<&'a str>,
    pub project: Option<&'a str>,
    pub source: Option<&'a str>,
    pub errors_only: bool,
    pub before: Option<i64>,
    pub search: Option<&'a str>,
    pub trace: Option<&'a str>,
    pub task: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub day: Option<&'a str>,
    pub from: Option<&'a str>,
    pub include_sessions: bool,
}

#[derive(Default, serde::Serialize)]
struct Totals {
    events: u64,
    input_tokens: Option<String>,
    output_tokens: Option<String>,
    usage: BTreeMap<String, Usage>,
    errors: u64,
}

#[derive(Default)]
struct UsageTotal {
    value: Option<u128>,
    excluded: u64,
    partial: bool,
    measured: u64,
    reported: u64,
    estimated: u64,
    inferred: u64,
    qualification: Qualification,
}

/// Why cumulative readings did not give an exact delta, counted per reading.
#[derive(Clone, Copy, Default, serde::Serialize)]
struct Qualification {
    /// The first reading of a series with no baseline: what came before it is unknown.
    missing_baselines: u64,
    /// A lower reading that a provider rule reads as a restarted counter.
    resets: u64,
    /// A lower reading with no reset rule, left out as contradicting the series.
    decreases: u64,
    /// A reading at the same instant as the previous, different reading of its series.
    ambiguous: u64,
}

/// One reading as it adds to a total: its delta when it has one, and how it qualifies it.
#[derive(Default)]
struct Reading {
    delta: Option<u64>,
    complete: bool,
    missing_baseline: bool,
    reset: bool,
    decrease: bool,
    ambiguous: bool,
}

#[derive(serde::Serialize)]
struct Usage {
    value: Option<String>,
    excluded: u64,
    partial: bool,
    measured: u64,
    reported: u64,
    estimated: u64,
    inferred: u64,
    #[serde(flatten)]
    qualification: Qualification,
}

impl From<UsageTotal> for Usage {
    fn from(total: UsageTotal) -> Self {
        Self {
            value: total.value.map(|value| value.to_string()),
            excluded: total.excluded,
            partial: total.partial || total.excluded > 0,
            measured: total.measured,
            reported: total.reported,
            estimated: total.estimated,
            inferred: total.inferred,
            qualification: total.qualification,
        }
    }
}

#[derive(serde::Serialize)]
struct TimelineEvent {
    sequence: i64,
    event: event::Event,
    measurement_value: Option<String>,
}

pub fn sessions(
    path: &Path,
    query: Option<&str>,
    before: Option<i64>,
    project: Option<&str>,
    order: SessionOrder,
) -> Result<SessionPage> {
    read_sessions(
        &open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
        query,
        before,
        24,
        project,
        None,
        order,
    )
}

fn read_sessions(
    database: &Connection,
    query: Option<&str>,
    before: Option<i64>,
    page_length: u16,
    project: Option<&str>,
    identity: Option<(&str, &str)>,
    order: SessionOrder,
) -> Result<SessionPage> {
    let mut statement = database.prepare(
        "WITH scoped AS MATERIALIZED (
            SELECT sequence, session, adapter, kind, instant, status AS outcome, project FROM facts
            WHERE (?4 IS NULL OR project = ?4)
               AND (?5 IS NULL OR (adapter = ?5 AND session = ?6))
         ), grouped AS (
            SELECT session, adapter, count(*) AS event_count, max(sequence) AS last_id,
                   max(project) AS project,
                   min(instant) AS first_signal, max(instant) AS last_signal
            FROM scoped
            WHERE session IS NOT NULL AND (
                ?1 IS NULL OR instr(lower(session), lower(?1)) > 0
                OR instr(lower(adapter), lower(?1)) > 0
            )
            GROUP BY session, adapter
         ), anchor AS (
            -- The cursor is the last sequence of the final session on the previous page.
            -- Rebuild that session as it was then, so events appended later cannot move it.
            SELECT owner.session, count(*) AS event_count, max(member.sequence) AS last_id
            FROM scoped AS owner JOIN scoped AS member
              ON member.session = owner.session AND member.adapter = owner.adapter
             AND member.sequence <= owner.sequence
            WHERE owner.sequence = ?2
            GROUP BY owner.session, owner.adapter
         ), page AS (
            SELECT grouped.* FROM grouped LEFT JOIN anchor ON true
            WHERE ?2 IS NULL
               OR (?7 = 'recent' AND grouped.last_id < ?2)
               OR (?7 = 'events' AND (grouped.event_count < anchor.event_count OR
                   (grouped.event_count = anchor.event_count AND grouped.last_id < anchor.last_id)))
               OR (?7 = 'name' AND (grouped.session COLLATE NOCASE > anchor.session COLLATE NOCASE OR
                   (grouped.session COLLATE NOCASE = anchor.session COLLATE NOCASE AND grouped.last_id < anchor.last_id)))
            ORDER BY CASE WHEN ?7 = 'events' THEN grouped.event_count END DESC,
                     CASE WHEN ?7 = 'name' THEN grouped.session END COLLATE NOCASE,
                     grouped.last_id DESC
            LIMIT ?3
         ), lifecycle AS (
            -- The latest lifecycle event of every session, found in one pass.
            SELECT session, adapter, kind, outcome,
                   row_number() OVER (
                     PARTITION BY session, adapter
                     ORDER BY instant DESC, sequence DESC
                   ) AS position
            FROM scoped
            WHERE kind IN ('agent.session.completed', 'agent.session.failed',
                           'agent.session.interrupted', 'agent.session.started')
         )
         SELECT page.session, page.adapter, event_count, last_id, last_signal,
                lifecycle_event.kind, lifecycle_event.outcome, first_signal, page.project
         FROM page
         LEFT JOIN lifecycle AS lifecycle_event
           ON lifecycle_event.session = page.session AND lifecycle_event.adapter = page.adapter
          AND lifecycle_event.position = 1
         ORDER BY CASE WHEN ?7 = 'events' THEN event_count END DESC,
                  CASE WHEN ?7 = 'name' THEN page.session END COLLATE NOCASE,
                  last_id DESC",
    )?;
    let mut sessions = statement
        .query_map(
            params![
                query,
                before,
                page_length + 1,
                project,
                identity.map(|(adapter, _)| adapter),
                identity.map(|(_, session)| session),
                order.sql_key(),
            ],
            |row| {
                let kind: Option<String> = row.get(5)?;
                let outcome: Option<String> = row.get(6)?;
                Ok(Session {
                    id: row.get(0)?,
                    adapter: row.get(1)?,
                    project: row.get(8)?,
                    events: row.get(2)?,
                    last_sequence: row.get(3)?,
                    last_signal: row.get(4)?,
                    first_signal: row.get(7)?,
                    status: lifecycle(kind.as_deref(), outcome.as_deref()),
                })
            },
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let next_before = if sessions.len() > usize::from(page_length) {
        sessions.pop();
        sessions.last().map(|entry| entry.last_sequence)
    } else {
        None
    };
    Ok(SessionPage {
        sessions,
        next_before,
    })
}

/// The state of a session told by its latest lifecycle event and that event's status.
fn lifecycle(kind: Option<&str>, outcome: Option<&str>) -> &'static str {
    match (kind, outcome) {
        (Some("agent.session.failed" | "agent.session.completed"), Some("error"))
        | (Some("agent.session.failed"), _) => "FAILED",
        (Some("agent.session.interrupted"), _)
        | (Some("agent.session.completed"), Some("cancelled")) => "INTERRUPTED",
        (Some("agent.session.completed"), _) => "COMPLETED",
        _ => "UNKNOWN",
    }
}

pub fn dashboard(path: &Path, filter: TimelineFilter<'_>) -> Result<DashboardPage> {
    const PAGE_LENGTH: u16 = 20;
    const SCOPE: &str = "WITH scoped AS (
        SELECT sequence, kind, day, metric, value, provenance, coverage, semantics,
               counter, adapter, stamp, status,
               (status IS 'error' OR kind = 'agent.session.failed') AS has_error,
               (?1 IS NULL OR (adapter IS ?1 AND session IS ?2))
               AND (?3 IS NULL OR instr(lower(concat_ws(' ',
                 (SELECT event_id FROM events WHERE events.sequence = facts.sequence),
                 kind, session, project, adapter, status, model, metric, trace, provenance
               )), lower(?3)) > 0)
               AND (?4 IS NULL OR project IS ?4)
               AND (?5 IS NULL OR adapter IS ?5)
               AND (?6 IS NULL OR trace IS ?6)
               AND (?7 IS NULL OR task IS ?7) AS matches_scope
        FROM facts
    )";

    let mut database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let snapshot = database.transaction()?;
    let sessions = if filter.include_sessions {
        read_sessions(
            &snapshot,
            None,
            None,
            100,
            filter.project,
            None,
            SessionOrder::Recent,
        )?
        .sessions
    } else {
        Vec::new()
    };

    let mut totals_query = snapshot.prepare(&format!(
        "{SCOPE} SELECT kind, day, metric, value, provenance, coverage, semantics, counter,
                adapter, stamp, matches_scope, status, sequence
          FROM scoped WHERE (matches_scope AND (NOT ?8 OR has_error))
              OR semantics = 'CUMULATIVE_COUNTER'"
    ))?;
    let mut rows = totals_query.query(params![
        filter.adapter,
        filter.session,
        filter.search,
        filter.project,
        filter.source,
        filter.trace,
        filter.task,
        filter.errors_only
    ])?;
    let mut totals = Totals::default();
    let mut usage = UsageStats::default();
    let mut snapshots = Vec::new();
    let mut kinds = std::collections::BTreeSet::new();
    let mut days = BTreeMap::new();
    while let Some(row) = rows.next()? {
        // Borrow each column from the row: this loop sees every stored event.
        let kind = text(row, 0)?.unwrap_or_default();
        let day = text(row, 1)?;
        let matches_scope: bool = row.get(10)?;
        let has_error = text(row, 11)? == Some("error") || kind == "agent.session.failed";
        let mut selected = false;
        if matches_scope
            && (!filter.errors_only || has_error)
            && filter
                .from
                .is_none_or(|from| day.is_some_and(|d| d >= from))
        {
            if !kinds.contains(kind) {
                kinds.insert(kind.to_owned());
            }
            if filter.kind.is_none_or(|selected| selected == kind) {
                if let Some(date) = day {
                    *entry(&mut days, date) += 1;
                }
                selected = filter.day.is_none_or(|selected| day == Some(selected));
            }
        }
        if selected {
            totals.events += 1;
            if has_error {
                totals.errors += 1;
            }
        }
        let Some((metric, value)) =
            text(row, 2)?.zip(text(row, 3)?.and_then(|text| text.parse::<u64>().ok()))
        else {
            continue;
        };
        if !usage_metric(metric) {
            continue;
        }
        let semantics = text(row, 6)?;
        if !selected && semantics != Some("CUMULATIVE_COUNTER") {
            continue;
        }
        let provenance = text(row, 4)?.ok_or("stored measurement has no provenance")?;
        let complete = text(row, 5)? == Some("complete");
        if semantics == Some("CUMULATIVE_COUNTER") {
            let stamp: String = row.get(9)?;
            snapshots.push(CounterSnapshot {
                time: OffsetDateTime::parse(&stamp, &Rfc3339)?,
                sequence: row.get(12)?,
                source: row.get(8)?,
                id: row.get(7)?,
                metric: metric.to_owned(),
                value,
                provenance: provenance.to_owned(),
                complete,
                selected,
                day: day.map(str::to_owned),
                model: None,
            });
        } else {
            let reading = Reading {
                delta: matches!(semantics, None | Some("DELTA_COUNTER")).then_some(value),
                complete,
                ..Reading::default()
            };
            let source = text(row, 8)?.unwrap_or_default();
            usage.add(metric, day, source, None, reading, provenance);
        }
    }
    apply_snapshots(&mut usage, snapshots);
    totals.usage = usage
        .totals
        .into_iter()
        .map(|(metric, sum)| (metric, sum.into()))
        .collect();
    totals.input_tokens = totals
        .usage
        .get("input_tokens")
        .and_then(|usage| usage.value.clone());
    totals.output_tokens = totals
        .usage
        .get("output_tokens")
        .and_then(|usage| usage.value.clone());

    let mut timeline_query = snapshot.prepare(&format!(
        "{SCOPE} SELECT scoped.sequence, events.payload, value
         FROM scoped JOIN events ON events.sequence = scoped.sequence
         WHERE matches_scope AND (?8 IS NULL OR kind = ?8) AND (?9 IS NULL OR day = ?9)
           AND (?10 IS NULL OR day >= ?10) AND (?11 IS NULL OR scoped.sequence < ?11)
           AND (NOT ?13 OR has_error)
         ORDER BY scoped.sequence DESC LIMIT ?12"
    ))?;
    let mut rows = timeline_query.query(params![
        filter.adapter,
        filter.session,
        filter.search,
        filter.project,
        filter.source,
        filter.trace,
        filter.task,
        filter.kind,
        filter.day,
        filter.from,
        filter.before,
        PAGE_LENGTH + 1,
        filter.errors_only
    ])?;
    let mut events = Vec::with_capacity(usize::from(PAGE_LENGTH));
    let mut next_before = None;
    while let Some(row) = rows.next()? {
        if events.len() == usize::from(PAGE_LENGTH) {
            next_before = events.last().map(|entry: &TimelineEvent| entry.sequence);
            break;
        }
        let payload: String = row.get(1)?;
        let event = event::decode(payload.as_bytes()).map_err(|_| "unreadable stored event")?;
        events.push(TimelineEvent {
            sequence: row.get(0)?,
            event,
            measurement_value: row.get(2)?,
        });
    }

    let mut activity = days
        .into_iter()
        .rev()
        .take(14)
        .map(|(date, events)| Day { date, events })
        .collect::<Vec<_>>();
    activity.reverse();
    let mut usage_activity = usage
        .days
        .into_iter()
        .rev()
        .take(14)
        .map(|(date, (input, output))| {
            let input: Usage = input.into();
            let output: Usage = output.into();
            UsageDay {
                date,
                input_tokens: input.value,
                output_tokens: output.value,
                partial: input.partial || output.partial,
            }
        })
        .collect::<Vec<_>>();
    usage_activity.reverse();
    let usage_by_source = usage
        .sources
        .into_iter()
        .map(|(adapter, (input, output))| {
            let input: Usage = input.into();
            let output: Usage = output.into();
            UsageSource {
                adapter,
                input_tokens: input.value,
                output_tokens: output.value,
                partial: input.partial || output.partial,
            }
        })
        .collect();
    let session = if filter.before.is_none() {
        if let Some(identity) = filter.adapter.zip(filter.session) {
            read_sessions(
                &snapshot,
                None,
                None,
                1,
                filter.project,
                Some(identity),
                SessionOrder::Recent,
            )?
            .sessions
            .into_iter()
            .next()
        } else {
            None
        }
    } else {
        None
    };
    Ok(DashboardPage {
        sessions,
        session,
        totals,
        events,
        next_before,
        kinds: kinds.into_iter().take(100).collect(),
        activity,
        usage_activity,
        usage_by_source,
    })
}

impl UsageTotal {
    fn add(&mut self, reading: &Reading, provenance: &str) {
        let Reading {
            delta, complete, ..
        } = *reading;
        let counts = &mut self.qualification;
        counts.missing_baselines += u64::from(reading.missing_baseline);
        counts.resets += u64::from(reading.reset);
        counts.decreases += u64::from(reading.decrease);
        counts.ambiguous += u64::from(reading.ambiguous);
        let trusted = match provenance {
            "MEASURED" => {
                self.measured += 1;
                true
            }
            "REPORTED" => {
                self.reported += 1;
                true
            }
            "ESTIMATED" => {
                self.estimated += 1;
                false
            }
            "INFERRED" => {
                self.inferred += 1;
                false
            }
            _ => false,
        };
        self.partial |= !complete;
        if let Some(delta) = delta.filter(|_| trusted) {
            *self.value.get_or_insert(0) += u128::from(delta);
        } else {
            self.excluded += 1;
        }
    }
}

struct CounterSnapshot {
    time: OffsetDateTime,
    sequence: i64,
    source: String,
    id: String,
    metric: String,
    value: u64,
    provenance: String,
    complete: bool,
    selected: bool,
    day: Option<String>,
    /// The model the reading names, kept only where usage is split by model.
    model: Option<String>,
}

#[derive(Default)]
struct UsageStats {
    totals: BTreeMap<String, UsageTotal>,
    days: BTreeMap<String, (UsageTotal, UsageTotal)>,
    sources: BTreeMap<String, (UsageTotal, UsageTotal)>,
    /// Totals per model and metric, kept only when `by_model` is set; `None` is usage whose
    /// source names no model.
    by_model: bool,
    models: BTreeMap<Option<String>, BTreeMap<String, UsageTotal>>,
}

impl UsageStats {
    fn add(
        &mut self,
        metric: &str,
        day: Option<&str>,
        source: &str,
        model: Option<&str>,
        reading: Reading,
        provenance: &str,
    ) {
        entry(&mut self.totals, metric).add(&reading, provenance);
        if self.by_model {
            let totals = self.models.entry(model.map(str::to_owned)).or_default();
            entry(totals, metric).add(&reading, provenance);
        }
        let input = match metric {
            "input_tokens" => true,
            "output_tokens" => false,
            _ => return,
        };
        let add = |pair: &mut (UsageTotal, UsageTotal)| {
            let sum = if input { &mut pair.0 } else { &mut pair.1 };
            sum.add(&reading, provenance);
        };
        if let Some(day) = day {
            add(entry(&mut self.days, day));
        }
        add(entry(&mut self.sources, source));
    }
}

/// The value under `key`, inserted first if absent, without allocating a key that exists.
fn entry<'m, V: Default>(map: &'m mut BTreeMap<String, V>, key: &str) -> &'m mut V {
    if !map.contains_key(key) {
        map.insert(key.to_owned(), V::default());
    }
    map.get_mut(key).expect("the key was just inserted")
}

/// The counted metrics that usage totals add up.
fn usage_metric(metric: &str) -> bool {
    matches!(
        metric,
        "input_tokens"
            | "output_tokens"
            | "cached_tokens"
            | "reasoning_tokens"
            | "cache_creation_tokens"
            | "cache_read_tokens"
            | "requests"
    )
}

fn text<'r>(row: &'r rusqlite::Row<'_>, index: usize) -> Result<Option<&'r str>> {
    Ok(row.get_ref(index)?.as_str_or_null()?)
}

/// What a provider's cumulative counter means when a reading is lower than the one before it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Decrease {
    /// The series restarted from a lower value. Codex reports `total_token_usage` for a
    /// thread, which only grows while the thread runs, so a lower total for the same thread is
    /// read as a counter that started again (such as a thread rebuilt from an earlier point;
    /// no real rollout with one has been observed yet). The usage between the last reading
    /// and the restart is unknown, so the lower reading opens a new epoch without a delta,
    /// and later readings count from it.
    Reset,
    /// The reading contradicts the series. It is left out, and the series keeps its highest
    /// value, so a stale or reordered reading can never be counted twice.
    Conflict,
}

/// The provider rule for a decreasing cumulative counter. Claude Code reports usage per API
/// response as delta counters, and takes the largest of the streamed records of a response,
/// so it has no cumulative series here; an event imported under any other adapter has no
/// known reset rule.
fn decrease_rule(source: &str) -> Decrease {
    match source {
        "codex" => Decrease::Reset,
        _ => Decrease::Conflict,
    }
}

#[derive(Clone, Copy)]
struct Mark {
    value: u64,
    complete: bool,
    /// When it was read; none for an inferred baseline, which is a known start, not a reading.
    time: Option<OffsetDateTime>,
}

/// Turns the readings of every cumulative counter into exact deltas. Readings are replayed in
/// a total order: by time, then by value, then by store sequence, so the same readings always
/// give the same deltas. What the order cannot settle is reported instead of resolved: a
/// first reading with no baseline, a decrease, and two different readings at the same instant.
fn apply_snapshots(usage: &mut UsageStats, mut snapshots: Vec<CounterSnapshot>) {
    snapshots.sort_unstable_by_key(|entry| (entry.time, entry.value, entry.sequence));
    let mut marks: HashMap<(&str, &str, &str), Option<Mark>> = HashMap::new();
    for entry in &snapshots {
        let key = (
            entry.source.as_str(),
            entry.id.as_str(),
            entry.metric.as_str(),
        );
        let mut reading = Reading {
            delta: None,
            complete: entry.complete,
            ..Reading::default()
        };
        if matches!(entry.provenance.as_str(), "REPORTED" | "MEASURED") {
            let mark = marks.entry(key).or_insert(None);
            let current = Mark {
                value: entry.value,
                complete: entry.complete,
                time: Some(entry.time),
            };
            match *mark {
                None => {
                    reading.missing_baseline = true;
                    *mark = Some(current);
                }
                Some(previous) if entry.value >= previous.value => {
                    reading.delta = Some(entry.value - previous.value);
                    reading.complete &= previous.complete;
                    if previous.time == Some(entry.time) && previous.value != entry.value {
                        // Two readings of one series at one instant: their order is chosen
                        // (ascending), not observed, so the split between them is ambiguous.
                        reading.ambiguous = true;
                        reading.complete = false;
                    }
                    *mark = Some(current);
                }
                Some(previous) => match decrease_rule(&entry.source) {
                    Decrease::Reset => {
                        reading.reset = true;
                        *mark = Some(current);
                    }
                    Decrease::Conflict => {
                        reading.decrease = true;
                        *mark = Some(Mark {
                            complete: false,
                            ..previous
                        });
                    }
                },
            }
        } else if entry.provenance == "INFERRED" && entry.value == 0 {
            // An adapter that knows a series starts empty, such as a new agent session,
            // records a zero baseline so the first reported value counts in full. It opens the
            // series only: it never lowers a series that already has a value.
            marks.entry(key).or_insert(Some(Mark {
                value: 0,
                complete: entry.complete,
                time: None,
            }));
            continue;
        }
        if entry.selected {
            usage.add(
                &entry.metric,
                entry.day.as_deref(),
                &entry.source,
                entry.model.as_deref(),
                reading,
                &entry.provenance,
            );
        }
    }
}

#[path = "analysis.rs"]
mod analysis;
pub use analysis::session_analysis;

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
