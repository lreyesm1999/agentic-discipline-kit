//! What Python does otherwise or cannot show: see the deliberate differences in `lib.rs`.

mod scratch;

use adk_gates::evidence::verify_ledger;
use adk_gates::files::{load_json, write_text};
use adk_gates::git::{changed_files, diff, run_git};
use adk_gates::integrity::{audit_diff, protected_changes};
use adk_gates::json::Json;
use adk_gates::pattern::{IGNORECASE, Pattern, characters};
use adk_gates::quality::extract_metrics;
use adk_gates::verifier::executor::execute_verifier;
use adk_gates::verifier::registry::register_verifier;
use adk_gates::{GateError, Result};
use scratch::Scratch;
use serde_json::{Value, json};
use std::path::PathBuf;

fn write(scratch: &Scratch, name: &str, content: &str) -> PathBuf {
    let path = scratch.0.join(name);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("folders");
    std::fs::write(&path, content).expect("file");
    path
}

/// These contracts are valid, and the schemas are not what is tested here.
fn valid(_: &Value, _: &str) -> Result<Vec<String>> {
    Ok(Vec::new())
}

fn contract(command: Value) -> String {
    json!({
        "schema_version": "1", "id": "VER-A", "command": command, "timeout_seconds": 20,
        "working_directory": ".", "expected_exit_code": 0, "persistence": "durable",
        "sensitivity": {"method": "none", "status": "UNPROVEN"},
    })
    .to_string()
}

#[test]
fn documents_that_would_change_are_refused() {
    let scratch = Scratch::new();
    for text in [
        r#"{"a": NaN}"#,
        r#"{"a": [1e999]}"#,
        r#"{"a": 18446744073709551616}"#,
        r#"{"a": "\ud800"}"#,
    ] {
        let path = write(&scratch, "d.json", text);
        let refused = load_json(&path, "thing").expect_err(text);
        assert!(
            refused
                .message()
                .starts_with("thing holds a number or a character")
        );
        let refused = verify_ledger(&path, false).expect_err(text);
        assert!(refused.message().starts_with("evidence line 1 holds"));
    }
    let path = write(
        &scratch,
        "d.json",
        r#"{"a": 18446744073709551615, "b": -1.5}"#,
    );
    let read = load_json(&path, "thing").expect("kept as it is");
    assert_eq!(read, json!({"a": u64::MAX, "b": -1.5}));
}

#[test]
fn metrics_keep_numbers_of_any_size() {
    let parser = json!({"type": "json", "metrics": {"m": "a", "n": "b"}});
    let text = r#"{"a": 340282366920938463463374607431768211456, "b": "\ud800"}"#;
    let metrics = extract_metrics(text, Some(&parser)).expect("metrics");
    let digits = "340282366920938463463374607431768211456".to_owned();
    assert_eq!(metrics[0].1, Json::Big(digits));
    assert_eq!(metrics[1].1, Json::from("\u{fffd}"));
}

#[test]
fn a_pattern_that_names_a_character_is_refused() {
    let refused = Pattern::new(r"a\N{EM DASH}", 0).expect_err("not supported");
    assert!(refused.contains("'EM DASH'"), "{refused}");
    let deep = format!("{}{}", "(".repeat(5000), ")".repeat(5000));
    let refused = Pattern::new(&deep, 0).expect_err("too deep");
    assert!(
        refused.starts_with("pattern is nested too deeply"),
        "{refused}"
    );
}

#[test]
fn a_long_text_does_not_exhaust_the_stack() {
    let text = characters(&"ab".repeat(200_000));
    let pattern = Pattern::new("(?:a|b)*c", IGNORECASE).expect("pattern");
    assert!(pattern.match_start(&text).is_none());
    let pattern = Pattern::new("(?:(a)|b)*", 0).expect("pattern");
    let found = pattern.match_start(&text).expect("all of it");
    assert_eq!(
        (found.end(), found.span(1)),
        (400_000, Some((399_998, 399_999)))
    );
}

#[test]
fn a_file_is_replaced_whole_and_keeps_its_mode() {
    let scratch = Scratch::new();
    let path = write(&scratch, "f.json", "old");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let mode = std::fs::Permissions::from_mode(0o640);
        std::fs::set_permissions(&path, mode).expect("mode");
        let before = std::fs::metadata(&path).expect("before").ino();
        write_text(&path, "new\n").expect("written");
        let after = std::fs::metadata(&path).expect("after");
        assert_ne!(after.ino(), before, "it was rewritten in place");
        assert_eq!(after.mode() & 0o777, 0o640);
    }
    write_text(&path, "new\n").expect("written");
    let end = if cfg!(windows) { "\r\n" } else { "\n" };
    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        format!("new{end}")
    );
    let left = std::fs::read_dir(&scratch.0).expect("folder").count();
    assert_eq!(left, 1, "a temporary file stayed");
}

#[test]
fn a_verifier_that_cannot_be_registered_leaves_nothing() {
    let scratch = Scratch::new();
    write(&scratch, "pkg/verifier.json", &contract(json!("x")));
    let registry = write(&scratch, ".agentic/verification/registry.json", "[]");
    let package = scratch.0.join("pkg");
    let register = || register_verifier(&package, &scratch.0, &valid);
    let refused = register().expect_err("the registry is broken");
    assert_eq!(refused.message(), "verifier registry must be a JSON object");
    let generated = scratch.0.join(".agentic/verification/generated");
    let left = || std::fs::read_dir(&generated).expect("folder").count();
    assert_eq!(left(), 0);
    std::fs::remove_file(registry).expect("repaired");
    register().expect("registered");
    assert_eq!(left(), 1);
    let refused = register().expect_err("twice");
    assert_eq!(refused.message(), "verifier already registered: VER-A");
}

#[cfg(unix)]
#[test]
fn a_verifier_with_a_dangling_link_leaves_nothing() {
    let scratch = Scratch::new();
    write(&scratch, "pkg/verifier.json", &contract(json!("x")));
    std::os::unix::fs::symlink("gone", scratch.0.join("pkg/link")).expect("link");
    let refused = register_verifier(&scratch.0.join("pkg"), &scratch.0, &valid);
    let refused = refused.expect_err("the link leads nowhere");
    assert!(refused.message().starts_with("[('"), "{refused}");
    assert!(
        refused.message().contains("No such file or directory"),
        "{refused}"
    );
    let generated = scratch.0.join(".agentic/verification/generated");
    assert_eq!(std::fs::read_dir(generated).expect("folder").count(), 0);
}

#[test]
fn a_project_is_not_copied_into_itself() {
    let scratch = Scratch::new();
    write(&scratch, "verifier.json", &contract(json!("x")));
    let refused = register_verifier(&scratch.0, &scratch.0, &valid);
    let Err(GateError::Agentic(message)) = refused else {
        panic!("{refused:?}");
    };
    assert!(
        message.starts_with("a verifier package cannot contain"),
        "{message}"
    );
    assert!(!scratch.0.join(".agentic").exists());
}

/// Python would answer that `python` is there whatever `PATH` holds. Here it is looked for,
/// and the result says what ran the verifier.
#[test]
fn a_verifier_is_blocked_when_its_program_is_missing() {
    let scratch = Scratch::new();
    write(
        &scratch,
        "pkg/verifier.json",
        &contract(json!(["./python", "run.py"])),
    );
    register_verifier(&scratch.0.join("pkg"), &scratch.0, &valid).expect("registered");
    let result = execute_verifier(&scratch.0, "VER-A", &valid).expect("a result");
    assert_eq!(result["status"], "BLOCKED");
    assert_eq!(
        result["observations"]["missing_commands"],
        json!(["./python"])
    );
    assert_eq!(
        result["toolchain"],
        json!({"agentic-discipline": env!("CARGO_PKG_VERSION")})
    );
    assert!(!scratch.0.join("artifacts").exists(), "nothing was proven");
}

/// Git would take it for an option, and this one writes a file.
#[test]
fn a_base_that_starts_with_a_dash_is_refused() {
    let scratch = Scratch::new();
    let folder = Some(scratch.0.as_path());
    let refused = "--output=stolen is not a revision";
    let listed = changed_files("--output=stolen", folder).expect_err("files");
    assert_eq!(listed.message(), refused);
    let shown = diff("--output=stolen", folder).expect_err("diff");
    assert_eq!(shown.message(), refused);
}

#[test]
fn no_name_and_no_setting_hides_a_changed_file() {
    let scratch = Scratch::new();
    let folder = Some(scratch.0.as_path());
    let git = |arguments: &[&str]| run_git(arguments, folder).expect("git");
    git(&["init", "-q"]);
    for (name, value) in [
        ("user.name", "t"),
        ("user.email", "t@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
        ("core.quotePath", "true"),
        ("diff.noprefix", "true"),
        ("diff.renames", "true"),
    ] {
        git(&["config", name, value]);
    }
    for name in ["specs", "tests"] {
        std::fs::create_dir(scratch.0.join(name)).expect("a folder");
    }
    write(&scratch, "specs/moved.md", &"the same words\n".repeat(9));
    write(&scratch, "tests/with space.py", "assert True\n");
    git(&["add", "-A"]);
    git(&["commit", "-qm", "first"]);
    std::fs::rename(scratch.0.join("specs/moved.md"), scratch.0.join("moved.md")).expect("moved");
    write(&scratch, "specs/ñ.md", "new\n");
    write(&scratch, "tests/with space.py", "pass\n");
    git(&["add", "-A"]);

    let mut changed = changed_files("HEAD", folder).expect("files");
    changed.sort();
    let names = [
        "moved.md",
        "specs/moved.md",
        "specs/ñ.md",
        "tests/with space.py",
    ];
    assert_eq!(changed, names);
    assert_eq!(
        protected_changes(&changed),
        ["specs/moved.md", "specs/ñ.md"]
    );
    let findings = audit_diff(&diff("HEAD", folder).expect("a diff"));
    let findings: Vec<_> = findings
        .iter()
        .map(|finding| (finding.file.as_deref(), finding.pattern))
        .collect();
    assert_eq!(
        findings,
        [(Some("tests/with space.py"), "assertion_removed")]
    );
}
