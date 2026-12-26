//! Both programs and v2's, asked the same in two copies of one project: the answers, the
//! exit codes and the files that are left have to match. What changes from run to run
//! (identifiers, times, folders) is replaced by its order of appearance.
//!
//! `ADK_ORACLE_PYTHON` is the interpreter that runs v2, and `ADK_ORACLE_ROOT` the folder of v2
//! that `xtask oracle` makes (default `.oracle`).

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static SCRATCH: AtomicU64 = AtomicU64::new(0);

struct Side {
    python: bool,
    root: PathBuf,
}

struct Said {
    code: Option<i32>,
    out: String,
    err: String,
}

impl Side {
    fn new(label: &str, python: bool) -> Side {
        let folder = std::env::temp_dir().join(format!(
            "adk-cli-{label}-{}-{}",
            std::process::id(),
            SCRATCH.fetch_add(1, Ordering::SeqCst)
        ));
        // Both projects have the same name, which many answers show.
        let root = folder.join("project");
        std::fs::create_dir_all(&root).expect("a scratch folder");
        let root = adk_assurance_plane::measure::resolve(&root).expect("a real path");
        Side { python, root }
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        std::fs::write(path, text).expect("a file");
    }

    fn git(&self, arguments: &[&str]) {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(arguments)
            .env("GIT_AUTHOR_DATE", "1700000000 +0000")
            .env("GIT_COMMITTER_DATE", "1700000000 +0000")
            .current_dir(&self.root);
        let done = git.output().expect("git runs");
        assert!(done.status.success(), "git {arguments:?}: {done:?}");
    }

    fn command(&self, words: &[&str]) -> Command {
        let (program, arguments) = words.split_first().expect("a program");
        let mut command = if self.python {
            let python = std::env::var("ADK_ORACLE_PYTHON").unwrap_or_else(|_| "python3".into());
            let mut command = Command::new(python);
            let corrected = concat!(env!("CARGO_MANIFEST_DIR"), "/../project/tests/corrected");
            let corrected = adk_assurance_plane::measure::resolve(Path::new(corrected));
            let path = [corrected.expect("a folder"), oracle_root().join("src")];
            let path = std::env::join_paths(path).expect("a path");
            command.env("PYTHONPATH", path).args([
                "-m",
                match *program {
                    "agentic" => "agentic_discipline.control.cli",
                    _ => "agentic_discipline",
                },
            ]);
            command
        } else {
            Command::new(match *program {
                "agentic" => env!("CARGO_BIN_EXE_agentic"),
                _ => env!("CARGO_BIN_EXE_agentic-discipline"),
            })
        };
        command
            .args(arguments)
            .current_dir(&self.root)
            .env("PYTHONUTF8", "1")
            .stdin(Stdio::null());
        command
    }

    fn ask(&self, words: &[&str]) -> Said {
        let done = self.command(words).output().expect("the program runs");
        let text = |bytes: Vec<u8>| {
            String::from_utf8(bytes)
                .expect("UTF-8")
                .replace("\r\n", "\n")
        };
        Said {
            code: done.status.code(),
            out: self.masked(&text(done.stdout)),
            err: self.masked(&text(done.stderr)),
        }
    }

    /// The only task of the project, which has another id on each side.
    fn task(&self) -> String {
        let listed = self
            .command(&["agentic", "task", "list", "--json"])
            .output();
        let listed = String::from_utf8(listed.expect("the program runs").stdout).expect("UTF-8");
        let start = listed.find("TASK-").expect("a task");
        let end = listed[start..].find('"').expect("the end of the id");
        listed[start..start + end].to_owned()
    }

    /// The text without what is different in every run.
    fn masked(&self, text: &str) -> String {
        let root = self.root.to_string_lossy();
        // v3 has no interpreter to name.
        let text = match text.split_once("\"python\": \"") {
            Some((before, after)) => {
                let (_, after) = after.split_once('"').expect("a version");
                format!("{before}\"python\": null{after}")
            }
            None => text.to_owned(),
        };
        let text = text
            .replace(&root.replace('\\', "\\\\"), "<root>")
            .replace(&*root, "<root>")
            .replace(&root.replace('\\', "/"), "<root>");
        mask(&text)
    }

    /// Every file of the project outside Git and the database, masked.
    fn files(&self) -> BTreeMap<String, String> {
        let mut found = BTreeMap::new();
        let mut folders = vec![self.root.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("an entry").path();
                let name = relative(&path, &self.root);
                if name == ".git" || name.contains("state.db") {
                    continue;
                }
                if path.is_dir() {
                    folders.push(path);
                } else {
                    let bytes = std::fs::read(&path).expect("a file");
                    let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
                    found.insert(mask(&name), self.masked(&text));
                }
            }
        }
        found
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(self.root.parent().expect("a folder"));
        }
    }
}

fn relative(path: &Path, root: &Path) -> String {
    let path = path.strip_prefix(root).expect("inside");
    path.to_string_lossy().replace('\\', "/")
}

/// Replaces hexadecimal identifiers of 32 digits or more, numbers with decimals or as long as
/// a time, session tokens and versions by a word.
fn mask(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let is_word =
            |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | ':');
        let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
        // In JSON without spaces a colon comes right before the value.
        if end == 0 || rest.starts_with(':') {
            let next = rest.chars().next().expect("a character").len_utf8();
            out.push_str(&rest[..next]);
            rest = &rest[next..];
            continue;
        }
        let word = &rest[..end];
        rest = &rest[end..];
        let number = word.parse::<f64>().is_ok();
        let digits = word.chars().filter(char::is_ascii_digit).count();
        let (head, tail) = word.rsplit_once('-').unwrap_or(("", word));
        let hex = tail.len() >= 32 && tail.chars().all(|c| c.is_ascii_hexdigit());
        let date = word.len() >= 19 && word.contains('T') && word.contains(':') && digits >= 14;
        let version = word.trim_end_matches('.') == env!("CARGO_PKG_VERSION")
            || word.trim_end_matches('.') == python_version();
        if hex {
            out.push_str(head);
            out.push_str("<id>");
        } else if number && (word.contains('.') || digits >= 9) {
            out.push_str("<number>");
        } else if date {
            out.push_str("<time>");
        } else if version {
            out.push_str("<version>");
        } else {
            out.push_str(word);
        }
    }
    out
}

/// The version of the package that the answers are compared with.
fn python_version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        let text = std::fs::read_to_string(oracle_root().join("VERSION"));
        text.expect("v2, from `xtask oracle`").trim().to_owned()
    })
}

fn oracle_root() -> PathBuf {
    std::env::var_os("ADK_ORACLE_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.oracle"),
        PathBuf::from,
    )
}

/// Runs every command on both sides and gathers all that is different.
struct Pair {
    sides: [Side; 2],
    different: Vec<String>,
}

impl Pair {
    fn new(label: &str) -> Pair {
        let sides = [true, false].map(|python| Side::new(label, python));
        Pair {
            sides,
            different: Vec::new(),
        }
    }

    fn write(&self, path: &str, text: &str) -> &Pair {
        self.sides.iter().for_each(|side| side.write(path, text));
        self
    }

    fn git(&self, arguments: &[&str]) -> &Pair {
        self.sides.iter().for_each(|side| side.git(arguments));
        self
    }

    fn differ(&mut self, what: &str, python: &str, rust: &str) {
        if python == rust {
            return;
        }
        // An answer in one line is shown by its fields.
        let lines = |text: &str| {
            let text = text.replace(",\"", ",\n\"");
            text.lines().map(str::to_owned).collect::<Vec<_>>()
        };
        let (python, rust) = (lines(python), lines(rust));
        let first = python
            .iter()
            .zip(&rust)
            .take_while(|(python, rust)| python == rust)
            .count();
        let show = |lines: &[String]| {
            let end = lines.len().min(first + 6);
            lines[first.min(end)..end].join("\n    ")
        };
        self.different.push(format!(
            "{what}, line {}\n  v2: {}\n  v3: {}",
            first + 1,
            show(&python),
            show(&rust)
        ));
    }

    /// Asks both sides the same and gives v3's answer. `<task>` is the task of each side.
    fn ask(&mut self, words: &[&str]) -> String {
        let [python, rust] = [0, 1].map(|side| {
            let side = &self.sides[side];
            if !words.contains(&"<task>") {
                return side.ask(words);
            }
            let task = side.task();
            let own = |word: &&str| {
                if *word == "<task>" {
                    task.clone()
                } else {
                    word.to_string()
                }
            };
            let words: Vec<String> = words.iter().map(own).collect();
            side.ask(&words.iter().map(String::as_str).collect::<Vec<_>>())
        });
        // A context is measured with its times, whose decimals are not always as many.
        let sized = words.contains(&"context");
        let [python, rust] = [python, rust].map(|said| match sized {
            true => Said {
                out: said.out.replace(|c: char| c.is_ascii_digit(), ""),
                err: said.err.replace(|c: char| c.is_ascii_digit(), ""),
                ..said
            },
            false => said,
        });
        let asked = words.join(" ");
        self.differ(
            &format!("{asked}: exit code"),
            &format!("{:?} {}", python.code, python.err),
            &format!("{:?} {}", rust.code, rust.err),
        );
        self.differ(&asked, &python.out, &rust.out);
        rust.out
    }

    fn compare_files(&mut self) {
        let [python, rust] = [0, 1].map(|side| self.sides[side].files());
        let names =
            |files: &BTreeMap<String, String>| files.keys().cloned().collect::<Vec<_>>().join("\n");
        self.differ("the files", &names(&python), &names(&rust));
        for (name, text) in &python {
            if let Some(other) = rust.get(name) {
                self.differ(name, text, other);
            }
        }
    }

    fn finish(self) {
        let count = self.different.len();
        assert!(
            count == 0,
            "{count} differences:\n{}",
            self.different.join("\n\n")
        );
    }
}

fn small_project(label: &str) -> Pair {
    let pair = Pair::new(label);
    pair.write(
        "pyproject.toml",
        "[project]\nname = \"shop\"\nversion = \"1\"\n",
    )
    .write("shop/cart.py", "def total(items):\n    return sum(items)\n")
    .write("tests/test_cart.py", "def test_total():\n    assert True\n")
    .write("README.md", "# Shop\n")
    .git(&["init", "-q", "-b", "main"])
    .git(&["add", "-A"])
    .git(&["commit", "-qm", "first"]);
    pair
}

#[test]
fn installing_and_checking_a_project() {
    let mut pair = small_project("install");
    pair.ask(&["agentic-discipline", "doctor"]);
    pair.ask(&["agentic-discipline", "init", "--dry-run"]);
    pair.ask(&[
        "agentic-discipline",
        "init",
        "--adapter",
        "claude",
        "--adapter",
        "cursor",
    ]);
    pair.compare_files();
    pair.git(&["add", "-A"]).git(&["commit", "-qm", "kit"]);
    pair.ask(&["agentic-discipline", "init"]);
    pair.ask(&["agentic-discipline", "doctor", "--fast"]);
    pair.ask(&["agentic-discipline", "repair", "--dry-run"]);
    pair.ask(&["agentic-discipline", "repair"]);
    pair.ask(&["agentic-discipline", "adapters", "list"]);
    pair.ask(&["agentic-discipline", "adapters", "sync", "--json"]);
    pair.ask(&[
        "agentic-discipline",
        "adapters",
        "sync",
        "--adapter",
        "nothing",
    ]);
    pair.ask(&["agentic-discipline", "migrate"]);
    pair.compare_files();
    pair.finish();
}

#[test]
fn the_gates_over_a_change() {
    let mut pair = small_project("gates");
    pair.ask(&["agentic-discipline", "init", "--rules-only", "--json"]);
    pair.git(&["add", "-A"]).git(&["commit", "-qm", "kit"]);
    pair.write(
        "shop/cart.py",
        "def total(items):\n    return sum(items)  # password token\n",
    )
    .write("tests/test_cart.py", "def test_other():\n    pass\n")
    .write("specs/new.md", "x\n")
    .git(&["add", "-A"])
    .git(&["commit", "-qm", "change"]);
    pair.ask(&["agentic-discipline", "risk"]);
    pair.ask(&["agentic-discipline", "risk", "--fail-at", "STANDARD"]);
    pair.ask(&["agentic-discipline", "integrity"]);
    pair.ask(&["agentic-discipline", "protected"]);
    pair.ask(&["agentic-discipline", "protected", "--base-ref", "nothing"]);
    pair.ask(&[
        "agentic-discipline",
        "crap",
        "--complexity",
        "5",
        "--coverage",
        "80",
    ]);
    pair.ask(&[
        "agentic-discipline",
        "crap",
        "--complexity",
        "9",
        "--coverage",
        "0",
    ]);
    pair.write(
        "a.feature",
        "Feature: Sums\n\n  Scenario: Two\n    Given 1\n    When 2 is added\n    Then it is 3\n",
    );
    let compiled = ["--input", "a.feature", "--output", "a.json"];
    pair.ask(&[&["agentic-discipline", "compile-acceptance"], &compiled[..]].concat());
    let gate = "{\"project\": \"shop\", \"gates\": [{\"name\": \"version\", \"command\": [\"git\", \"--version\"]}]}";
    pair.write("quality.json", gate);
    pair.ask(&["agentic-discipline", "quality", "--config", "quality.json"]);
    pair.ask(&["agentic-discipline", "quality", "--config", "missing.json"]);
    let record = [
        "--artifact",
        "a.json",
        "--tool",
        "t",
        "--executed-command",
        "c",
        "--exit-code",
        "0",
    ];
    pair.ask(&[&["agentic-discipline", "evidence"], &record[..]].concat());
    pair.ask(&["agentic-discipline", "evidence-verify", "--check-artifacts"]);
    pair.ask(&["agentic-discipline", "verify"]);
    pair.ask(&["agentic-discipline", "verifier", "list"]);
    pair.ask(&["agentic-discipline", "verifier", "inspect", "nothing"]);
    pair.ask(&["agentic-discipline", "hygiene"]);
    pair.compare_files();
    pair.finish();
}

#[test]
fn work_from_its_request_to_its_end() {
    let mut pair = small_project("work");
    pair.ask(&["agentic", "status"]);
    pair.ask(&["agentic-discipline", "init"]);
    pair.git(&["add", "-A"]).git(&["commit", "-qm", "kit"]);
    pair.ask(&["agentic", "preflight"]);
    pair.ask(&["agentic", "preflight", "--json", "--fast", "--no-repair"]);
    pair.ask(&["agentic", "work", "start", "Add a discount to shop/cart.py"]);
    pair.ask(&["agentic", "status", "--json"]);
    pair.write(
        "shop/cart.py",
        "def total(items, off=0):\n    return sum(items) - off\n",
    );
    pair.ask(&["agentic", "work", "verify"]);
    pair.ask(&["agentic", "work", "finish"]);
    pair.ask(&["agentic", "doctor"]);
    pair.ask(&["agentic", "knowledge", "query", "def total"]);
    pair.ask(&["agentic", "assurance", "status"]);
    pair.ask(&["agentic", "evidence"]);
    pair.finish();
}

#[test]
fn the_rest_of_the_local_control() {
    let mut pair = small_project("control");
    pair.ask(&["agentic-discipline", "init"]);
    pair.write(
        "agentic.config.json",
        "{\"project\": \"shop\", \"gates\": [{\"name\": \"unit_tests\", \"command\": [\"git\", \"--version\"]}]}",
    );
    pair.git(&["add", "-A"]).git(&["commit", "-qm", "kit"]);
    pair.ask(&["agentic", "work", "start", "Add a discount to shop/cart.py"]);
    pair.ask(&["agentic", "readiness", "<task>", "--json"]);
    pair.ask(&["agentic", "readiness", "TASK-NO"]);
    // What fits is in the order of the identifiers, so only a refusal is the same.
    pair.ask(&["agentic", "context", "audit", "<task>", "--budget", "10"]);
    pair.write("query.json", "{\"text\": \"def total\"}");
    pair.ask(&["agentic", "api", "status"]);
    let query = ["agentic", "api", "query_knowledge", "--input", "query.json"];
    pair.ask(&[&query[..], &["--json"]].concat());
    pair.write("query.json", "{\"nothing\": 1}");
    pair.ask(&query);
    let agent = ["agentic", "agent"];
    let session = ["--session-file", "session.json"];
    pair.ask(&[&agent[..], &["join", "--name", "second"], &session].concat());
    pair.ask(&[&agent[..], &["status", "--json"]].concat());
    pair.ask(&[&agent[..], &["heartbeat", "--task", "<task>"], &session].concat());
    pair.write("plan.json", "{\"tasks\": []}");
    pair.ask(&["agentic", "plan", "audit", "--input", "plan.json"]);
    pair.write("old.json", "{\"nodes\": []}");
    pair.ask(&["agentic", "migrate", "--input", "old.json", "--dry-run"]);
    pair.ask(&["agentic", "backup", "copy.db"]);
    pair.ask(&["agentic", "backup", "copy.db"]);
    pair.ask(&[
        "agentic",
        "rollback",
        "CHG-NO",
        "--reason",
        "it was a mistake",
    ]);
    pair.write(
        "shop/cart.py",
        "def total(items, off=0):\n    return sum(items) - off\n",
    );
    pair.ask(&["agentic", "work", "verify"]);
    pair.ask(&["agentic", "work", "finish"]);
    pair.ask(&["agentic", "assurance", "status"]);
    // Without an input there is nothing to answer, and it ends.
    pair.ask(&["agentic", "mcp"]);
    pair.finish();
}

#[test]
fn verifiers_and_requirements() {
    let mut pair = small_project("verifiers");
    pair.ask(&["agentic-discipline", "init", "--rules-only"]);
    let package = serde_json::json!({
        "schema_version": "1", "id": "VER-CLI", "name": "Sums", "requirement_ids": ["R"],
        "claim": "two and one are three", "type": "unit", "origin": "generated", "risk": "LOW",
        "command": "git --version", "timeout_seconds": 30, "working_directory": ".",
        "expected_exit_code": 0, "persistence": "durable", "protected": false,
        "sensitivity": {"method": "baseline_red", "status": "PROVEN", "evidence": "red.txt"},
    });
    pair.write("pkg/verifier.json", &package.to_string())
        .write("pkg/red.txt", "red")
        .write("proof/red.txt", "red")
        .git(&["add", "-A"])
        .git(&["commit", "-qm", "kit"]);
    let verifier = ["agentic-discipline", "verifier"];
    pair.ask(&[&verifier[..], &["validate", "--path", "pkg/verifier.json"]].concat());
    pair.ask(&[&verifier[..], &["validate"]].concat());
    pair.ask(&[&verifier[..], &["register", "pkg"]].concat());
    pair.ask(&[&verifier[..], &["register", "missing"]].concat());
    pair.ask(&[&verifier[..], &["list"]].concat());
    pair.ask(&[&verifier[..], &["validate", "VER-CLI"]].concat());
    pair.ask(&[&verifier[..], &["protect", "VER-CLI"]].concat());
    pair.write(
        "graph.json",
        "{\"feature_id\": \"F\", \"nodes\": [{\"id\": \"R\", \"type\": \"requirement\", \"path\": \"no.md\"}], \"edges\": []}",
    );
    let graph = ["agentic-discipline", "graph-check", "--graph", "graph.json"];
    pair.ask(&graph);
    pair.ask(&[&graph[..], &["--check-paths", "--complete"]].concat());
    pair.finish();
}

/// The console serves until it is stopped, so only v3 is asked.
#[test]
fn the_console_answers_on_the_port_it_shows() {
    let pair = small_project("console");
    let side = &pair.sides[1];
    side.ask(&["agentic-discipline", "init"]);
    let mut console = side
        .command(&["agentic", "console", "--port", "0"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program runs");
    let mut shown = String::new();
    BufReader::new(console.stderr.take().expect("a pipe"))
        .read_line(&mut shown)
        .expect("a line");
    let address = shown.trim().strip_prefix("Project console: http://");
    let answer = address.map(|address| {
        let mut client = TcpStream::connect(address).expect("the console listens");
        write!(
            client,
            "GET / HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
        )
        .expect("sent");
        let mut answer = String::new();
        client.read_to_string(&mut answer).expect("an answer");
        answer
    });
    console.kill().expect("it was running");
    console.wait().expect("it ended");
    let answer = answer.unwrap_or_else(|| panic!("it shows its address: {shown}"));
    assert!(answer.starts_with("HTTP/1."), "{answer}");
    assert!(answer.contains(" 200 "), "{answer}");
}
