//! What a time limit ends, and what it does not.

mod scratch;

use adk_gates::process::{Ending, Run, run};
use scratch::Scratch;
use std::path::Path;
use std::time::{Duration, Instant};

fn shell(script: &str, folder: &Path, seconds: f64) -> Ending {
    let shell = if cfg!(windows) {
        ["cmd", "/c"]
    } else {
        ["sh", "-c"]
    };
    let command = [shell[0], shell[1], script].map(str::to_owned);
    run(&Run {
        command: &command,
        folder,
        seconds,
        variables: &[],
        reads_input: false,
    })
    .expect("a command that can start")
}

/// Whether a process that keeps touching `mark` still does.
#[cfg(unix)]
fn still_writes(mark: &Path) -> bool {
    let size = || std::fs::metadata(mark).map(|m| m.len()).unwrap_or_default();
    let before = size();
    assert!(before > 0, "it never ran");
    std::thread::sleep(Duration::from_millis(400));
    size() != before
}

#[cfg(target_os = "linux")]
#[test]
fn a_time_limit_ends_everything_the_command_started() {
    let scratch = Scratch::new();
    let writer = "while :; do echo x >> \"$0\"; sleep 0.05; done";
    for (name, script) in [
        ("child", format!("sh -c '{writer}' MARK & sleep 60")),
        (
            "grandchild",
            format!("sh -c \"sh -c '{}' MARK; :\"", writer.replace('$', "\\$")),
        ),
        // The command itself ends at once, and what it left keeps the pipe open.
        ("orphan", format!("sh -c '{writer}' MARK &")),
        (
            "own session",
            format!("setsid sh -c '{writer}' MARK & sleep 60"),
        ),
        (
            "no pipe",
            format!("setsid sh -c '{writer}' MARK >/dev/null 2>&1 & sleep 60"),
        ),
    ] {
        let mark = scratch.0.join(name.replace(' ', "-"));
        let script = script
            .replace("\"\\$0\"", "\\$0")
            .replace("MARK", &mark.to_string_lossy());
        let started = Instant::now();
        let ending = shell(&script, &scratch.0, 0.7);
        assert!(matches!(ending, Ending::TimedOut(_)), "{name}: {ending:?}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "{name} took long"
        );
        assert!(!still_writes(&mark), "{name} is still running");
    }
}

#[cfg(unix)]
#[test]
fn a_command_that_ends_in_time_leaves_what_it_started() {
    let scratch = Scratch::new();
    let mark = scratch.0.join("mark");
    let script = format!(
        "(for i in 1 2 3 4 5 6 7 8 9 10; do echo x >> '{}'; sleep 0.1; done) >/dev/null 2>&1 &",
        mark.display()
    );
    let ending = shell(&script, &scratch.0, 20.0);
    assert!(matches!(ending, Ending::Exited(0, _)), "{ending:?}");
    std::thread::sleep(Duration::from_millis(150));
    assert!(still_writes(&mark));
}

#[cfg(unix)]
#[test]
fn a_run_inside_another_is_found_by_both() {
    let scratch = Scratch::new();
    let command = ["sh", "-c", "echo $ADK_RUN"].map(str::to_owned);
    let ending = run(&Run {
        command: &command,
        folder: &scratch.0,
        seconds: 20.0,
        variables: &[],
        reads_input: false,
    });
    let Ok(Ending::Exited(0, output)) = ending else {
        panic!("{ending:?}");
    };
    let around = std::env::var("ADK_RUN").unwrap_or_default();
    let own = output
        .stdout
        .trim_end()
        .strip_prefix(&around)
        .expect("both marks");
    assert!(
        own.starts_with(&format!("[{}.", std::process::id())),
        "{own}"
    );
}

#[test]
fn what_was_written_before_the_limit_is_kept() {
    let scratch = Scratch::new();
    let script = if cfg!(windows) {
        "echo partial& ping -n 30 127.0.0.1 >nul"
    } else {
        "echo partial; sleep 30"
    };
    let started = Instant::now();
    let Ending::TimedOut(output) = shell(script, &scratch.0, 1.5) else {
        panic!("it ended");
    };
    assert_eq!(output.stdout, "partial\n");
    assert!(started.elapsed() < Duration::from_secs(10));
}
