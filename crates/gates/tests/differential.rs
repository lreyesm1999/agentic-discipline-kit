//! Every subcommand over the same projects as Python: the exit code, the output and the
//! files left behind.
//!
//! Commands use the working folder of the process, so this file holds one test.

mod common;

use adk_gates::command::{self, Answer};
use adk_gates::evolution::register_lifecycle;
use adk_gates::risk::Level;
use adk_gates::{GateError, Result};
use common::{Differences, Oracle, Rng, cases, rng};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What to do to a project, in order.
#[derive(Debug, Clone)]
enum Act {
    Write(String, String),
    Remove(String),
    Commit,
    Link(String, String),
    Run(Vec<String>),
}

fn run(line: &[&str]) -> Act {
    Act::Run(line.iter().map(|part| (*part).to_owned()).collect())
}

fn write(path: &str, content: impl Into<String>) -> Act {
    Act::Write(path.to_owned(), content.into())
}

struct Bench {
    oracle: Oracle,
    folder: PathBuf,
}

/// The value of an option, as `argparse` would find it.
fn option<'a>(arguments: &'a [String], name: &str) -> Option<&'a str> {
    let joined = |argument: &'a String| argument.strip_prefix(name)?.strip_prefix('=');
    if let Some(value) = arguments.iter().find_map(joined) {
        return Some(value);
    }
    let index = arguments.iter().position(|argument| argument == name)?;
    arguments.get(index + 1).map(String::as_str)
}

impl Bench {
    fn rust(&self, arguments: &[String]) -> Answer {
        let validate = |data: &Value, name: &str| -> Result<Vec<String>> {
            let request = json!({"op": "schema", "data": data, "name": name});
            let errors = self.oracle.ask(&request)["errors"].clone();
            Ok(serde_json::from_value(errors).expect("errors"))
        };
        let of = |name: &str| option(arguments, name);
        let has = |name: &str| arguments.iter().any(|argument| argument == name);
        let base = of("--base-ref").unwrap_or("HEAD~1");
        let root = of("--project-root").unwrap_or(".");
        let ledger = of("--ledger").unwrap_or("artifacts/evidence-ledger.jsonl");
        let number = |name: &str| of(name).map(|n| n.parse::<f64>().expect("a number"));
        let last = arguments.last().map(String::as_str);
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        match words[..] {
            ["crap", ..] => command::crap(
                number("--complexity").expect("given"),
                number("--coverage").expect("given"),
                number("--max").unwrap_or(8.0),
            ),
            ["compile-acceptance", "--input", input, "--output", output] => {
                command::compile_acceptance(input, output, &validate)
            }
            ["graph-check", "--graph", graph, ..] => {
                command::graph_check(graph, has("--check-paths"), has("--complete"), &validate)
            }
            ["risk", ..] => {
                let limit = of("--fail-at").and_then(Level::parse);
                command::risk(base, of("--weights"), limit)
            }
            ["integrity", ..] => command::integrity(base, &validate),
            ["protected", ..] => command::protected(base),
            ["quality", "--config", config, ..] => {
                let folder = std::env::current_dir().expect("folder");
                let request = json!({"op": "quality_config", "cwd": folder, "path": config});
                let read = self.oracle.ask(&request);
                if let Some(error) = read["error"].as_str() {
                    return command::failed(&GateError::Agentic(error.to_owned()));
                }
                command::quality(&read["config"], config, of("--artifacts"))
            }
            ["evidence", ..] => command::evidence(
                ledger,
                of("--artifact").expect("given"),
                of("--tool").expect("given"),
                of("--executed-command").expect("given"),
                of("--exit-code")
                    .and_then(|c| c.parse().ok())
                    .expect("given"),
            ),
            ["evidence-verify", ..] => command::evidence_verify(ledger, has("--check-artifacts")),
            ["verify", "--project-root", root] => command::verify(root, None, &validate),
            ["verify", "--project-root", root, id] => command::verify(root, Some(id), &validate),
            ["verifier", "list", ..] => command::verifier_list(root, &validate),
            ["verifier", "inspect", ..] => {
                command::verifier_inspect(root, last.expect("given"), &validate)
            }
            ["verifier", "validate", "--path", path] => {
                command::verifier_validate(".", None, Some(path), &validate)
            }
            ["verifier", "validate"] => command::verifier_validate(".", None, None, &validate),
            ["verifier", "validate", ..] => command::verifier_validate(root, last, None, &validate),
            ["verifier", "register", ..] => {
                command::verifier_register(root, last.expect("given"), &validate)
            }
            ["verifier", "protect", ..] => {
                command::verifier_protect(root, last.expect("given"), &validate)
            }
            // No subcommand reaches this one.
            ["register-lifecycle", item] => {
                let item = serde_json::from_str(item).expect("item");
                let done = register_lifecycle(Path::new("."), &item, &validate);
                Answer {
                    code: if done.is_ok() { 0 } else { 2 },
                    stdout: String::new(),
                    stderr: done
                        .map_or_else(|error| error.message().to_owned(), |()| String::new()),
                }
            }
            ["hygiene", ..] => command::hygiene(root, of("--base-ref"), &validate),
            _ => panic!("no such command: {words:?}"),
        }
    }

    fn python(&self, arguments: &[String]) -> Answer {
        let mut request = json!({"op": "cli", "cwd": self.folder, "argv": arguments});
        if arguments[0] == "register-lifecycle" {
            let item: Value = serde_json::from_str(&arguments[1]).expect("item");
            request = json!({"op": "lifecycle", "cwd": self.folder, "item": item});
        }
        let answer = self.oracle.ask(&request);
        let text = |key: &str| answer[key].as_str().unwrap_or_default().to_owned();
        Answer {
            code: answer["code"].as_i64().expect("code") as i32,
            stdout: text("stdout"),
            // A traceback here is its last line there.
            stderr: format!("{}{}", text("stderr"), text("crash")),
        }
    }

    fn git(&self, arguments: &[&str]) {
        let output = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
            .args(arguments)
            .current_dir(&self.folder)
            .output()
            .expect("git");
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
    }

    /// Plays the acts from an empty folder and answers what was seen after each command.
    fn play(&self, acts: &[Act], answer: &dyn Fn(&[String]) -> Answer) -> Vec<Seen> {
        std::env::set_current_dir(std::env::temp_dir()).expect("leave");
        if self.folder.exists() {
            std::fs::remove_dir_all(&self.folder).expect("empty");
        }
        std::fs::create_dir_all(&self.folder).expect("folder");
        std::env::set_current_dir(&self.folder).expect("enter");
        let mut seen = Vec::new();
        for act in acts {
            match act {
                Act::Write(path, content) => {
                    let refused = |c: char| c < ' ' || r#"<>:"|?*"#.contains(c);
                    if cfg!(windows) && path.contains(refused) {
                        // Windows has no file with such a name.
                        continue;
                    }
                    let path = self.folder.join(path);
                    std::fs::create_dir_all(path.parent().expect("parent")).expect("folders");
                    std::fs::write(&path, bytes(content)).expect("file");
                    if content.starts_with("#!") {
                        make_program(&path);
                    }
                }
                Act::Remove(path) => {
                    let path = self.folder.join(path);
                    if path.is_dir() {
                        std::fs::remove_dir_all(&path).expect("removed");
                    } else if path.exists() {
                        std::fs::remove_file(&path).expect("removed");
                    }
                }
                Act::Commit => {
                    if !self.folder.join(".git").exists() {
                        self.git(&["init", "-q"]);
                    }
                    self.git(&["add", "-A", "-f"]);
                    self.git(&["commit", "-q", "--allow-empty", "-m", "c"]);
                }
                Act::Link(target, path) => link(target, &self.folder.join(path)),
                Act::Run(arguments) => {
                    let mut answer = answer(arguments);
                    answer.stdout = scrubbed(&answer.stdout);
                    if cfg!(windows) {
                        // Whether long paths are allowed there decides how Python names it.
                        answer.stdout = answer.stdout.replace(
                            "[Errno 2] No such file or directory: 'nnnnnnnn",
                            "[Errno 22] Invalid argument: 'nnnnnnnn",
                        );
                    }
                    seen.push(Seen {
                        command: arguments.join(" "),
                        answer,
                        files: files(&self.folder),
                    });
                }
            }
        }
        seen
    }

    fn compare(&self, acts: &[Act], differences: &mut Differences) -> Vec<Seen> {
        let python = self.play(acts, &|arguments| self.python(arguments));
        let rust = self.play(acts, &|arguments| self.rust(arguments));
        assert_eq!(python.len(), rust.len());
        for (python, rust) in python.iter().zip(&rust) {
            let what = format!("{}\nafter {acts:?}", python.command);
            // Python passed when git did not know the base, without having looked at anything.
            let unknown = python.command.starts_with("hygiene ")
                && rust.answer.code == 2
                && ["fatal: ", "error: ", "usage: git"]
                    .iter()
                    .any(|words| rust.answer.stdout.contains(words));
            if !unknown {
                differences.compare(&what, &python.answer, &rust.answer);
            }
            differences.compare(&format!("files of {what}"), &python.files, &rust.files);
        }
        self.compare_ledgers(differences);
        rust
    }

    /// Both read, and extend, what the other recorded in the folder left by the last play.
    fn compare_ledgers(&self, differences: &mut Differences) {
        let ledger = "artifacts/evidence-ledger.jsonl";
        if !self.folder.join(ledger).is_file() {
            return;
        }
        let of = |line: &[&str]| line.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
        let verify = of(&["evidence-verify", "--check-artifacts"]);
        let append = of(&[
            "evidence",
            "--artifact",
            ledger,
            "--tool",
            "é",
            "--executed-command",
            "c",
            "--exit-code",
            "0",
        ]);
        for round in 0..3 {
            let (python, rust) = (self.python(&verify), self.rust(&verify));
            differences.compare(&format!("a shared ledger, round {round}"), &python, &rust);
            match round {
                0 => drop(self.python(&append)),
                _ => drop(self.rust(&append)),
            }
        }
    }
}

/// The bytes of a text in which U+FFFF stands for one that is not UTF-8, and U+FFFE for the
/// beginning of a character that never ends.
fn bytes(content: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    for character in content.chars() {
        match character {
            '\u{ffff}' => bytes.push(0xff),
            '\u{fffe}' => bytes.extend([0xe2, 0x82]),
            _ => bytes.extend(character.to_string().bytes()),
        }
    }
    bytes
}

#[cfg(unix)]
fn link(target: &str, path: &Path) {
    std::os::unix::fs::symlink(target, path).expect("link");
}

#[cfg(not(unix))]
fn link(target: &str, path: &Path) {
    std::os::windows::fs::symlink_file(target, path).expect("link");
}

#[cfg(unix)]
fn make_program(path: &Path) {
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(path, mode).expect("mode");
}

#[cfg(not(unix))]
fn make_program(_path: &Path) {}

#[derive(Debug)]
struct Seen {
    command: String,
    answer: Answer,
    files: BTreeMap<String, String>,
}

/// The text without what no two runs share: times, and hashes of what holds times.
fn scrubbed(text: &str) -> String {
    const VOLATILE: [&str; 12] = [
        "timestamp_utc",
        "started_at",
        "finished_at",
        "last_validation",
        "duration_seconds",
        "record_sha256",
        "previous_record_sha256",
        "head_sha256",
        "result",
        "python",
        "agentic-discipline",
        "of_verifier",
    ];
    let mut lines = Vec::new();
    for line in text.split('\n') {
        // The artefact of a verifier's record is a result, which holds times.
        let mut line = if line.contains(r#""tool": "verifier:"#) {
            line.replace("artifact_sha256", "of_verifier")
        } else {
            line.to_owned()
        };
        for key in VOLATILE {
            let marker = format!("\"{key}\": ");
            let Some(start) = line.find(&marker).map(|index| index + marker.len()) else {
                continue;
            };
            let value = &line[start..];
            let length = match value.strip_prefix('"') {
                Some(quoted) => quoted.find('"').map_or(value.len(), |end| end + 2),
                None => value.find([',', '}']).unwrap_or(value.len()),
            };
            if !value.starts_with("null") {
                line.replace_range(start..start + length, "<any>");
            }
        }
        let line = line.replace("\"agentic-discipline\": <any>", "\"python\": <any>");
        lines.push(line);
    }
    lines.join("\n")
}

fn files(folder: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, folder: &Path, found: &mut BTreeMap<String, String>) {
        for entry in std::fs::read_dir(folder).expect("folder") {
            let path = entry.expect("entry").path();
            let name = path.strip_prefix(root).expect("inside").to_string_lossy();
            if name == ".git" {
                continue;
            }
            let about = std::fs::symlink_metadata(&path).expect("metadata");
            let name = format!("{name} {}", mode(&about));
            if about.is_dir() {
                found.insert(name, "folder".to_owned());
                walk(root, &path, found);
            } else if about.is_symlink() {
                let target = std::fs::read_link(&path).expect("target");
                found.insert(name, format!("link to {}", target.display()));
            } else {
                let bytes = std::fs::read(&path).expect("file");
                found.insert(name, scrubbed(&String::from_utf8_lossy(&bytes)));
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(folder, folder, &mut found);
    found
}

#[cfg(unix)]
fn mode(about: &std::fs::Metadata) -> u32 {
    std::os::unix::fs::PermissionsExt::mode(&about.permissions())
}

#[cfg(not(unix))]
fn mode(about: &std::fs::Metadata) -> bool {
    about.permissions().readonly()
}

const FILES: [&str; 18] = [
    "tests/test_a.py",
    "tests/test_b.py",
    "pkg/tests/t.js",
    "src/a.py",
    "src/b.py",
    "pyproject.toml",
    ".github/workflows/ci.yml",
    ".agentic/config/q.json",
    "docs/v2/evidence/log.txt",
    "specs/s.md",
    "AGENTS.md",
    "é/tests/a.py",
    "specs/ñ.md",
    "debug_tool.py",
    "src/Migration_Helper.py",
    "with space.txt",
    "src/debug_\"q\".py",
    "api/payment_schema.sql",
];

const LINES: [&str; 45] = [
    "def foo():",
    "class Baz:",
    "def bar(x):",
    "function qux() {",
    "def test_a():",
    "def test_b():",
    "    assert foo(1) == 1",
    "    assert Baz()",
    "    assert bar (2) and foo(1)",
    "    assert other()",
    "    expect(qux()).toBe(1)",
    "    pytest.skip('x')",
    "  test.skip('a')",
    "x = 1  # type: ignore",
    "# pragma: no cover",
    "try:",
    "except Exception: pass",
    "except ValueError:",
    "    return None",
    "    fallback()",
    "    use_cache()",
    "\"command\": \"true\",",
    "\"command\": [\"echo\", \"x\"]",
    "fail_under = 80",
    "coverage: 7٣",
    "if: false",
    "continue-on-error: true",
    "run: pytest",
    "command: x",
    "password = 1",
    "DROP TABLE x",
    "async lock",
    "deploy",
    "sha = HASH",
    "é ünï İ",
    "",
    " ",
    "\t",
    "a\u{2028}b",
    "a\u{0c}b",
    "a\rb",
    "++ b/tests/x.py",
    "-- a/x",
    "// eslint-disable",
    "\u{ffff}def foo(): \u{fffe}",
];

fn content(rng: &mut Rng) -> String {
    let mut text = String::new();
    for _ in 0..rng.below(9) {
        text.push_str(rng.pick(&LINES));
        text.push_str(rng.pick(&["\n", "\n", "\n", "\n", "\r\n"]));
    }
    if rng.once_in(6) {
        text.push_str("no newline at the end");
    }
    text
}

fn lifecycle(rng: &mut Rng) -> String {
    if rng.once_in(6) {
        return (*rng.pick(&["{", "[]", "{\"schema_version\": \"2\"}", "", "{\"a\": 1,}"]))
            .to_owned();
    }
    let items = (0..rng.below(4)).map(|index| {
        let states = ["KEEP", "DEPRECATE", "REMOVE", "TEMPORARY", "BOGUS"];
        let known = if rng.once_in(5) { 5 } else { 4 };
        let state = rng.below(known);
        let mut item = json!({
            "id": format!("ID-{index}é"),
            "path": rng.pick(&["src/a.py", "gone.py", "src", "../x"]),
            "state": states[state],
        });
        if rng.once_in(2) {
            item["removal_condition"] = json!(rng.pick(&["", "later"]));
        }
        item
    });
    let artifacts: Vec<Value> = items.collect();
    json!({"schema_version": "1", "artifacts": artifacts}).to_string()
}

fn weights(rng: &mut Rng) -> String {
    let names = [
        "auth",
        "money",
        "migration",
        "public_api",
        "concurrency",
        "security",
        "architecture",
        "infra",
        "destructive",
        "crypto",
    ];
    let mut weights = json!({});
    for name in names {
        weights[name] = json!(rng.below(20));
    }
    if rng.once_in(2) {
        let odd = [
            json!(true),
            json!(-1),
            json!(1.0),
            json!("5"),
            json!(u64::MAX),
            json!(null),
        ];
        weights[*rng.pick(&names)] = rng.pick(&odd).clone();
    }
    weights.to_string()
}

/// A repository, a change to it, and every command that reads the change.
fn change(rng: &mut Rng) -> Vec<Act> {
    let mut acts = Vec::new();
    for path in FILES {
        if !rng.once_in(3) {
            acts.push(write(path, content(rng)));
        }
    }
    if rng.once_in(3) {
        let path = rng.pick(&[
            "config/risk-weights.json",
            ".agentic/config/risk-weights.json",
        ]);
        acts.push(write(path, weights(rng)));
    }
    acts.push(Act::Commit);
    for path in FILES {
        match rng.below(6) {
            0 | 1 => acts.push(write(path, content(rng))),
            2 => acts.push(Act::Remove(path.to_owned())),
            _ => {}
        }
        if rng.once_in(12) {
            acts.push(Act::Commit);
        }
    }
    if rng.once_in(2) {
        acts.push(write(".agentic/evolution/lifecycle.json", lifecycle(rng)));
    }
    if rng.once_in(3) {
        for id in ["ID-1é", "ID-1é", "new"] {
            let mut item = json!({"id": id, "path": "src/a.py", "state": "KEEP", "é": [1.0, {}]});
            if rng.once_in(5) {
                item.as_object_mut().expect("item").remove("state");
            }
            acts.push(run(&["register-lifecycle", &item.to_string()]));
        }
    }
    let base = *rng.pick(&["HEAD", "HEAD", "HEAD", "HEAD~1", "nope", ""]);
    acts.push(run(&["integrity", "--base-ref", base]));
    acts.push(run(&["protected", "--base-ref", base]));
    acts.push(run(&["hygiene", "--base-ref", base]));
    acts.push(run(&["risk", "--base-ref", base]));
    let level = rng.pick(&["LOW", "STANDARD", "HIGH", "CRITICAL"]);
    acts.push(run(&["risk", "--base-ref", base, "--fail-at", level]));
    acts.push(write("w.json", weights(rng)));
    acts.push(run(&["risk", "--base-ref", base, "--weights", "./w.json"]));
    acts
}

fn odd_changes() -> Vec<Vec<Act>> {
    let everywhere = |base: &[&str]| {
        ["integrity", "protected", "hygiene", "risk"].map(|command| {
            let mut line = vec![command];
            line.extend(base);
            run(&line)
        })
    };
    let mut outside = everywhere(&[]).to_vec();
    outside.extend([
        run(&["hygiene"]),
        run(&["hygiene", "--project-root", "missing"]),
        run(&["hygiene", "--project-root", "missing", "--base-ref", "HEAD"]),
        write("file", "x"),
        run(&["hygiene", "--project-root", "file", "--base-ref", "HEAD"]),
        write(".agentic/evolution/lifecycle.json", "{\"a\": \"\\ud800\"}"),
        Act::Remove(".agentic".to_owned()),
        write(".agentic", "a file"),
        run(&["hygiene"]),
    ]);
    // The commands before the lifecycle was replaced do not read it: half a pair is a
    // deliberate difference.
    let weights = vec![
        write("a", "1"),
        Act::Commit,
        run(&["risk", "--base-ref", "HEAD", "--weights", "gone.json"]),
        run(&["risk", "--base-ref", "HEAD", "--weights", ""]),
        run(&["risk", "--base-ref", "HEAD", "--weights", "."]),
        write("w.json", "\u{feff}{}"),
        run(&["risk", "--base-ref", "HEAD", "--weights", "w.json"]),
        write("w.json", "[1]"),
        run(&["risk", "--base-ref", "HEAD", "--weights", "w.json"]),
        write(
            "w.json",
            "{\"auth\": 100000000000000000000000000000000000000000000}",
        ),
        run(&["risk", "--base-ref", "HEAD", "--weights", "w.json"]),
    ];
    let mut wide = vec![write("a", "1"), Act::Commit];
    wide.extend((0..12).map(|index| write(&format!("f{index}"), "x")));
    wide.extend([Act::Commit, run(&["risk"])]);
    vec![outside, weights, wide]
}

/// Files that are not UTF-8, wherever a command reads one.
fn undecodable() -> Vec<Act> {
    let mut acts = vec![write("a.txt", "x"), Act::Commit];
    for bad in [
        "\u{ffff}",
        "{\"a\": \"é\u{fffe}\"}",
        "\u{fffe}",
        "ab\n\u{ffff}\u{ffff}",
    ] {
        acts.extend([
            write("bad", bad),
            write(".agentic/evolution/lifecycle.json", bad),
            write(".agentic/verification/registry.json", bad),
            write("pkg/verifier.json", bad),
            run(&["compile-acceptance", "--input", "bad", "--output", "o"]),
            run(&["graph-check", "--graph", "bad"]),
            run(&["risk", "--base-ref", "HEAD", "--weights", "bad"]),
            run(&["integrity", "--base-ref", "HEAD"]),
            run(&["hygiene", "--base-ref", "HEAD"]),
            run(&["hygiene"]),
            run(&["evidence-verify", "--ledger", "bad"]),
            run(&["evidence-verify", "--ledger", "bad", "--check-artifacts"]),
            run(&[
                "evidence",
                "--ledger",
                "bad",
                "--artifact",
                "a.txt",
                "--tool",
                "t",
                "--executed-command",
                "c",
                "--exit-code",
                "0",
            ]),
            run(&["verifier", "list"]),
            run(&["verifier", "validate"]),
            run(&["verifier", "validate", "--path", "pkg/verifier.json"]),
            run(&["verifier", "register", "--project-root", ".", "pkg"]),
            run(&["verify", "--project-root", "."]),
        ]);
    }
    acts
}

fn crap(rng: &mut Rng) -> Vec<Act> {
    let numbers = [
        "1", "2", "5", "10", "0", "-3", "0.03125", "2.675", "33.333", "50", "99.95", "100", "120",
        "nan", "inf", "-inf", "1e200", "1e-7", "1e16", "7.5",
    ];
    let number = |rng: &mut Rng| match rng.below(3) {
        0 => format!("{}", rng.below(100_000) as f64 / 997.0),
        _ => (*rng.pick(&numbers)).to_owned(),
    };
    let mut line = vec!["crap".to_owned()];
    line.push(format!("--complexity={}", number(rng)));
    line.push(format!("--coverage={}", number(rng)));
    if rng.once_in(2) {
        line.push(format!("--max={}", number(rng)));
    }
    vec![Act::Run(line)]
}

const FEATURE: [&str; 46] = [
    "# REQ: REQ-1, REQ-2",
    "#req:REQ-3  REQ-4,,REQ-5",
    "# REQ: ,",
    "# REQ:",
    "#\u{a0}REQ: é",
    "Feature: x",
    "@AC-1",
    "@AC-002 @slow",
    "@ac-7 word @x",
    "@AC-٣",
    "@AC-1",
    "@",
    "@AC-9\u{1f}@y",
    "Scenario: one",
    "Scenario: one",
    "scenario:two ",
    "  Scenario:   three  ",
    "Scenario:",
    "ſcenarİo: four",
    "Given a thing",
    "Given a thing",
    "When it moves",
    "When it moves",
    "Then it stops",
    "Then it stops",
    "And é",
    "gıven x",
    "GİVEN y",
    "Given",
    "and\ttab",
    "But no",
    "Background:",
    "Examples:",
    "Rule: x",
    "Scenario Outline: y",
    "Butter",
    "",
    "  ",
    "text",
    "Given a\u{2028}When b",
    "When a\u{0c}Then b",
    "Then\u{a0}x",
    "Rules",
    "Example: z",
    "# note",
    "Given\u{1f}z",
];

fn feature(rng: &mut Rng) -> Vec<Act> {
    let mut lines: Vec<&str> = Vec::new();
    if rng.once_in(2) {
        lines.push("# REQ: REQ-1");
    }
    for _ in 0..rng.below(3) {
        lines.extend(["Scenario: s", "Given a", "When b", "Then c"]);
        if rng.once_in(3) {
            lines.push(rng.pick(&FEATURE));
        }
    }
    if rng.once_in(2) {
        for _ in 0..rng.below(4) {
            let at = rng.below(lines.len() + 1);
            lines.insert(at, rng.pick(&FEATURE));
        }
    }
    let text = lines.join(rng.pick(&["\n", "\n", "\r\n"]));
    let name = rng.pick(&[
        "a.feature",
        "dir/b.x.feature",
        ".hidden",
        "ü ñ.feature",
        "c.",
    ]);
    let output = rng.pick(&["out.json", "deep/er/out.json", "out.json", "./x//out.json"]);
    let line = ["compile-acceptance", "--input", name, "--output", output];
    vec![write(name, text), run(&line)]
}

fn odd_features() -> Vec<Act> {
    let good = "# REQ: R\nScenario: s\nGiven a\nWhen b\nThen c\n";
    let compile = |input: &str, output: &str| {
        run(&["compile-acceptance", "--input", input, "--output", output])
    };
    vec![
        compile("missing.feature", "o.json"),
        write("dir/f.feature", good),
        write("file", "x"),
        compile("dir", "o.json"),
        compile("dir/f.feature", "dir"),
        compile("dir/f.feature", "file/o.json"),
        compile("dir/f.feature", "file/deep/o.json"),
        compile("file/x", "o.json"),
        write("real.json", "old"),
        Act::Link("real.json".to_owned(), "linked.json".to_owned()),
        compile("dir/f.feature", "linked.json"),
        Act::Link("new.json".to_owned(), "dangling.json".to_owned()),
        compile("dir/f.feature", "dangling.json"),
        compile("dir/f.feature", &"n".repeat(300)),
        compile("dir/f.feature", "dir/f.feature"),
        compile("dir/f.feature", "dir/../o2.json"),
    ]
}

fn graph(rng: &mut Rng) -> Vec<Act> {
    let kinds = [
        "requirement",
        "requirement",
        "spec",
        "acceptance",
        "task",
        "test",
        "code",
        "evidence",
    ];
    let relations = [
        "specified_by",
        "verified_by",
        "implemented_by",
        "planned_by",
        "evidenced_by",
        "depends_on",
    ];
    let odd = [
        json!(null),
        json!(1),
        json!(1.0),
        json!(true),
        json!("x"),
        json!(["it's"]),
        json!({}),
    ];
    let broken = rng.once_in(3);
    let value = |rng: &mut Rng, usual: Value| {
        if broken && rng.once_in(12) {
            rng.pick(&odd).clone()
        } else {
            usual
        }
    };
    let count = rng.below(8);
    let mut nodes = Vec::new();
    for index in 0..count {
        let id = if rng.once_in(15) { 0 } else { index };
        let mut node = json!({
            "id": value(rng, json!(format!("N{id}'"))),
            "type": value(rng, json!(rng_kind(index, &kinds))),
        });
        if rng.once_in(3) {
            let path = rng.pick(&[
                "a.txt",
                "gone.txt",
                "sub",
                "sub/b.txt",
                "../g.json",
                "a.txt/x",
                "",
            ]);
            node["path"] = value(rng, json!(path));
        }
        nodes.push(value(rng, node));
    }
    let mut edges = Vec::new();
    for _ in 0..rng.below(14) {
        let from = json!(format!("N{}'", rng.below(count + 1)));
        let to = json!(format!("N{}'", rng.below(count + 1)));
        let relation = json!(rng.pick(&relations));
        let edge = json!({
            "from": value(rng, from),
            "to": value(rng, to),
            "relation": value(rng, relation),
        });
        edges.push(value(rng, edge));
    }
    if rng.once_in(3) {
        // A chain that is whole, or lacks its last link.
        let chain = ["requirement", "spec", "test", "evidence"];
        let named = chain.map(|kind| json!({"id": kind, "type": kind, "path": "a.txt"}));
        let link = |at: usize, relation| json!({"from": chain[at], "to": chain[at + 1], "relation": relation});
        nodes = named.to_vec();
        edges = vec![
            link(0, "specified_by"),
            link(1, "verified_by"),
            link(2, "evidenced_by"),
        ];
        edges.truncate(if rng.once_in(3) { 2 } else { 3 });
    }
    let mut graph = json!({
        "feature_id": "F",
        "nodes": value(rng, json!(nodes)),
        "edges": value(rng, json!(edges)),
    });
    if broken && rng.once_in(8) {
        let key = *rng.pick(&["nodes", "edges", "feature_id"]);
        graph.as_object_mut().expect("graph").remove(key);
    }
    let mut acts = vec![
        write("a.txt", ""),
        write("sub/b.txt", ""),
        write("sub/g.json", graph.to_string()),
    ];
    for options in [
        &["--complete"][..],
        &["--check-paths"],
        &["--check-paths", "--complete"],
    ] {
        let mut line = vec!["graph-check", "--graph", "sub/g.json"];
        line.extend(options);
        acts.push(run(&line));
    }
    acts
}

/// Kinds in the order of the chain, so that some paths do reach evidence.
fn rng_kind<'a>(index: usize, kinds: &[&'a str]) -> &'a str {
    kinds[(index * 3 + index / 3) % kinds.len()]
}

fn odd_graphs() -> Vec<Act> {
    let check = |path: &str| run(&["graph-check", "--graph", path]);
    let long = "p".repeat(300);
    let deep = json!({"feature_id": "F", "edges": [], "nodes": [
        {"id": "a", "type": "task", "path": "nul\0"},
        {"id": "b", "type": "requirement", "path": long},
    ]});
    let mut acts = vec![check("missing.json"), check(".")];
    for text in [
        "",
        "{",
        "[]",
        "3",
        "{\"a\": 1,}",
        "{\n  \"a\" 1}",
        "{\"a\": tru}",
        "\u{feff}{}",
        "{} x",
        "{\"feature_id\": \"F\", \"nodes\": \"text\", \"edges\": {\"k\": 1}}",
        "{\"feature_id\": \"F\", \"nodes\": null}",
        "{\"nodes\": [], \"edges\": 4, \"nodes\": []}",
    ] {
        acts.extend([write("g.json", text), check("g.json")]);
    }
    acts.push(write("g.json", deep.to_string()));
    acts.push(run(&["graph-check", "--graph", "g.json", "--check-paths"]));
    acts
}

fn evidence(rng: &mut Rng) -> Vec<Act> {
    let mut acts = vec![write("out/a.txt", "one"), write("ü.bin", "two")];
    let mut ledger = "artifacts/evidence-ledger.jsonl";
    for _ in 0..1 + rng.below(5) {
        if rng.once_in(4) {
            ledger = rng.pick(&[
                "l.jsonl",
                "x/y/z",
                "x/y/.hidden",
                "artifacts/evidence-ledger.jsonl",
            ]);
        }
        let artifact = rng.pick(&[
            "out/a.txt",
            "./out//a.txt",
            "ü.bin",
            "out",
            "gone",
            "out/../ü.bin",
        ]);
        let code = rng.pick(&["0", "0", "0", "1", "-9", "124"]);
        let tool = rng.text(&["pytest", " ", "é", "'", "\u{7f}"], 3);
        let line = [
            "evidence",
            "--ledger",
            ledger,
            "--artifact",
            artifact,
            "--tool",
            &tool,
            "--executed-command",
            "pytest \"x\"",
            "--exit-code",
            code,
        ];
        acts.push(run(&line));
        if rng.once_in(5) {
            acts.push(write("out/a.txt", "changed"));
        }
        if rng.once_in(8) {
            acts.push(Act::Remove("ü.bin".to_owned()));
        }
        acts.push(run(&["evidence-verify", "--ledger", ledger]));
        acts.push(run(&[
            "evidence-verify",
            "--ledger",
            ledger,
            "--check-artifacts",
        ]));
    }
    acts
}

/// Ledgers nobody appended: broken lines, missing fields, wrong chains.
fn odd_ledgers() -> Vec<Act> {
    let full = json!({
        "artifact": "./a//b", "artifact_sha256": "x", "command": "c", "exit_code": 0,
        "previous_record_sha256": null, "record_sha256": "y", "sequence": 1, "status": "PASS",
        "timestamp_utc": "t", "tool": "t",
    });
    let with = |key: &str, value: Value| {
        let mut record = full.clone();
        record[key] = value;
        record.to_string()
    };
    let mut acts = vec![
        write("a.txt", "x"),
        run(&["evidence-verify"]),
        run(&["evidence-verify", "--ledger", "."]),
    ];
    for text in [
        String::new(),
        "\n \u{a0}\n".to_owned(),
        "{\n".to_owned(),
        "{}\n[]\n".to_owned(),
        "\n{\"a\": \"\u{1}\"}".to_owned(),
        "{\"sequence\": 1}".to_owned(),
        format!("{full}\n{full}\u{2028}{full}"),
        with("sequence", json!("1")),
        with("sequence", json!(1.0)),
        with("sequence", json!(true)),
        with("previous_record_sha256", json!("z")),
        with("record_sha256", json!(null)),
        with("artifact", json!(5)),
        with("artifact", json!("nul\0")),
        with("exit_code", json!(1e22)),
        with("artifact", json!("a.txt")),
    ] {
        acts.push(write("l.jsonl", text));
        acts.push(run(&["evidence-verify", "--ledger", "l.jsonl"]));
        acts.push(run(&[
            "evidence-verify",
            "--ledger",
            "l.jsonl",
            "--check-artifacts",
        ]));
        let line = [
            "evidence",
            "--ledger",
            "l.jsonl",
            "--artifact",
            "a.txt",
            "--tool",
            "t",
            "--executed-command",
            "",
            "--exit-code",
            "0",
        ];
        acts.push(run(&line));
    }
    for ledger in [".", "a.txt/l", "..", "sub/../l2"] {
        let line = [
            "evidence",
            "--ledger",
            ledger,
            "--artifact",
            "a.txt",
            "--tool",
            "t",
            "--executed-command",
            "c",
            "--exit-code",
            "0",
        ];
        acts.push(run(&line));
    }
    acts
}

const COMMANDS: [&str; 22] = [
    "sh -c 'echo coverage: 81.5%; echo errors=0 >&2'",
    "sh -c \"echo coverage: 70%; exit 3\"",
    "sh -c 'printf \"%s\" \"{\\\"a\\\": {\\\"b\\\": [1, 2.5, \\\"90\\\", true, null]}}\"'",
    "sh -c 'printf \"{\\\"a\\\": NaN, \\\"big\\\": 123456789012345678901234567890}\"'",
    "sh -c 'printf \"a\\r\\nb\\rc\\303\\251\\377\\342\\202\"'",
    "sh -c 'kill -9 $$'",
    "sh -c 'cat; pwd'",
    "sh -c 'head -c 30000 /dev/zero | tr \"\\0\" x; printf é'",
    "missing-program --x",
    "./script.sh a",
    "./plain.txt",
    "../sub/script.sh",
    "sub",
    "./gone.sh",
    "sh -c 'unclosed",
    "ends with \\",
    "   ",
    "'' x",
    "true",
    "true # comment",
    "sh -c 'echo coverage: 100% coverage: nan'",
    "sh -c 'echo COVERAGE: ٣٣'",
];

fn quality(rng: &mut Rng) -> Vec<Act> {
    let regexes = [
        r"coverage: ([\d.]+)%",
        r"errors=(\d+)",
        r"^coverage:\s+(\S+)$",
        r"no group",
        r"(x)?coverage",
        r"(?<=coverage: )(\w+)",
        r"(",
        r"(?P<v>\d+)%",
        r"é",
        r"(nan|\d+)",
    ];
    let paths = [
        "a.b.0", "a.b.1", "a.b.-3", "a.b.2", "a.b.3", "a.b.4", "a", "big", "a.b.9", "a.b.x",
        "a.b. 1",
    ];
    let mut gates = Vec::new();
    for index in 0..1 + rng.below(3) {
        let odd = rng.once_in(5);
        let usual = [&COMMANDS[..14], &COMMANDS[18..]].concat();
        let line = *rng.pick(if odd { &COMMANDS[..] } else { &usual });
        let name = if rng.once_in(25) { 0 } else { index };
        let mut gate = json!({"name": format!("gate {name} é"), "command": line});
        if rng.once_in(5) {
            gate["command"] = json!(rng.pick(&[
                &["sh", "-c", "echo coverage: 12%"][..],
                &["printf", "a b"],
                &["missing é"],
                &["sh", "\0"],
            ]));
        }
        if rng.once_in(4) {
            gate["required"] = json!(rng.once_in(2));
        }
        if rng.once_in(4) {
            gate["working_directory"] = json!(rng.pick(&[
                "sub",
                ".",
                "gone",
                "plain.txt",
                "./sub//",
                if odd { "../x" } else { "." }
            ]));
        }
        if rng.once_in(4) {
            gate["timeout_seconds"] =
                json!(rng.pick(&[json!(30), json!(45.5), json!(if odd { 0 } else { 60 })]));
        }
        if !rng.once_in(3) {
            let is_json = line.contains('{');
            let mut metrics = json!({});
            let mut thresholds = json!({});
            for name in ["m", "n", "ñ"] {
                if rng.once_in(3) {
                    continue;
                }
                let how = if is_json {
                    *rng.pick(&paths)
                } else {
                    *rng.pick(&regexes)
                };
                metrics[name] = json!(how);
                let limits = [
                    json!(80),
                    json!(80.0),
                    json!(1),
                    json!(2.5),
                    json!(0),
                    json!(1e30),
                    json!(-1),
                ];
                let key = *rng.pick(&["min", "max", "eq"]);
                thresholds[name] = json!({key: rng.pick(&limits)});
                if rng.once_in(3) {
                    thresholds[name]["min"] = rng.pick(&limits).clone();
                }
            }
            let kind = if is_json { "json" } else { "regex" };
            gate["parser"] = json!({"type": kind, "metrics": metrics});
            if !rng.once_in(4) {
                gate["thresholds"] = thresholds;
            }
        }
        gates.push(gate);
    }
    let mut config = json!({"project": "p é", "gates": gates});
    if rng.once_in(3) {
        config["artifacts_dir"] = json!(rng.pick(&["out/deep", "plain.txt", "."]));
    }
    let script = "#!/bin/sh\necho script $1 $(basename $(pwd))\n";
    let mut acts = vec![
        write("conf/script.sh", script),
        write("conf/sub/script.sh", script),
        write("conf/plain.txt", "x"),
        write("plain.txt", "x"),
        write(
            "conf/q.json",
            serde_json::to_string_pretty(&config).expect("config"),
        ),
        run(&["quality", "--config", "conf/q.json"]),
    ];
    if rng.once_in(3) {
        acts.push(run(&[
            "quality",
            "--config",
            "conf//./q.json",
            "--artifacts",
            "elsewhere",
        ]));
    }
    acts
}

const CONTRACT: &str = "VER-A.1";

fn contract(rng: &mut Rng, plain: bool) -> Value {
    let mut contract = json!({
        "schema_version": "1", "id": CONTRACT, "name": "n é", "requirement_ids": ["R"], "claim": "c",
        "type": "unit", "origin": "generated", "risk": "LOW", "command": "sh run.sh",
        "timeout_seconds": 30, "working_directory": ".", "expected_exit_code": 0,
        "sensitivity": {"method": "none", "status": "UNPROVEN"}, "persistence": "durable",
        "protected": false,
    });
    if rng.once_in(2) {
        let evidence = *rng.pick(&["red.txt", "red.txt", "proof/red.txt", "gone.txt"]);
        contract["sensitivity"] =
            json!({"method": "baseline_red", "status": "PROVEN", "evidence": evidence});
    }
    if plain {
        return contract;
    }
    for _ in 0..rng.below(3) {
        let (key, value) = rng
            .pick(&[
                ("command", json!(["sh", "run.sh", "a b", "it's"])),
                ("command", json!("missing-program 'a b'")),
                ("command", json!("sh -c 'exit 3'")),
                (
                    "command",
                    json!("sh -c 'echo $ADK_RESULT_PATH; pwd; echo x > made.txt'"),
                ),
                ("command", json!("./run.sh")),
                ("command", json!("sh 'unclosed")),
                ("command", json!("  ")),
                ("expected_exit_code", json!(3)),
                ("expected_exit_code", json!(0.0)),
                ("working_directory", json!("src")),
                ("working_directory", json!("gone")),
                ("working_directory", json!("../x")),
                ("working_directory", json!("C:x")),
                (
                    "artifacts",
                    json!([
                        "made.txt",
                        "red.txt",
                        "proof/red.txt",
                        "./red.txt",
                        "../../x",
                        "src"
                    ]),
                ),
                (
                    "requires",
                    json!({"commands": ["sh", "missing-é"], "env": ["PATH", "ADK_NO_SUCH"]}),
                ),
                ("requires", json!({"commands": ["sh"], "env": ["PATH"]})),
                ("protected", json!(true)),
                ("sensitivity", json!([])),
                ("sensitivity", json!({"method": "none", "status": "PROVEN"})),
                ("id", json!("bad id")),
                ("timeout_seconds", json!(0)),
                ("extra", json!(1)),
            ])
            .clone();
        contract[key] = value;
    }
    contract
}

fn verifiers(rng: &mut Rng) -> Vec<Act> {
    let plain = rng.once_in(2);
    let registry = ".agentic/verification/registry.json";
    let installed = format!(".agentic/verification/generated/{CONTRACT}");
    let mut package = contract(rng, plain);
    if plain && rng.once_in(3) {
        package["command"] = json!("sh -c 'echo no >&2; exit 3'");
    }
    let mut acts = vec![
        write("pkg/verifier.json", package.to_string()),
        write("pkg/run.sh", "echo out; echo err >&2; exit 0\n"),
        write("pkg/red.txt", "red"),
        write("pkg/deep/er/file.txt", "x"),
        write("proof/red.txt", "red"),
        write("src/a.py", "x"),
        Act::Commit,
    ];
    if rng.once_in(4) {
        acts.push(Act::Link("red.txt".to_owned(), "pkg/link.txt".to_owned()));
    }
    acts.push(run(&[
        "verifier",
        "validate",
        "--path",
        "pkg/verifier.json",
    ]));
    acts.push(run(&["verify", "--project-root", "."]));
    let source = rng.pick(&["pkg", "pkg/verifier.json", "./pkg/", "pkg/red.txt"]);
    acts.push(run(&[
        "verifier",
        "register",
        "--project-root",
        ".",
        source,
    ]));
    for _ in 0..2 + rng.below(6) {
        let id = if rng.once_in(10) { "VER-NO" } else { CONTRACT };
        let act = match rng.below(11) {
            0 => run(&["verifier", "list"]),
            1 => run(&["verifier", "inspect", id]),
            2 => run(&["verifier", "validate", "--project-root", ".", id]),
            3 | 4 => run(&["verifier", "protect", id]),
            5 => run(&["verify", "--project-root", "."]),
            6 => run(&["verify", "--project-root", ".", id]),
            7 => run(&["integrity", "--base-ref", "HEAD"]),
            8 => write(&format!("{installed}/verifier.json"), contract(rng, true).to_string()),
            9 if rng.once_in(3) => Act::Remove(format!("{installed}/verifier.json")),
            9 => write(
                registry,
                *rng.pick(&[
                    "{}", "[", "{\"schema_version\": \"1\", \"verifiers\": []}",
                    r#"{"schema_version": "1", "verifiers": [{"id": "VER-NO", "path": "../out", "trust": "PROTECTED", "persistence": "durable"}]}"#,
                    r#"{"schema_version": "1", "verifiers": [{"id": "VER-NO", "path": "pkg", "trust": "DRAFT", "persistence": "durable"}]}"#,
                ]),
            ),
            _ => run(&["evidence-verify", "--check-artifacts"]),
        };
        acts.push(act);
    }
    acts
}

fn odd_verifiers() -> Vec<Act> {
    vec![
        run(&["verifier", "list"]),
        run(&["verifier", "validate"]),
        run(&["verifier", "validate", "--path", "missing.json"]),
        run(&["verifier", "register", "--project-root", ".", "missing"]),
        run(&["verifier", "register", "--project-root", ".", "."]),
        run(&["verifier", "protect", "VER-X"]),
        run(&["verify", "--project-root", "."]),
        run(&["verify", "--project-root", ".", "VER-X"]),
        run(&["verify", "--project-root", "missing"]),
        run(&["integrity"]),
    ]
}

/// The time limits, which take their time: one gate and one verifier.
fn limits() -> Vec<Act> {
    let config = json!({"project": "p", "gates": [
        {"name": "slow", "command": "sh -c 'printf \"a\\r\\n\"; printf e >&2; exec sleep 30'",
         "timeout_seconds": 1},
        {"name": "slower", "command": ["sleep", "30"], "timeout_seconds": 1.5},
    ]});
    let mut contract = contract(&mut Rng(3), true);
    contract["command"] = json!("sh -c 'echo partial; exec sleep 30'");
    contract["timeout_seconds"] = json!(1.0);
    contract["sensitivity"] = json!({"method": "none", "status": "UNPROVEN"});
    vec![
        write("q.json", config.to_string()),
        run(&["quality", "--config", "q.json"]),
        write("l.lock", "a lock nobody lets go"),
        run(&[
            "evidence",
            "--ledger",
            "l",
            "--artifact",
            "q.json",
            "--tool",
            "t",
            "--executed-command",
            "c",
            "--exit-code",
            "0",
        ]),
        write("pkg/verifier.json", contract.to_string()),
        run(&["verifier", "register", "--project-root", ".", "pkg"]),
        run(&["verify", "--project-root", ".", CONTRACT]),
    ]
}

#[test]
fn every_command_answers_as_python_does() {
    let folder = std::env::temp_dir().join(format!("adk-gates-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let folder = adk_gates::files::resolve(&folder).expect("folder");
    let bench = Bench {
        oracle: Oracle::start(),
        folder: folder.join("project"),
    };
    let mut rng = rng();
    let mut differences = Differences::default();
    let mut codes: BTreeMap<String, usize> = BTreeMap::new();
    let mut compare = |acts: &[Act]| {
        for seen in bench.compare(acts, &mut differences) {
            let name = seen.command.split(' ').next().unwrap_or_default();
            let key = format!("{name} {}", seen.answer.code);
            *codes.entry(key).or_default() += 1;
        }
    };
    odd_changes().iter().for_each(|acts| compare(acts));
    for acts in [
        odd_features(),
        odd_graphs(),
        odd_ledgers(),
        odd_verifiers(),
        undecodable(),
        limits(),
    ] {
        compare(&acts);
    }
    let kinds: [fn(&mut Rng) -> Vec<Act>; 7] =
        [change, crap, feature, graph, evidence, quality, verifiers];
    for _ in 0..cases() {
        for kind in kinds {
            compare(&kind(&mut rng));
        }
    }
    eprintln!("exit codes: {codes:?}");
    for command in [
        "integrity",
        "protected",
        "hygiene",
        "quality",
        "evidence",
        "verify",
    ] {
        for code in [0, 1, 2] {
            let seen = codes.get(&format!("{command} {code}")).copied();
            assert!(seen.is_some(), "{command} never ended with {code}");
        }
    }
    std::env::set_current_dir(std::env::temp_dir()).expect("leave");
    differences.finish("commands");
    std::fs::remove_dir_all(&folder).expect("clean");
}
