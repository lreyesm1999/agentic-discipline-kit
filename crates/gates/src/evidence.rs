//! `evidence.py`: the ledger on disk. The chain itself is `adk_assurance::ledger`.

use crate::clock;
use crate::error::{GateError, Result, refuse};
use crate::files::{self, Call, failure, sha256_file, show};
use crate::json::{Json, Refusal, dict, document, list, loads, repr};
use crate::text::{split_lines, strip, written};
use adk_assurance::json::py_eq;
use adk_assurance::ledger::{REQUIRED_FIELDS, Run, next_record, record_hash};
use serde_json::{Map, Value};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type Record = Map<String, Value>;

/// Held while the ledger is read and extended; the file goes away with it.
struct Lock(PathBuf);

impl Lock {
    fn take(ledger: &Path, patience: Duration) -> Result<Lock> {
        const VANISHED_LOCK_RETRIES: usize = 20;
        let name = files::name(ledger);
        if name.is_empty() && !ledger.ends_with("..") {
            let shown = files::repr_path(ledger);
            return Err(GateError::Other(format!("{shown} has an empty name")));
        }
        let mut path = ledger.as_os_str().to_owned();
        path.push(".lock");
        let path = PathBuf::from(path);
        let deadline = Instant::now() + patience;
        let mut vanished = 0;
        loop {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let error = match options.open(&path) {
                Ok(mut file) => {
                    let lock = Lock(path);
                    let owner = std::process::id().to_string();
                    file.write_all(owner.as_bytes())
                        .map_err(|error| failure(&error, Call::Open, &lock.0))?;
                    return Ok(lock);
                }
                Err(error) => error,
            };
            match error.kind() {
                ErrorKind::AlreadyExists => {}
                // Windows says this of a held lock, and of one that is being deleted: that
                // one is gone by now. A folder that may not be written looks the same, so
                // this is tried a limited number of times.
                ErrorKind::PermissionDenied => {
                    if !files::exists(&path)? {
                        vanished += 1;
                        if vanished > VANISHED_LOCK_RETRIES {
                            return Err(failure(&error, Call::Open, &path));
                        }
                    }
                }
                _ => return Err(failure(&error, Call::Open, &path)),
            }
            if Instant::now() >= deadline {
                return refuse(format!(
                    "timed out waiting for evidence ledger lock: {}",
                    show(&path)
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        // One that is already gone holds nobody back.
        let _ = std::fs::remove_file(&self.0);
    }
}

fn read_records(ledger: &Path) -> Result<Vec<Record>> {
    if !files::exists(ledger)? {
        return Ok(Vec::new());
    }
    let text = files::read_text(ledger)?;
    let mut records = Vec::new();
    for (index, line) in split_lines(&text).into_iter().enumerate() {
        let number = index + 1;
        if strip(line).is_empty() {
            continue;
        }
        let loaded = loads(line).map_err(|refusal| match refusal {
            Refusal::Syntax { message, .. } => {
                GateError::Agentic(format!("invalid evidence JSON at line {number}: {message}"))
            }
            Refusal::Value(message) => GateError::Other(message),
        })?;
        if !matches!(loaded.json, Json::Dict(_)) {
            return refuse(format!("invalid evidence record at line {number}"));
        }
        if let Value::Object(record) = document(&loaded, &format!("evidence line {number}"))? {
            records.push(record);
        }
    }
    Ok(records)
}

/// What a run left behind, to be recorded.
#[derive(Debug, Clone, Copy)]
pub struct Evidence<'a> {
    pub artifact: &'a Path,
    pub tool: &'a str,
    pub command: &'a str,
    pub exit_code: i64,
}

pub fn append_evidence(ledger: &Path, evidence: &Evidence<'_>) -> Result<Value> {
    append_patiently(ledger, evidence, Duration::from_secs(10))
}

fn append_patiently(ledger: &Path, evidence: &Evidence<'_>, patience: Duration) -> Result<Value> {
    let artifact = evidence.artifact;
    if !files::is_file(artifact)? {
        return refuse(format!("evidence artifact not found: {}", show(artifact)));
    }
    files::make_folders(files::parent(ledger))?;
    let _lock = Lock::take(ledger, patience)?;
    let records = read_records(ledger)?;
    let run = Run {
        timestamp_utc: &clock::now(),
        tool: evidence.tool,
        command: evidence.command,
        exit_code: evidence.exit_code,
        artifact: &show(&files::resolve(artifact)?),
        artifact_sha256: &sha256_file(artifact)?,
    };
    let record = Value::Object(next_record(&records, &run).map_err(GateError::Agentic)?);
    let line = written(&format!("{}\n", Json::from(&record).sorted_line()));
    let append = || -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(ledger)?;
        file.write_all(line.as_bytes())?;
        file.sync_all()
    };
    append().map_err(|error| failure(&error, Call::Open, ledger))?;
    Ok(record)
}

#[derive(Debug, Clone, PartialEq)]
pub struct LedgerReport {
    pub passed: bool,
    pub records: usize,
    pub head_sha256: Value,
    pub errors: Vec<String>,
}

impl From<&LedgerReport> for Json {
    fn from(report: &LedgerReport) -> Json {
        dict([
            ("status", crate::verdict(report.passed).into()),
            ("records", Json::Int(report.records as i128)),
            ("head_sha256", (&report.head_sha256).into()),
            ("errors", list(&report.errors)),
        ])
    }
}

/// `verify_ledger`. Like `adk_assurance::ledger::verify_records`, but it shows the path of
/// a missing artefact as `pathlib` does, and fails where reading one fails.
pub fn verify_ledger(ledger: &Path, check_artifacts: bool) -> Result<LedgerReport> {
    let records = read_records(ledger)?;
    let mut errors = Vec::new();
    let mut previous = Value::Null;
    for (offset, record) in records.iter().enumerate() {
        let index = offset + 1;
        let mut wrong = |what: String| errors.push(format!("record {index}: {what}"));
        let missing: Vec<&str> = REQUIRED_FIELDS
            .into_iter()
            .filter(|field| !record.contains_key(*field))
            .collect();
        if !missing.is_empty() {
            wrong(format!("missing fields {}", missing.join(", ")));
            continue;
        }
        if !py_eq(&record["sequence"], &Value::from(index)) {
            wrong(format!("invalid sequence {}", repr(&record["sequence"])));
        }
        if !py_eq(&record["previous_record_sha256"], &previous) {
            wrong("previous hash does not match".to_owned());
        }
        let claimed = record["record_sha256"].clone();
        let mut payload = record.clone();
        payload.shift_remove("record_sha256");
        if claimed != record_hash(&payload) {
            wrong("record hash does not match".to_owned());
        }
        if check_artifacts {
            let Value::String(artifact) = &record["artifact"] else {
                let kind = Json::from(&record["artifact"]).type_name();
                return Err(GateError::Crash(format!(
                    "TypeError: argument should be a str or an os.PathLike object where \
                     __fspath__ returns a str, not '{kind}'"
                )));
            };
            let artifact = files::path(artifact);
            if !files::is_file(&artifact)? {
                wrong(format!("artifact not found: {}", show(&artifact)));
            } else if record["artifact_sha256"] != sha256_file(&artifact)? {
                wrong("artifact hash does not match".to_owned());
            }
        }
        previous = claimed;
    }
    if records.is_empty() {
        errors.push("ledger contains no evidence records".to_owned());
    }
    Ok(LedgerReport {
        passed: errors.is_empty(),
        records: records.len(),
        head_sha256: previous,
        errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_held_lock_is_waited_for_and_left_alone() {
        let folder = std::env::temp_dir().join(format!("adk-gates-lock-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let (ledger, artifact) = (folder.join("l.jsonl"), folder.join("a"));
        let lock = folder.join("l.jsonl.lock");
        std::fs::write(&artifact, "x").expect("artifact");
        std::fs::write(&lock, "1").expect("lock");
        let evidence = Evidence {
            artifact: &artifact,
            tool: "t",
            command: "c",
            exit_code: 0,
        };
        let refused = append_patiently(&ledger, &evidence, Duration::from_millis(120));
        let expected = format!(
            "timed out waiting for evidence ledger lock: {}",
            show(&lock)
        );
        assert_eq!(refused, Err(GateError::Agentic(expected)));
        assert!(lock.exists() && !ledger.exists());
        std::fs::remove_file(&lock).expect("release");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| append_evidence(&ledger, &evidence).expect("appended"));
            }
        });
        let report = verify_ledger(&ledger, true).expect("read");
        assert!(report.passed && report.records == 8, "{report:?}");
        assert!(!lock.exists());
        std::fs::remove_dir_all(&folder).expect("clean");
    }
}
