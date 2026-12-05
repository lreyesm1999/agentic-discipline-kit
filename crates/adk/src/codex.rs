use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, value::RawValue};
use sha2::{Digest, Sha256};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    Result, event,
    store::{BatchCounts, CodexStore, Cursor},
};

/// Codex CLI releases whose session_meta and token_count records were checked against this
/// adapter: 0.151.0 up to the 0.173 line, pre-releases included.
const OLDEST_CLI: (u64, u64, u64) = (0, 151, 0);
const NEWEST_CLI_MINOR: (u64, u64) = (0, 173);
const ADAPTER_VERSION: &str = "2";
const MAX_LINES: usize = 128;
const MAX_BATCH_BYTES: u64 = 8 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 1024 * 1024;
const ANCHOR_BYTES: u64 = 4096;

#[derive(Deserialize)]
struct Record<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    timestamp: &'a str,
    #[serde(borrow)]
    payload: &'a RawValue,
}

#[derive(Deserialize)]
struct Metadata<'a> {
    id: &'a str,
    cli_version: &'a str,
    cwd: Option<String>,
    git: Option<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    repository_url: Option<String>,
}

#[derive(Deserialize)]
struct Message<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(borrow)]
    info: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct Usage {
    total_token_usage: Totals,
}

#[derive(Deserialize)]
struct Totals {
    input_tokens: u64,
    output_tokens: u64,
    cached_input_tokens: Option<u64>,
    reasoning_output_tokens: Option<u64>,
}

pub fn observe(database: &Path, rollout: &Path, follow: bool) -> Result<()> {
    let canonical = fs::canonicalize(rollout).map_err(|_| "cannot resolve the selected rollout")?;
    let key = digest("rollout-path", canonical.as_os_str().as_encoded_bytes());
    let mut store = CodexStore::open(database)?;
    loop {
        match process(&mut store, rollout, &key)? {
            Progress::Committed(counts) => {
                let mut output = std::io::stdout().lock();
                serde_json::to_writer(&mut output, &counts)?;
                writeln!(output)?;
                output.flush()?;
            }
            Progress::Idle if !follow => return Ok(()),
            Progress::Idle => std::thread::sleep(Duration::from_secs(1)),
            Progress::Retry => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Import every rollout under a Codex sessions directory, resuming each from its own cursor.
/// With `follow`, keep rescanning so new sessions and appended records are imported as they
/// appear. A rollout the adapter refuses is reported once by file name and then left alone.
pub fn observe_directory(
    database: &Path,
    sessions: &Path,
    follow: bool,
    report: bool,
) -> Result<()> {
    if !sessions.is_dir() && !follow {
        return Err("the Codex sessions directory does not exist".into());
    }
    let mut store = CodexStore::open(database)?;
    let mut keys: HashMap<PathBuf, String> = HashMap::new();
    let mut refused: HashSet<PathBuf> = HashSet::new();
    loop {
        let mut busy = false;
        for path in rollouts(sessions) {
            if refused.contains(&path) {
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
                        let key = digest("rollout-path", canonical.as_os_str().as_encoded_bytes());
                        keys.insert(path.clone(), key.clone());
                        key
                    }
                    Err(_) => continue,
                },
            };
            match process(&mut store, &path, &key) {
                Ok(Progress::Committed(counts)) => {
                    busy = true;
                    if report {
                        let mut line = serde_json::to_value(&counts)?;
                        line["rollout"] = json!(name);
                        let mut output = std::io::stdout().lock();
                        serde_json::to_writer(&mut output, &line)?;
                        writeln!(output)?;
                        output.flush()?;
                    }
                }
                Ok(Progress::Retry) => busy = true,
                Ok(Progress::Idle) => {}
                Err(error) => {
                    eprintln!("adk: skipped {name}: {error}");
                    refused.insert(path);
                }
            }
        }
        match (busy, follow) {
            (true, _) => std::thread::sleep(Duration::from_millis(20)),
            (false, false) => return Ok(()),
            (false, true) => std::thread::sleep(Duration::from_secs(2)),
        }
    }
}

/// Codex keeps rollouts as `sessions/YYYY/MM/DD/rollout-*.jsonl`. Symbolic links are not
/// followed and the walk stops a few levels down.
fn rollouts(sessions: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![(sessions.to_path_buf(), 0)];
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
            if kind.is_dir() && depth < 4 {
                pending.push((entry.path(), depth + 1));
            } else if kind.is_file() && name.starts_with("rollout-") && name.ends_with(".jsonl") {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

/// `$CODEX_HOME/sessions`, or `.codex/sessions` in the user's home directory.
pub fn default_sessions() -> Result<PathBuf> {
    let absolute = |name| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    absolute("CODEX_HOME")
        .or_else(|| {
            absolute(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|home| home.join(".codex"))
        })
        .map(|codex| codex.join("sessions"))
        .ok_or_else(|| {
            "the Codex sessions directory is unknown; supply --sessions-dir <DIR>".into()
        })
}

enum Progress {
    Committed(BatchCounts),
    Idle,
    Retry,
}

fn process(store: &mut CodexStore, path: &Path, key: &str) -> Result<Progress> {
    let metadata = path
        .symlink_metadata()
        .map_err(|_| "cannot access the selected rollout")?;
    if !metadata.is_file() {
        return Err("the selected rollout must be a regular file".into());
    }
    let source = File::open(path).map_err(|_| "cannot read the selected rollout")?;
    let mut source = BufReader::new(source);
    let mut line = Vec::new();
    match read_line(&mut source, &mut line)? {
        Line::Pending => return Ok(Progress::Idle),
        Line::Oversized(_) => return Err("invalid Codex session metadata record".into()),
        Line::Complete(_) => {}
    }
    let header = parse_record(&line).ok_or("invalid Codex session metadata record")?;
    let metadata: Metadata = serde_json::from_str(header.payload.get())
        .map_err(|_| "invalid Codex session metadata record")?;
    if header.kind != "session_meta" || !is_uuid(metadata.id) {
        return Err("invalid Codex session metadata record".into());
    }
    if !supported_cli(metadata.cli_version) {
        return Err("unsupported Codex rollout version; expected 0.151.0 to 0.173.x".into());
    }
    let session = digest("codex-session", metadata.id.to_ascii_lowercase().as_bytes());
    let project = project_name(&metadata);
    let project = project.as_deref();
    let signature = digest("rollout-header", &line);
    let previous = store.cursor(key)?;
    let resume = match &previous {
        Some(cursor) if cursor.signature == signature => {
            anchor(&mut source, cursor.offset)?.as_deref() == Some(cursor.anchor.as_str())
        }
        _ => false,
    };
    let now = OffsetDateTime::now_utc().format(&Rfc3339)?;
    let mut counts = BatchCounts {
        restarted: previous.is_some() && !resume,
        ..BatchCounts::default()
    };
    let mut events = Vec::new();
    let mut offset = if resume {
        previous.as_ref().ok_or("missing rollout cursor")?.offset
    } else {
        events.push(normalize(&session, project, header.timestamp, &now, None)?);
        i64::try_from(line.len())?
    };
    source.seek(SeekFrom::Start(offset.try_into()?))?;
    let start = offset;
    for _ in 0..MAX_LINES {
        let length = match read_line(&mut source, &mut line)? {
            Line::Pending => break,
            Line::Oversized(length) => {
                counts.invalid += 1;
                length
            }
            Line::Complete(length) => {
                match usage_events(&line, &session, project, &now) {
                    Ok(batch) if batch.is_empty() => counts.skipped += 1,
                    Ok(batch) => events.extend(batch),
                    Err(_) => counts.invalid += 1,
                }
                length
            }
        };
        offset = offset
            .checked_add(length.try_into()?)
            .ok_or("rollout offset limit reached")?;
        if u64::try_from(offset - start)? >= MAX_BATCH_BYTES {
            break;
        }
    }
    if resume && offset == start {
        return Ok(Progress::Idle);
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

enum Line {
    Pending,
    Complete(u64),
    Oversized(u64),
}

fn read_line(source: &mut impl BufRead, line: &mut Vec<u8>) -> Result<Line> {
    line.clear();
    let length = source
        .by_ref()
        .take(MAX_LINE_BYTES as u64 + 1)
        .read_until(b'\n', line)? as u64;
    let oversized = length > MAX_LINE_BYTES as u64;
    if line.ends_with(b"\n") {
        return Ok(if oversized {
            Line::Oversized(length)
        } else {
            Line::Complete(length)
        });
    }
    if !oversized {
        return Ok(Line::Pending);
    }
    let mut scanned = length;
    while scanned < MAX_BATCH_BYTES {
        let available = source.fill_buf()?;
        if available.is_empty() {
            return Ok(Line::Pending);
        }
        let remaining = usize::try_from(MAX_BATCH_BYTES - scanned)?;
        let chunk = &available[..available.len().min(remaining)];
        if let Some(newline) = chunk.iter().position(|byte| *byte == b'\n') {
            source.consume(newline + 1);
            return Ok(Line::Oversized(scanned + (newline + 1) as u64));
        }
        let consumed = chunk.len();
        scanned += consumed as u64;
        source.consume(consumed);
    }
    Err("Codex rollout record exceeds the scanning limit".into())
}

fn anchor(source: &mut (impl Read + Seek), offset: i64) -> Result<Option<String>> {
    let offset = u64::try_from(offset)?;
    let available = offset.min(ANCHOR_BYTES);
    source.seek(SeekFrom::Start(offset - available))?;
    let mut bytes = vec![0; usize::try_from(available)?];
    match source.read_exact(&mut bytes) {
        Ok(()) => Ok(Some(digest("rollout-anchor", &bytes))),
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn parse_record(line: &[u8]) -> Option<Record<'_>> {
    serde_json::from_slice(line).ok()
}

fn usage_events(
    line: &[u8],
    session: &str,
    project: Option<&str>,
    now: &str,
) -> Result<Vec<event::Event>> {
    let record = parse_record(line).ok_or("invalid Codex record")?;
    if record.kind != "event_msg" {
        return Ok(Vec::new());
    }
    let message: Message =
        serde_json::from_str(record.payload.get()).map_err(|_| "invalid Codex event")?;
    let Some(info) = message.info.filter(|_| message.kind == "token_count") else {
        return Ok(Vec::new());
    };
    let usage: Usage =
        serde_json::from_str(info.get()).map_err(|_| "invalid Codex token counters")?;
    let counters = usage.total_token_usage;
    [
        ("input_tokens", Some(counters.input_tokens)),
        ("output_tokens", Some(counters.output_tokens)),
        ("cached_tokens", counters.cached_input_tokens),
        ("reasoning_tokens", counters.reasoning_output_tokens),
    ]
    .into_iter()
    .filter_map(|(metric, value)| value.map(|value| (metric, value)))
    .map(|counter| normalize(session, project, record.timestamp, now, Some(counter)))
    .collect()
}

fn normalize(
    session: &str,
    project: Option<&str>,
    timestamp: &str,
    now: &str,
    counter: Option<(&str, u64)>,
) -> Result<event::Event> {
    let timestamp = OffsetDateTime::parse(timestamp, &Rfc3339)?
        .to_offset(time::UtcOffset::UTC)
        .format(&Rfc3339)?;
    let kind = if counter.is_some() {
        "agent.usage.reported"
    } else {
        "agent.session.observed"
    };
    let metric = counter.map(|(metric, _)| metric).unwrap_or("");
    let key = format!("{session}:{timestamp}:{kind}:{metric}");
    let measurement = match counter {
        None => json!({"provenance": "UNKNOWN"}),
        Some((metric, value)) => json!({
            "provenance": "REPORTED", "metric": metric, "value": value, "unit": "tokens",
            "method": "codex-total-token-usage", "coverage": "partial",
            "semantics": "CUMULATIVE_COUNTER", "counter_id": session,
        }),
    };
    let mut event = json!({
        "schema_version": 1, "event_id": digest("codex-event", key.as_bytes()),
        "event_type": kind, "timestamp": timestamp, "received_at": now, "session_id": session,
        "source": { "adapter": "codex", "adapter_version": ADAPTER_VERSION },
        "attributes": { "provider": "openai" }, "measurement": measurement,
    });
    if let Some(project) = project {
        event["project_id"] = json!(project);
    }
    event::decode(&serde_json::to_vec(&event)?)
}

/// The project a session belongs to: the repository name from its Git remote, otherwise the
/// name of its working folder. Only that last name is kept, never the path or the remote URL.
fn project_name(metadata: &Metadata) -> Option<String> {
    let last = |value: &str| {
        value
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\', ':'])
            .next()
            .map(str::to_owned)
    };
    let repository = metadata
        .git
        .as_ref()
        .and_then(|git| git.repository_url.as_deref())
        .and_then(last)
        .map(|name| name.strip_suffix(".git").unwrap_or(&name).to_owned());
    [repository, metadata.cwd.as_deref().and_then(last)]
        .into_iter()
        .flatten()
        .find_map(|name| project_id(&name))
}

fn project_id(name: &str) -> Option<String> {
    let mut id = String::with_capacity(name.len());
    for character in name.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_') {
            id.push(character);
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    let id = id.trim_end_matches(['-', '.', '_']);
    let id = &id[..id.len().min(128)];
    let id = id.trim_end_matches(['-', '.', '_']);
    (id.starts_with(|first: char| first.is_ascii_alphanumeric()) && event::valid_id(id))
        .then(|| id.to_owned())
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

fn digest(domain: &str, value: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(domain.as_bytes());
    hasher.update([0]);
    hasher.update(value);
    format!("{:x}", hasher.finalize())
}
