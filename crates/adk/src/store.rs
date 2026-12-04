use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};

use crate::{Result, event};

const APPLICATION_ID: i32 = i32::from_be_bytes(*b"ADK1");
const SCHEMA_VERSION: i32 = 1;
const PAGE_SIZE: u32 = 4096;
const MAX_PAGES: u32 = 16_384;
const MAX_LINE_BYTES: usize = 16 * 1024;
const MAX_BATCH_LINES: usize = 10_000;

pub fn setup(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(_) => {
            open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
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
        let transaction = database.transaction()?;
        transaction.execute_batch(
            "CREATE TABLE events (
                sequence INTEGER PRIMARY KEY,
                event_id TEXT NOT NULL UNIQUE,
                payload TEXT NOT NULL
            ) STRICT;",
        )?;
        transaction.pragma_update(None, "application_id", APPLICATION_ID)?;
        transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        transaction.commit()?;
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

pub fn import(path: &Path, mut input: impl BufRead) -> Result<(usize, usize)> {
    let mut database = open(path, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let page_count: u32 = database.pragma_query_value(None, "page_count", |row| row.get(0))?;
    let page_size: u32 = database.pragma_query_value(None, "page_size", |row| row.get(0))?;
    if page_size != PAGE_SIZE || page_count > MAX_PAGES {
        return Err("database exceeds the Observer storage configuration".into());
    }
    database.pragma_update(None, "max_page_count", MAX_PAGES)?;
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
                let previous: String = existing.query_row([event.event_id], |row| row.get(0))?;
                if previous != payload {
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

pub fn export(path: &Path, limit: u16, mut output: impl Write) -> Result<()> {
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

fn open(path: &Path, flags: OpenFlags) -> Result<Connection> {
    if !path.symlink_metadata()?.file_type().is_file() {
        return Err("Observer database must be a regular file".into());
    }
    let connection = Connection::open_with_flags(path, flags)?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update(None, "trusted_schema", false)?;
    let header: i32 = connection.pragma_query_value(None, "application_id", |row| row.get(0))?;
    let version: i32 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if header != APPLICATION_ID || version != SCHEMA_VERSION {
        return Err("database is not a supported Observer store".into());
    }
    Ok(connection)
}

#[derive(serde::Serialize)]
pub struct DashboardPage {
    sessions: Vec<Session>,
    totals: Totals,
    events: Vec<TimelineEvent>,
    next_before: Option<i64>,
    kinds: Vec<String>,
    activity: Vec<Day>,
}

#[derive(serde::Serialize)]
struct Session {
    id: String,
    adapter: String,
    events: i64,
    last_sequence: i64,
}

#[derive(serde::Serialize)]
struct Day {
    date: String,
    events: u64,
}

#[derive(serde::Serialize)]
pub struct SessionPage {
    sessions: Vec<Session>,
    next_before: Option<i64>,
}

pub struct TimelineFilter<'a> {
    pub adapter: Option<&'a str>,
    pub session: Option<&'a str>,
    pub before: Option<i64>,
    pub search: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub day: Option<&'a str>,
    pub include_sessions: bool,
}

#[derive(Default, serde::Serialize)]
struct Totals {
    events: u64,
    input_tokens: Option<String>,
    output_tokens: Option<String>,
}

#[derive(serde::Serialize)]
struct TimelineEvent {
    sequence: i64,
    event: event::Event,
    measurement_value: Option<String>,
}

pub fn sessions(path: &Path, query: Option<&str>, before: Option<i64>) -> Result<SessionPage> {
    read_sessions(
        &open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?,
        query,
        before,
        24,
    )
}

fn read_sessions(
    database: &Connection,
    query: Option<&str>,
    before: Option<i64>,
    page_length: u16,
) -> Result<SessionPage> {
    let mut statement = database.prepare(
        "WITH scoped AS (
            SELECT sequence, payload ->> '$.session_id' AS session,
                   payload ->> '$.source.adapter' AS adapter FROM events
         )
         SELECT session, adapter, count(*), max(sequence) FROM scoped
         WHERE session IS NOT NULL AND (
            ?1 IS NULL OR instr(lower(session), lower(?1)) > 0
            OR instr(lower(adapter), lower(?1)) > 0
         )
         GROUP BY session, adapter
         HAVING ?2 IS NULL OR max(sequence) < ?2
         ORDER BY max(sequence) DESC LIMIT ?3",
    )?;
    let mut sessions = statement
        .query_map(params![query, before, page_length + 1], |row| {
            Ok(Session {
                id: row.get(0)?,
                adapter: row.get(1)?,
                events: row.get(2)?,
                last_sequence: row.get(3)?,
            })
        })?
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

pub fn dashboard(path: &Path, filter: TimelineFilter<'_>) -> Result<DashboardPage> {
    const PAGE_LENGTH: u16 = 20;
    const SCOPE: &str = "WITH scoped AS (
        SELECT sequence, payload, payload ->> '$.event_type' AS kind,
               date(payload ->> '$.timestamp') AS day
        FROM events
        WHERE (?1 IS NULL OR
            (payload ->> '$.source.adapter' = ?1 AND payload ->> '$.session_id' = ?2))
          AND (?3 IS NULL OR instr(lower(concat_ws(' ',
            event_id, payload ->> '$.event_type', payload ->> '$.session_id',
            payload ->> '$.project_id', payload ->> '$.source.adapter',
            payload ->> '$.attributes.status', payload ->> '$.attributes.model',
            payload ->> '$.measurement.metric'
          )), lower(?3)) > 0)
    )";

    let mut database = open(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let snapshot = database.transaction()?;
    let sessions = if filter.include_sessions {
        read_sessions(&snapshot, None, None, 100)?.sessions
    } else {
        Vec::new()
    };

    let mut totals_query = snapshot.prepare(&format!(
        "{SCOPE} SELECT kind, day, payload ->> '$.measurement.metric',
                payload -> '$.measurement.value' FROM scoped"
    ))?;
    let mut rows = totals_query.query(params![filter.adapter, filter.session, filter.search])?;
    let mut totals = Totals::default();
    let (mut input, mut output) = (None, None);
    let mut kinds = std::collections::BTreeSet::new();
    let mut days = BTreeMap::new();
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let day: Option<String> = row.get(1)?;
        kinds.insert(kind.clone());
        if filter.kind.is_some_and(|selected| selected != kind) {
            continue;
        }
        if let Some(date) = &day {
            *days.entry(date.clone()).or_default() += 1;
        }
        if filter.day.is_some() && day.as_deref() != filter.day {
            continue;
        }
        totals.events += 1;
        let metric: Option<String> = row.get(2)?;
        let counter = match metric.as_deref() {
            Some("input_tokens") => &mut input,
            Some("output_tokens") => &mut output,
            _ => continue,
        };
        let value: Option<String> = row.get(3)?;
        if let Some(count) = value.and_then(|text| text.parse::<u64>().ok()) {
            *counter.get_or_insert(0_u128) += u128::from(count);
        }
    }
    totals.input_tokens = input.map(|count| count.to_string());
    totals.output_tokens = output.map(|count| count.to_string());

    let mut timeline_query = snapshot.prepare(&format!(
        "{SCOPE} SELECT sequence, payload, payload -> '$.measurement.value' FROM scoped
         WHERE (?4 IS NULL OR kind = ?4) AND (?5 IS NULL OR day = ?5)
           AND (?6 IS NULL OR sequence < ?6)
         ORDER BY sequence DESC LIMIT ?7"
    ))?;
    let mut rows = timeline_query.query(params![
        filter.adapter,
        filter.session,
        filter.search,
        filter.kind,
        filter.day,
        filter.before,
        PAGE_LENGTH + 1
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
    Ok(DashboardPage {
        sessions,
        totals,
        events,
        next_before,
        kinds: kinds.into_iter().take(100).collect(),
        activity,
    })
}
