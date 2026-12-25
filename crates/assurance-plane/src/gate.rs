//! `quality.run_gate` for one approved command: run it without a shell, bounded in time
//! and in the output kept.

use adk_assurance::json::{py_float_repr, py_repr};
use serde_json::Value;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How much of each stream is kept, counted in characters from the end.
const KEPT: usize = 20_000;

/// How many bytes a stream may hold before its beginning is dropped, and how many stay:
/// far more than `KEPT` characters need, whatever they are.
const HELD: usize = 2 << 20;
const TAIL: usize = 1 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct GateResult {
    pub exit_code: i64,
    /// `PASS`, `FAIL`, or `ERROR` when no verdict was reached.
    pub status: &'static str,
    pub duration_seconds: f64,
    pub stdout: String,
    pub stderr: String,
    pub error: String,
}

/// A stream collected while the command runs, readable even if it never ends.
struct Stream {
    bytes: Arc<Mutex<Vec<u8>>>,
    ended: Arc<AtomicBool>,
    /// Nobody will read more: the next output closes the pipe instead of being kept.
    closed: Arc<AtomicBool>,
}

impl Stream {
    fn collect(mut source: impl Read + Send + 'static) -> Stream {
        let stream = Stream {
            bytes: Arc::default(),
            ended: Arc::default(),
            closed: Arc::default(),
        };
        let (bytes, ended) = (stream.bytes.clone(), stream.ended.clone());
        let closed = stream.closed.clone();
        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            loop {
                match source.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(_) if closed.load(Ordering::Acquire) => break,
                    Ok(read) => {
                        if let Ok(mut bytes) = bytes.lock() {
                            bytes.extend_from_slice(&buffer[..read]);
                            if bytes.len() > HELD {
                                let excess = bytes.len() - TAIL;
                                bytes.drain(..excess);
                            }
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            ended.store(true, Ordering::Release);
        });
        stream
    }

    fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }

    fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    /// The last characters collected; `translated` reads line ends as Python's text mode.
    fn text(&self, translated: bool) -> String {
        let bytes = self.bytes.lock().map(|b| b.clone()).unwrap_or_default();
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if translated {
            text = text.replace("\r\n", "\n").replace('\r', "\n");
        }
        let excess = text.chars().count().saturating_sub(KEPT);
        text.chars().skip(excess).collect()
    }
}

#[cfg(unix)]
fn exit_code(status: ExitStatus) -> i64 {
    use std::os::unix::process::ExitStatusExt;
    // Python reports a signal as its negative number.
    status
        .code()
        .or_else(|| status.signal().map(|signal| -signal))
        .unwrap_or(1)
        .into()
}

#[cfg(not(unix))]
fn exit_code(status: ExitStatus) -> i64 {
    // Windows exit codes are unsigned, and Python reports them so.
    status.code().map_or(1, |code| i64::from(code as u32))
}

/// `str(OSError)` for a command that could not start.
#[cfg(unix)]
fn describe(error: &std::io::Error, program: &str) -> String {
    let Some(code) = error.raw_os_error() else {
        return error.to_string();
    };
    let program = py_repr(&Value::from(program));
    format!("[Errno {code}] {}: {program}", reason(error))
}

/// On Windows Python does not name the program, and Rust gives no code when it does not
/// find one.
#[cfg(not(unix))]
fn describe(error: &std::io::Error, _program: &str) -> String {
    const FILE_NOT_FOUND: i32 = 2;
    let missing = (error.kind() == std::io::ErrorKind::NotFound).then_some(FILE_NOT_FOUND);
    let Some(code) = error.raw_os_error().or(missing) else {
        return error.to_string();
    };
    let reason = reason(&std::io::Error::from_raw_os_error(code));
    let reason = reason.trim_end_matches(|c: char| c == '.' || c.is_whitespace());
    format!("[WinError {code}] {reason}")
}

/// What the system says about an error, without the code Rust appends.
fn reason(error: &std::io::Error) -> String {
    let text = error.to_string();
    text.split(" (os error")
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// Waits until the command and both its streams have ended, as `communicate` does.
fn finish(child: &mut Child, streams: [&Stream; 2], timeout: Duration) -> Option<ExitStatus> {
    let started = Instant::now();
    loop {
        let status = child.try_wait().ok().flatten();
        if status.is_some() && streams.iter().all(|stream| stream.ended()) {
            return status;
        }
        if started.elapsed() >= timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub fn run_gate(command: &[String], folder: &Path, timeout_seconds: f64) -> GateResult {
    let started = Instant::now();
    let ended = |exit_code, status, stdout, stderr, error| GateResult {
        exit_code,
        status,
        duration_seconds: (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0,
        stdout,
        stderr,
        error,
    };
    let refused = |error: String| ended(127, "ERROR", String::new(), String::new(), error);
    let Some((program, arguments)) = command.split_first() else {
        return refused("empty command".into());
    };
    let spawned = Command::new(program)
        .args(arguments)
        .current_dir(folder)
        // The input of this process may be the channel an agent speaks through.
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return refused(describe(&error, program)),
    };
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return refused("the command's output could not be read".into());
    };
    let (stdout, stderr) = (Stream::collect(stdout), Stream::collect(stderr));
    let timeout = Duration::try_from_secs_f64(timeout_seconds).unwrap_or(Duration::ZERO);
    match finish(&mut child, [&stdout, &stderr], timeout) {
        Some(status) => {
            let code = exit_code(status);
            let verdict = if code == 0 { "PASS" } else { "FAIL" };
            ended(
                code,
                verdict,
                stdout.text(true),
                stderr.text(true),
                String::new(),
            )
        }
        None => {
            // Already gone is as good as killed; `wait` then reaps it either way.
            let _ = child.kill();
            let _ = child.wait();
            // What the command left running may go on writing for ever.
            stdout.close();
            stderr.close();
            let error = format!(
                "gate timed out after {} seconds",
                py_float_repr(timeout_seconds)
            );
            ended(124, "ERROR", stdout.text(false), stderr.text(false), error)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str, seconds: f64) -> GateResult {
        let command = ["sh", "-c", script].map(str::to_owned);
        run_gate(&command, Path::new("/"), seconds)
    }

    #[test]
    fn a_verdict_is_the_exit_code() {
        let passed = shell("printf 'a\\r\\nb\\r'; printf e >&2", 10.0);
        assert_eq!((passed.exit_code, passed.status), (0, "PASS"));
        assert_eq!(
            (passed.stdout.as_str(), passed.stderr.as_str()),
            ("a\nb\n", "e")
        );
        assert_eq!(shell("exit 3", 10.0).exit_code, 3);
        assert_eq!(shell("kill -9 $$", 10.0).exit_code, -9);
    }

    #[test]
    fn output_is_kept_from_the_end() {
        let long = shell("head -c 30000 /dev/zero | tr '\\0' x; printf é", 10.0);
        assert_eq!(long.stdout.chars().count(), KEPT);
        assert!(long.stdout.ends_with('é'));
    }

    #[test]
    fn a_hung_command_is_stopped_even_when_a_child_keeps_the_pipe() {
        let started = Instant::now();
        let hung = shell("printf partial; sleep 20 & sleep 20", 1.5);
        let waited = started.elapsed().as_secs_f64();
        assert_eq!((hung.exit_code, hung.status), (124, "ERROR"));
        assert_eq!(hung.stdout, "partial");
        assert!((hung.duration_seconds - waited).abs() < 0.5, "{hung:?}");
        assert_eq!(hung.error, "gate timed out after 1.5 seconds");
        assert!(started.elapsed() < Duration::from_secs(12));
    }

    #[test]
    fn a_stream_holds_the_end_of_what_was_written() {
        let stream = Stream::collect(std::io::repeat(b'x').take(5 << 20).chain(&b"\r\nend"[..]));
        while !stream.ended() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let held = stream.bytes.lock().expect("bytes").len();
        assert!((TAIL..=HELD).contains(&held), "{held}");
        let text = stream.text(true);
        assert_eq!(text.chars().count(), KEPT);
        assert!(text.ends_with("x\nend"));
    }

    /// A writer that outlives the command is cut off at its next output, not collected.
    #[test]
    fn a_closed_stream_stops_at_the_next_output() {
        let stream = Stream::collect(std::io::repeat(b'x'));
        stream.close();
        let started = Instant::now();
        while !stream.ended() {
            assert!(started.elapsed() < Duration::from_secs(10), "still reading");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_writer_left_running_after_the_limit_loses_its_pipe() {
        let mark = std::env::temp_dir().join(format!("adk-gate-writer-{}", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        let script = format!(
            "(trap '' PIPE; while echo x; do sleep 0.05; done; echo gone > '{}') 2>/dev/null & sleep 20",
            mark.display()
        );
        assert_eq!(shell(&script, 0.5).status, "ERROR");
        let started = Instant::now();
        while !mark.exists() {
            assert!(started.elapsed() < Duration::from_secs(10), "still writing");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::fs::remove_file(&mark).expect("the mark of the writer");
    }

    #[test]
    fn a_missing_program_is_an_error_not_a_failure() {
        let missing = run_gate(&["adk-no-such-program".into()], Path::new("/"), 1.0);
        assert_eq!((missing.exit_code, missing.status), (127, "ERROR"));
        assert_eq!(
            missing.error,
            "[Errno 2] No such file or directory: 'adk-no-such-program'"
        );
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    fn run(command: &[&str]) -> GateResult {
        let command: Vec<String> = command.iter().map(|part| part.to_string()).collect();
        run_gate(&command, Path::new("C:\\"), 20.0)
    }

    #[test]
    fn exit_codes_are_unsigned() {
        assert_eq!(run(&["cmd", "/c", "exit 3"]).exit_code, 3);
        assert_eq!(run(&["cmd", "/c", "exit -1"]).exit_code, 4_294_967_295);
    }

    #[test]
    fn a_program_that_cannot_start_is_named_by_the_system_error() {
        let missing = run(&["adk-no-such-program"]);
        assert_eq!((missing.exit_code, missing.status), (127, "ERROR"));
        assert!(missing.error.starts_with("[WinError 2] "), "{missing:?}");
        assert!(!missing.error.ends_with('.'), "{missing:?}");
    }
}
