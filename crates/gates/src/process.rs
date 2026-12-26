//! One command, run without a shell, bounded in time, with its output captured as text.

use crate::error::{GateError, Result};
use crate::files::{self, Call, describe};
use crate::text::{repr, translate};
use std::ffi::OsStr;
use std::io::{Error, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// The exit code as Python reports it: negative for a signal.
    Exited(i64, Output),
    /// What was written before the limit.
    TimedOut(Output),
    /// The system could not start it: `str(OSError)`.
    NotStarted(String),
}

pub struct Run<'a> {
    pub command: &'a [String],
    pub folder: &'a Path,
    pub seconds: f64,
    pub variables: &'a [(&'a str, &'a OsStr)],
    /// Whether the command may read what this process reads.
    pub reads_input: bool,
}

/// Marks a command and everything it starts, so that all of it can be found and stopped.
const MARK: &str = "ADK_RUN";

/// `str(OSError)` for a program that could not be started in `folder`.
pub(crate) fn start_failure(error: &Error, program: &str, folder: Option<&Path>) -> String {
    if cfg!(windows) {
        // Python leaves the search of the program to the system, which does it before it looks
        // at the folder; this library makes a path of it first.
        let missing = program.contains(['/', '\\'])
            && !Path::new(program).is_file()
            && !Path::new(&format!("{program}.exe")).is_file();
        let code = match error.raw_os_error() {
            _ if program.is_empty() => Some(87),
            Some(3) => Some(2),
            Some(267) if missing => Some(2),
            other => other,
        };
        return match code {
            Some(code) => describe(&Error::from_raw_os_error(code), Call::System),
            None => describe(error, Call::System),
        };
    }
    if let Some(folder) = folder {
        let entered = std::fs::metadata(folder).and_then(|found| {
            if found.is_dir() {
                Ok(())
            } else {
                Err(Error::from(std::io::ErrorKind::NotADirectory))
            }
        });
        if let Err(refused) = entered {
            let reason = match refused.raw_os_error() {
                Some(_) => describe(&refused, Call::System),
                None => "[Errno 20] Not a directory".to_owned(),
            };
            return format!("{reason}: {}", files::repr_path(folder));
        }
    }
    if program.is_empty() {
        // Python looks for it in the folders of `PATH`, and finds the folders themselves.
        return "[Errno 13] Permission denied: ''".to_owned();
    }
    format!("{}: {}", describe(error, Call::System), repr(program))
}

/// `subprocess.run(command, timeout=...)`.
pub fn run(run: &Run<'_>) -> Result<Ending> {
    let Some((program, arguments)) = run.command.split_first() else {
        if cfg!(windows) {
            let error = Error::from_raw_os_error(87);
            return Ok(Ending::NotStarted(describe(&error, Call::System)));
        }
        return Err(GateError::Crash(
            "IndexError: list index out of range".into(),
        ));
    };
    if run.command.iter().any(|part| part.contains('\0')) {
        return Err(files::nul());
    }
    let mark = new_mark();
    // With the marks of the runs around this one, which look for theirs.
    let around = std::env::var(MARK).unwrap_or_default();
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(run.folder)
        .envs(run.variables.iter().copied())
        .env(MARK, format!("{around}{mark}"))
        .stdin(if run.reads_input {
            Stdio::inherit()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            let reason = start_failure(&error, program, Some(run.folder));
            return Ok(Ending::NotStarted(reason));
        }
    };
    let streams = [
        Stream::collect(child.stdout.take()),
        Stream::collect(child.stderr.take()),
    ];
    let limit = Duration::try_from_secs_f64(run.seconds).unwrap_or(Duration::MAX);
    let ended = finish(&mut child, &streams, limit);
    if ended.is_none() {
        stop(&mut child, &mark);
        // Everything found is dead by now, so the streams end at once. What hid from the
        // search keeps its pipe, and is not waited for.
        let stopped = Instant::now();
        while !streams.iter().all(Stream::ended) && stopped.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    // Python translates the line ends of a stopped command only on Windows.
    let translated = ended.is_some() || cfg!(windows);
    let [stdout, stderr] = streams.map(|stream| stream.close(translated));
    let output = Output { stdout, stderr };
    Ok(match ended {
        Some(status) => Ending::Exited(exit_code(status), output),
        None => Ending::TimedOut(output),
    })
}

/// Waits until the command and both its streams have ended, as `communicate` does.
fn finish(child: &mut Child, streams: &[Stream; 2], limit: Duration) -> Option<ExitStatus> {
    let started = Instant::now();
    loop {
        let status = child.try_wait().ok().flatten();
        if status.is_some() && streams.iter().all(Stream::ended) {
            return status;
        }
        if started.elapsed() >= limit {
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[cfg(unix)]
fn exit_code(status: ExitStatus) -> i64 {
    use std::os::unix::process::ExitStatusExt;
    let signal = || status.signal().map(|signal| -signal);
    status.code().or_else(signal).unwrap_or(1).into()
}

#[cfg(not(unix))]
fn exit_code(status: ExitStatus) -> i64 {
    // Windows exit codes are unsigned, and Python reports them so.
    status.code().map_or(1, |code| i64::from(code as u32))
}

/// A stream collected while the command runs, readable even if it never ends.
struct Stream {
    bytes: Arc<Mutex<Vec<u8>>>,
    ended: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl Stream {
    fn collect(source: Option<impl Read + Send + 'static>) -> Stream {
        let stream = Stream {
            bytes: Arc::default(),
            ended: Arc::default(),
            closed: Arc::default(),
        };
        let bytes = stream.bytes.clone();
        let (ended, closed) = (stream.ended.clone(), stream.closed.clone());
        std::thread::spawn(move || {
            let mut buffer = vec![0u8; 1 << 16];
            if let Some(mut source) = source {
                loop {
                    match source.read(&mut buffer) {
                        Ok(0) => break,
                        // Nobody reads any more: the writer loses its pipe.
                        Ok(_) if closed.load(Ordering::Acquire) => break,
                        Ok(read) => {
                            if let Ok(mut bytes) = bytes.lock() {
                                bytes.extend_from_slice(&buffer[..read]);
                            }
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
            }
            ended.store(true, Ordering::Release);
        });
        stream
    }

    fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    fn close(self, translated: bool) -> String {
        self.closed.store(true, Ordering::Release);
        let bytes = self.bytes.lock().map(|mut b| std::mem::take(&mut *b));
        let text = String::from_utf8_lossy(&bytes.unwrap_or_default()).into_owned();
        if translated { translate(&text) } else { text }
    }
}

/// The mark of one run and no other.
fn new_mark() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("[{}.{count}]", std::process::id())
}

/// Kills the command and everything it started.
#[cfg(unix)]
fn stop(child: &mut Child, mark: &str) {
    use rustix::process::{Pid, Signal, kill_process};
    /// What is killed may have started something since it was looked for.
    const ROUNDS: usize = 20;
    for _ in 0..ROUNDS {
        // Once it was waited for, its number may belong to somebody else.
        let root = matches!(child.try_wait(), Ok(None)).then(|| child.id());
        let found = tree(root, mark);
        for id in found.iter().filter_map(|id| Pid::from_raw(*id as i32)) {
            // One that ended by itself meanwhile is as good as killed.
            let _ = kill_process(id, Signal::KILL);
        }
        if root.is_some() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if found.iter().all(|id| Some(*id) == root) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The processes that carry the mark, and the children of any that was found.
#[cfg(target_os = "linux")]
fn tree(root: Option<u32>, mark: &str) -> Vec<u32> {
    let own = std::process::id();
    let mut found = Vec::new();
    let mut others = Vec::new();
    let processes = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    for id in processes.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()) {
        let folder = Path::new("/proc").join(id.to_string());
        let marked = std::fs::read(folder.join("environ")).is_ok_and(|variables| {
            let text = String::from_utf8_lossy(&variables);
            let prefix = format!("{MARK}=");
            text.split('\0')
                .any(|v| v.starts_with(&prefix) && v.contains(mark))
        });
        // The name between parentheses may hold anything; the state and the parent follow.
        let stat = std::fs::read(folder.join("stat")).unwrap_or_default();
        let stat = String::from_utf8_lossy(&stat);
        let mut fields = stat.rsplit(')').next().unwrap_or_default().split(' ');
        let (state, parent) = (fields.nth(1), fields.next().and_then(|p| p.parse().ok()));
        if id == own || matches!(state, Some("Z" | "X")) {
            continue;
        }
        if marked || Some(id) == root {
            found.push(id);
        } else if let Some(parent) = parent {
            others.push((id, parent));
        }
    }
    with_children(found, others)
}

/// Other systems do not show the variables of a process: only its parent.
#[cfg(all(unix, not(target_os = "linux")))]
fn tree(root: Option<u32>, _mark: &str) -> Vec<u32> {
    let listed = Command::new("ps").args(["-A", "-o", "pid=,ppid="]).output();
    let listed = listed.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let pairs = listed.unwrap_or_default();
    let pairs = pairs.lines().filter_map(|line| {
        let mut ids = line.split_whitespace().map(|id| id.parse().ok());
        Some((ids.next()??, ids.next()??))
    });
    with_children(root.into_iter().collect(), pairs.collect())
}

#[cfg(unix)]
fn with_children(mut found: Vec<u32>, mut others: Vec<(u32, u32)>) -> Vec<u32> {
    let mut index = 0;
    while let Some(parent) = found.get(index).copied() {
        others.retain(|(id, of)| {
            if *of == parent {
                found.push(*id);
            }
            *of != parent
        });
        index += 1;
    }
    found
}

/// Kills the command and everything it started.
#[cfg(not(unix))]
fn stop(child: &mut Child, _mark: &str) {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let taskkill = Path::new(&system).join("System32").join("taskkill.exe");
    // If it cannot run, the command itself is still killed below.
    let _ = Command::new(taskkill)
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}
