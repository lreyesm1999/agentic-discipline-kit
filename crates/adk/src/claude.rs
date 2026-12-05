//! Read-only observation of Claude Code session transcripts.
//!
//! Claude Code keeps one JSON Lines transcript per session under `projects/<folder>/`, and the
//! transcripts of its subagents under `projects/<folder>/<session>/subagents/`. Every assistant
//! record carries the usage the API reported for that response. One response is written as
//! several records, one per content block, and resumed or forked sessions copy earlier records
//! into their own transcript, so usage is keyed by the API message identifier and counted once.
//! Only identifiers, the model name, timestamps, token counts and the name of the working
//! folder are kept: never prompts, replies, tool input or output, or paths.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::codex::{self, Line, MAX_BATCH_BYTES, MAX_LINES, Progress, anchor, digest, read_line};
use crate::{
    Result, event,
    store::{BatchCounts, CodexStore, Cursor},
};

/// Claude Code releases whose transcript records were checked against this adapter: 2.1.209
/// up to the 2.1 line.
const OLDEST_CLI: (u64, u64, u64) = (2, 1, 209);
const NEWEST_CLI_MINOR: (u64, u64) = (2, 1);
const ADAPTER_VERSION: &str = "1";
const SIGNATURE_BYTES: u64 = 4096;

#[derive(Deserialize)]
struct Record<'a> {
    #[serde(rename = "type")]
    kind: Option<&'a str>,
    timestamp: Option<&'a str>,
    version: Option<&'a str>,
    #[serde(rename = "sessionId")]
    session_id: Option<&'a str>,
    #[serde(rename = "agentId")]
    agent_id: Option<&'a str>,
    cwd: Option<String>,
    message: Option<Message<'a>>,
}

#[derive(Deserialize)]
struct Message<'a> {
    id: Option<&'a str>,
    model: Option<&'a str>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
}

/// The usage of one API response, merged over the records that repeat it.
struct Response {
    /// Where the first record of this response starts in the transcript.
    first_offset: i64,
    timestamp: String,
    session: String,
    agent: Option<String>,
    project: Option<String>,
    model: Option<String>,
    counters: BTreeMap<&'static str, u64>,
}

/// Import every transcript under a Claude Code projects directory, resuming each from its own
/// cursor. With `follow`, keep rescanning so new sessions and appended records are imported as
/// they appear. A transcript the adapter refuses is reported once by file name and left alone.
pub fn observe_directory(
    database: &Path,
    projects: &Path,
    follow: bool,
    report: bool,
) -> Result<()> {
    if !projects.is_dir() && !follow {
        return Err("the Claude Code projects directory does not exist".into());
    }
    let mut store = CodexStore::open(database)?;
    let mut keys: HashMap<PathBuf, String> = HashMap::new();
    let mut refused: HashSet<PathBuf> = HashSet::new();
    let mut failing: HashSet<PathBuf> = HashSet::new();
    // Files read to their end, by size and modification time: unchanged ones are not reopened.
    let mut settled: HashMap<PathBuf, codex::Stamp> = HashMap::new();
    loop {
        let mut busy = false;
        for (path, subagent) in transcripts(projects) {
            if refused.contains(&path) {
                continue;
            }
            let stamp = codex::stamp(&path);
            if stamp.is_some() && settled.get(&path) == stamp.as_ref() {
                continue;
            }
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let key = match keys.get(&path) {
                Some(key) => key.clone(),
                None => match fs::canonicalize(&path) {
                    Ok(canonical) => {
                        let key = digest(
                            "claude-transcript-path",
                            canonical.as_os_str().as_encoded_bytes(),
                        );
                        keys.insert(path.clone(), key.clone());
                        key
                    }
                    Err(_) => continue,
                },
            };
            match process(&mut store, &path, &key, subagent, follow) {
                Ok(Progress::Committed(counts)) => {
                    busy = true;
                    failing.remove(&path);
                    if report {
                        let mut line = serde_json::to_value(&counts)?;
                        line["transcript"] = json!(name);
                        let mut output = std::io::stdout().lock();
                        serde_json::to_writer(&mut output, &line)?;
                        writeln!(output)?;
                        output.flush()?;
                    }
                }
                Ok(Progress::Retry) => busy = true,
                Ok(Progress::Idle) => {
                    failing.remove(&path);
                    if let Some(stamp) = stamp.filter(codex::is_settled) {
                        settled.insert(path.clone(), stamp);
                    }
                }
                Err(error) if codex::permanent(&*error) => {
                    eprintln!("adk: skipped {name}: {error}");
                    refused.insert(path);
                }
                Err(error) => {
                    // A file that cannot be read right now, or a store that cannot take more,
                    // is tried again on the next scan. Report it once until it recovers.
                    if failing.insert(path) {
                        eprintln!("adk: will retry {name}: {error}");
                    }
                }
            }
        }
        match (busy, follow) {
            (true, _) => std::thread::sleep(Duration::from_millis(20)),
            (false, false) => return Ok(()),
            (false, true) => std::thread::sleep(codex::IDLE_SCAN),
        }
    }
}

/// `projects/<folder>/<session>.jsonl` and `projects/<folder>/<session>/subagents/*.jsonl`.
/// Symbolic links are not followed and the walk stops a few levels down. The flag marks a
/// subagent transcript.
fn transcripts(projects: &Path) -> Vec<(PathBuf, bool)> {
    let mut found = Vec::new();
    let mut pending = vec![(projects.to_path_buf(), 0)];
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_dir() && depth < 3 {
                pending.push((entry.path(), depth + 1));
            } else if kind.is_file() && name.ends_with(".jsonl") && depth >= 1 {
                found.push((entry.path(), depth > 1));
            }
        }
    }
    found.sort();
    found
}

/// `$CLAUDE_CONFIG_DIR/projects`, or `.claude/projects` in the user's home directory.
pub fn default_projects() -> Result<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute("CLAUDE_CONFIG_DIR")
        .or_else(|| {
            absolute(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|home| home.join(".claude"))
        })
        .map(|claude| claude.join("projects"))
        .ok_or_else(|| {
            "the Claude Code projects directory is unknown; supply --projects-dir <DIR>".into()
        })
}

fn process(
    store: &mut CodexStore,
    path: &Path,
    key: &str,
    subagent: bool,
    follow: bool,
) -> Result<Progress> {
    let metadata = path
        .symlink_metadata()
        .map_err(|_| "cannot access the transcript")?;
    if !metadata.is_file() {
        return Err("the transcript must be a regular file".into());
    }
    let source = File::open(path).map_err(|_| "cannot read the transcript")?;
    let mut source = BufReader::new(source);
    // A transcript is append-only: its first bytes identify it, and the bytes before the
    // cursor show whether it was rewritten since the last read.
    let Some(signature) = signature(&mut source)? else {
        return Ok(Progress::Idle);
    };
    let previous = store.cursor(key)?;
    let resume = match &previous {
        Some(cursor) if cursor.signature == signature => {
            anchor(&mut source, cursor.offset)?.as_deref() == Some(cursor.anchor.as_str())
        }
        _ => false,
    };
    let launch = launch_project(&mut source)?;
    let now = OffsetDateTime::now_utc().format(&Rfc3339)?;
    let mut counts = BatchCounts {
        restarted: previous.is_some() && !resume,
        ..BatchCounts::default()
    };
    let mut offset = match (&previous, resume) {
        (Some(cursor), true) => cursor.offset,
        _ => 0,
    };
    source.seek(SeekFrom::Start(offset.try_into()?))?;
    let start = offset;
    let mut sessions: Vec<(String, String, Option<String>)> = Vec::new();
    let mut responses: Vec<(String, Response)> = Vec::new();
    let mut line = Vec::new();
    let mut limited = true;
    for _ in 0..MAX_LINES {
        let length = match read_line(&mut source, &mut line)? {
            Line::Pending => {
                limited = false;
                break;
            }
            Line::Oversized(length) => {
                counts.invalid += 1;
                length
            }
            Line::Complete(length) => {
                match observe(
                    &line,
                    offset,
                    subagent,
                    launch.as_deref(),
                    &mut sessions,
                    &mut responses,
                ) {
                    Ok(true) => {}
                    Ok(false) => counts.skipped += 1,
                    Err(error) if error.to_string().starts_with("unsupported") => {
                        return Err(error);
                    }
                    Err(_) => counts.invalid += 1,
                }
                length
            }
        };
        offset = offset
            .checked_add(length.try_into()?)
            .ok_or("transcript offset limit reached")?;
        if u64::try_from(offset - start)? >= MAX_BATCH_BYTES {
            break;
        }
    }
    // A response is written as several records, and its usage can still grow in the later
    // ones. Its records may continue past this batch, or, while Claude Code is still writing,
    // past the end of the file; read it again next time instead of importing a partial count.
    let writing = || {
        metadata
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_none_or(|age| age < codex::SETTLE)
    };
    if (limited || (follow && writing()))
        && let Some((_, last)) = responses.last()
        && last.first_offset > start
    {
        offset = last.first_offset;
        responses.pop();
    }
    if offset == start {
        return Ok(Progress::Idle);
    }
    let mut events = Vec::new();
    for (session, timestamp, project) in sessions {
        let event = session_event(&session, project.as_deref(), &timestamp, &now)?;
        if !store.contains(&event.event_id)? {
            events.push(event);
        }
    }
    for (message, response) in responses {
        events.extend(usage_events(&message, &response, &now)?);
    }
    let Some(anchor) = anchor(&mut source, offset)? else {
        return Ok(Progress::Retry);
    };
    let next = Cursor {
        offset,
        anchor,
        signature,
    };
    Ok(
        match store.commit(key, previous.as_ref(), &next, events, counts)? {
            Some(counts) => Progress::Committed(counts),
            None => Progress::Retry,
        },
    )
}

fn signature(source: &mut BufReader<File>) -> Result<Option<String>> {
    use std::io::Read;
    source.seek(SeekFrom::Start(0))?;
    let mut bytes = Vec::new();
    source
        .by_ref()
        .take(SIGNATURE_BYTES)
        .read_to_end(&mut bytes)?;
    let complete = bytes.len() as u64 == SIGNATURE_BYTES || bytes.contains(&b'\n');
    let length = if bytes.len() as u64 == SIGNATURE_BYTES {
        bytes.len()
    } else {
        bytes
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1)
    };
    Ok(complete.then(|| digest("claude-transcript-header", &bytes[..length])))
}

/// The project of the folder a transcript starts in. The working folder of later records moves
/// whenever the agent changes directory, so it would scatter one session over several names.
fn launch_project(source: &mut BufReader<File>) -> Result<Option<String>> {
    const SCAN_LINES: usize = 64;
    const SCAN_BYTES: u64 = 256 * 1024;
    source.seek(SeekFrom::Start(0))?;
    let mut line = Vec::new();
    let mut scanned = 0;
    for _ in 0..SCAN_LINES {
        let length = match read_line(source, &mut line)? {
            Line::Pending => break,
            Line::Oversized(length) => length,
            Line::Complete(length) => {
                if let Ok(record) = serde_json::from_slice::<Record>(&line)
                    && let Some(cwd) = record.cwd
                {
                    return Ok(codex::folder_project(&cwd));
                }
                length
            }
        };
        scanned += length;
        if scanned >= SCAN_BYTES {
            break;
        }
    }
    Ok(None)
}

/// Record what one transcript line reports. Returns whether the line carried anything kept.
fn observe(
    line: &[u8],
    offset: i64,
    subagent: bool,
    launch: Option<&str>,
    sessions: &mut Vec<(String, String, Option<String>)>,
    responses: &mut Vec<(String, Response)>,
) -> Result<bool> {
    let record: Record = serde_json::from_slice(line).map_err(|_| "invalid transcript record")?;
    if let Some(version) = record.version
        && !supported_cli(version)
    {
        return Err("unsupported Claude Code transcript version; expected 2.1.209 to 2.1.x".into());
    }
    let (Some(session), Some(timestamp)) = (record.session_id, record.timestamp) else {
        return Ok(false);
    };
    if !is_uuid(session) {
        return Err("invalid Claude Code session identifier".into());
    }
    let timestamp = OffsetDateTime::parse(timestamp, &Rfc3339)
        .map_err(|_| "invalid transcript timestamp")?
        .to_offset(time::UtcOffset::UTC)
        .format(&Rfc3339)?;
    let session = digest("claude-session", session.to_ascii_lowercase().as_bytes());
    let project = launch
        .map(str::to_owned)
        .or_else(|| record.cwd.as_deref().and_then(codex::folder_project));
    let mut kept = false;
    if !subagent && !sessions.iter().any(|(known, ..)| *known == session) {
        sessions.push((session.clone(), timestamp.clone(), project.clone()));
        kept = true;
    }
    let Some(message) = record.message.filter(|_| record.kind == Some("assistant")) else {
        return Ok(kept);
    };
    let (Some(id), Some(usage)) = (message.id, message.usage) else {
        return Ok(kept);
    };
    let model = message.model.filter(|model| event::valid_id(model));
    if model.is_none() || !event::valid_id(id) {
        // Synthetic records written by Claude Code itself report no API usage.
        return Ok(kept);
    }
    let input = [
        usage.input_tokens,
        usage.cache_creation_input_tokens,
        usage.cache_read_input_tokens,
    ];
    let counters = [
        (
            "input_tokens",
            input
                .iter()
                .any(Option::is_some)
                .then(|| input.iter().flatten().sum()),
        ),
        ("output_tokens", usage.output_tokens),
        ("cache_read_tokens", usage.cache_read_input_tokens),
        ("cache_creation_tokens", usage.cache_creation_input_tokens),
    ];
    let index = match responses.iter().position(|(known, _)| known == id) {
        Some(index) => index,
        None => {
            responses.push((
                id.to_owned(),
                Response {
                    first_offset: offset,
                    timestamp,
                    session,
                    agent: record
                        .agent_id
                        .filter(|agent| subagent && event::valid_id(agent))
                        .map(str::to_owned),
                    project,
                    model: model.map(str::to_owned),
                    counters: BTreeMap::new(),
                },
            ));
            responses.len() - 1
        }
    };
    // A response is streamed into several records; the largest count is the final one.
    let known = &mut responses[index].1.counters;
    for (metric, value) in counters {
        if let Some(value) = value {
            let entry = known.entry(metric).or_insert(value);
            *entry = (*entry).max(value);
        }
    }
    Ok(true)
}

fn session_event(
    session: &str,
    project: Option<&str>,
    timestamp: &str,
    now: &str,
) -> Result<event::Event> {
    let mut event = json!({
        "schema_version": 1, "event_id": digest("claude-event", format!("{session}:session").as_bytes()),
        "event_type": "agent.session.observed", "timestamp": timestamp, "received_at": now,
        "session_id": session,
        "source": { "adapter": "claude-code", "adapter_version": ADAPTER_VERSION },
        "attributes": { "provider": "anthropic" }, "measurement": { "provenance": "UNKNOWN" },
    });
    if let Some(project) = project {
        event["project_id"] = json!(project);
    }
    event::decode(&serde_json::to_vec(&event)?)
}

fn usage_events(message: &str, response: &Response, now: &str) -> Result<Vec<event::Event>> {
    response
        .counters
        .iter()
        .map(|(metric, value)| {
            let mut event = json!({
                "schema_version": 1,
                "event_id": digest("claude-event", format!("{message}:{metric}").as_bytes()),
                "event_type": "agent.usage.reported", "timestamp": response.timestamp,
                "received_at": now, "session_id": response.session,
                "source": { "adapter": "claude-code", "adapter_version": ADAPTER_VERSION },
                "attributes": { "provider": "anthropic", "model": response.model },
                "measurement": {
                    "provenance": "REPORTED", "metric": metric, "value": value, "unit": "tokens",
                    "method": "claude-code-message-usage", "coverage": "complete",
                    "semantics": "DELTA_COUNTER",
                },
            });
            if let Some(project) = &response.project {
                event["project_id"] = json!(project);
            }
            if let Some(agent) = &response.agent {
                event["agent_id"] = json!(agent);
            }
            event::decode(&serde_json::to_vec(&event)?)
        })
        .collect()
}

fn supported_cli(version: &str) -> bool {
    let core = version.split_once('-').map_or(version, |(core, _)| core);
    let mut parts = core.split('.').map(|part| {
        Some(part)
            .filter(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|part| part.parse::<u64>().ok())
    });
    let (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    (major, minor, patch) >= OLDEST_CLI && (major, minor) <= NEWEST_CLI_MINOR
}

fn is_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}
