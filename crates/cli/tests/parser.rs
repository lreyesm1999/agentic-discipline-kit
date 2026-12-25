//! The parsers accept what v2's accept, with the same defaults.

use adk_assurance_plane::commands::{Command, Task, Work};
use adk_cli::control::command;
use adk_cli::parser::parser;
use std::path::PathBuf;

fn asked(line: &[&str]) -> Command {
    let matches = parser("agentic")
        .try_get_matches_from([&["agentic"], line].concat())
        .expect("a valid command");
    let (group, args) = matches.subcommand().expect("a subcommand");
    command(group, args).expect("a command that ends")
}

fn refused(program: &'static str, line: &[&str]) -> i32 {
    parser(program)
        .try_get_matches_from([&[program], line].concat())
        .expect_err("not a valid command")
        .exit_code()
}

#[test]
fn both_parsers_are_consistent() {
    for program in ["agentic", "agentic-discipline"] {
        parser(program).debug_assert();
    }
}

#[test]
fn defaults_are_those_of_v2() {
    let work = Work {
        action: "finish".into(),
        ..Work::default()
    };
    assert_eq!(asked(&["work", "finish"]), Command::Work(work));
    let task = Task {
        action: "list".into(),
        ..Task::default()
    };
    assert_eq!(asked(&["task", "list", "--json"]), Command::Task(task));
    let path = std::env::current_dir().expect("a folder");
    let adopt = Command::Adopt {
        path,
        dry_run: false,
    };
    assert_eq!(asked(&["adopt"]), adopt);
}

#[test]
fn every_way_to_write_an_option_is_read() {
    let line = [
        "work",
        "widen",
        "--task",
        "TASK-1",
        "--session-f",
        "s",
        "--path",
        "a",
        "--path=b",
        "--why",
        "both change",
    ];
    let expected = Work {
        action: "widen".into(),
        task: Some("TASK-1".into()),
        session_file: Some(PathBuf::from("s")),
        paths: vec!["a".into(), "b".into()],
        why: "both change".into(),
        ..Work::default()
    };
    assert_eq!(asked(&line), Command::Work(expected));
    let flight = Command::Preflight {
        repair: false,
        deep: false,
    };
    assert_eq!(asked(&["preflight", "--no-repair", "--fast"]), flight);
}

#[test]
fn what_v2_does_not_know_ends_with_2() {
    for line in [
        &[][..],
        &["nothing"],
        &["work"],
        &["work", "dance"],
        &["work", "finish", "--reason", "because"],
        &["task", "list", "--budget", "many"],
        &["rollback", "X"],
        &["plan", "audit"],
    ] {
        assert_eq!(refused("agentic", line), 2, "{line:?}");
    }
    assert_eq!(
        refused("agentic-discipline", &["risk", "--fail-at", "low"]),
        2
    );
    assert_eq!(refused("agentic", &["--version"]), 0);
}
