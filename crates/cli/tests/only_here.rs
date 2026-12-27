//! What v2 did wrong, so it cannot be compared with it.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static SCRATCH: AtomicU64 = AtomicU64::new(0);

struct Project(PathBuf);

impl Project {
    fn new() -> Project {
        let count = SCRATCH.fetch_add(1, Ordering::SeqCst);
        let folder =
            std::env::temp_dir().join(format!("adk-cli-only-{}-{count}", std::process::id()));
        std::fs::create_dir_all(folder.join("project")).expect("a scratch folder");
        let project = Project(folder);
        project.write("shop/cart.py", "def total(items):\n    return sum(items)\n");
        project.git(&["init", "-q", "-b", "main"]);
        project.commit();
        project
    }

    fn root(&self) -> PathBuf {
        self.0.join("project")
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.root().join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        std::fs::write(path, text).expect("a file");
    }

    fn git(&self, arguments: &[&str]) {
        let mut git = Command::new("git");
        git.args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(arguments)
            .current_dir(self.root());
        let done = git.output().expect("git runs");
        assert!(done.status.success(), "git {arguments:?}: {done:?}");
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-qm", "work"]);
    }

    /// The exit code, and everything it said.
    fn ask(&self, program: &str, arguments: &[&str]) -> (Option<i32>, String) {
        let done = Command::new(match program {
            "agentic" => env!("CARGO_BIN_EXE_agentic"),
            _ => env!("CARGO_BIN_EXE_agentic-discipline"),
        })
        .args(arguments)
        .current_dir(self.root())
        .stdin(Stdio::null())
        .output()
        .expect("the program runs");
        let said = [done.stdout, done.stderr].concat();
        (done.status.code(), String::from_utf8(said).expect("UTF-8"))
    }

    fn installed() -> Project {
        let project = Project::new();
        let (code, said) = project.ask("kit", &["init"]);
        assert_eq!(code, Some(0), "{said}");
        project
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).expect("a folder");
    let mut names: Vec<String> = entries
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn a_skill_of_the_person_is_not_removed() {
    let project = Project::new();
    let sync = ["adapters", "sync", "--adapter", "claude"];
    assert_eq!(project.ask("kit", &sync).0, Some(0));
    let skills = project.root().join(".claude/skills");
    let made = names(&skills);
    let first = std::fs::read_to_string(skills.join(&made[0]).join("SKILL.md")).expect("a skill");

    project.write(".claude/skills/agentic-mine/SKILL.md", "# Mine\n");
    project.write(".claude/skills/agentic-old/SKILL.md", &first);
    project.write(".claude/skills/agentic-kept/SKILL.md", &first);
    project.write(".claude/skills/agentic-kept/notes.md", "mine\n");
    let (code, said) = project.ask("kit", &sync);
    assert_eq!(code, Some(0), "{said}");

    let mut expected = made;
    expected.extend(["agentic-kept".to_owned(), "agentic-mine".to_owned()]);
    expected.sort();
    assert_eq!(names(&skills), expected);
    assert_eq!(names(&skills.join("agentic-kept")), ["notes.md"]);
}

#[test]
fn an_unknown_adapter_is_refused_before_anything_is_written() {
    let project = Project::new();
    let before = names(&project.root());
    let (code, said) = project.ask("kit", &["init", "--adapter", "nothing"]);
    assert_ne!(code, Some(0));
    assert!(said.contains("nothing"), "{said}");
    assert_eq!(names(&project.root()), before);
}

#[test]
fn a_base_is_never_an_option_of_git() {
    let project = Project::installed();
    project.commit();
    for command in ["risk", "integrity", "protected", "hygiene"] {
        let (code, said) = project.ask("kit", &[command, "--base-ref=--output=made.txt"]);
        assert_ne!(code, Some(0), "{command}: {said}");
        assert!(said.contains("is not a revision"), "{command}: {said}");
        assert!(!project.root().join("made.txt").exists(), "{command}");
    }
}

#[test]
fn work_that_nobody_claimed_is_not_said_to_be_claimed() {
    let project = Project::installed();
    project.write(
        "agentic.config.json",
        r#"{"project": "shop", "gates": [{"name": "unit_tests", "command": ["git", "--version"]}]}"#,
    );
    project.commit();
    let start = ["work", "start", "Add a discount to shop/cart.py"];
    let (_, said) = project.ask("agentic", &[&start[..], &["--no-claim"]].concat());
    assert!(said.contains("nobody has claimed it"), "{said}");
    let (_, said) = project.ask("agentic", &start);
    assert!(said.contains("the task is claimed"), "{said}");
}

/// The command of a gate that `init` writes in a Python project with these files.
fn python_gate(files: &[&str], gate: &str) -> String {
    let project = Project::new();
    for file in files {
        project.write(file, "");
    }
    let (code, said) = project.ask("kit", &["init", "--profile", "python"]);
    assert_eq!(code, Some(0), "{said}");
    let config = std::fs::read(project.root().join("agentic.config.json")).expect("a file");
    let config: serde_json::Value = serde_json::from_slice(&config).expect("JSON");
    let gates = config["gates"].as_array().expect("gates");
    let named = gates.iter().find(|one| one["name"] == gate);
    let command = &named.expect("the gate")["command"];
    command.as_str().expect("a command").to_owned()
}

#[test]
fn the_gates_of_a_python_project_look_at_the_project() {
    let audit = |files: &[&str]| python_gate(files, "python/security-dependencies");
    assert_eq!(
        audit(&["pyproject.toml", "requirements.txt"]),
        "pip-audit ."
    );
    assert_eq!(
        audit(&["requirements.txt"]),
        "pip-audit -r requirements.txt"
    );
    assert_eq!(audit(&["setup.py"]), "pip-audit");
    let files = ["pyproject.toml"];
    assert_eq!(
        python_gate(&files, "python/security-sast"),
        "bandit -r . -q -ll"
    );
    assert!(python_gate(&files, "python/tests").ends_with(" -m pytest -q"));
}

/// Work that starts in `shop/rates.py` and changes these files, from its request to its end:
/// the exit code and the answer.
fn finished(gate: &str, changed: &[&str]) -> (Option<i32>, serde_json::Value) {
    finished_with(gate, changed, "RATE = 2\n")
}

fn finished_with(gate: &str, changed: &[&str], now: &str) -> (Option<i32>, serde_json::Value) {
    let project = Project::installed();
    let gates = format!(
        r#"{{"project": "shop", "gates": [{{"name": "{gate}", "command": ["git", "--version"]}}]}}"#
    );
    project.write("agentic.config.json", &gates);
    for path in ["shop/rates.py"].iter().chain(changed) {
        project.write(path, "RATE = 1\n");
    }
    project.commit();
    let session = ".agentic/control/session";
    let request = "Change the rate in shop/rates.py";
    let start = ["work", "start", request, "--json", "--session-out", session];
    let (_, said) = project.ask("agentic", &start);
    let answer: serde_json::Value = serde_json::from_str(&said).expect("JSON");
    let task = &answer["data"]["task"];
    assert_eq!(task["risk"], "LOW", "{said}");
    let id = task["id"].as_str().expect("a task");
    let held = ["--task", id, "--session-file", session];
    let mut widen = [
        &["work", "widen"],
        &held[..],
        &["--why", "they share the rate"],
    ]
    .concat();
    for path in changed {
        project.write(path, now);
        widen.extend(["--path", path]);
    }
    let (code, said) = project.ask("agentic", &widen);
    assert_eq!(code, Some(0), "{said}");
    let (code, said) = project.ask("agentic", &[&["work", "finish"], &held[..]].concat());
    let answer: serde_json::Value = serde_json::from_str(&said).expect("JSON");
    (code, answer["data"].clone())
}

#[test]
fn a_claim_that_nothing_can_prove_stays_pending() {
    let (code, answer) = finished("unit_tests", &["shop/money.py"]);
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(answer["state"], "COMPLETED");
    let pending = &answer["completion"]["pending_proof"];
    assert_eq!(pending, &answer["outstanding"]);
    let claim = pending[0]["claim"].as_str().expect("a claim");
    assert!(claim.contains("Financial results"), "{answer}");
}

#[test]
fn a_check_that_proves_the_claim_leaves_nothing_pending() {
    let (code, answer) = finished("regression", &["shop/money.py"]);
    assert_eq!(code, Some(0), "{answer}");
    assert!(answer["completion"]["pending_proof"].is_null(), "{answer}");
}

/// The task still says LOW, because it began in a harmless file.
#[test]
fn work_that_grew_into_high_risk_is_refused() {
    let (code, answer) = finished("unit_tests", &["shop/money.py", "shop/auth.py"]);
    assert_eq!(code, Some(2), "{answer}");
    assert_eq!(answer["code"], "PROOF_DEBT", "{answer}");
    assert!(answer.to_string().contains("of HIGH risk"), "{answer}");
}

/// Nothing in the name of the file says that it decides who may do what.
#[test]
fn a_change_is_known_by_what_it_says() {
    let much = "def grant(user, permission): return permission\n".repeat(5);
    let (code, answer) = finished_with("unit_tests", &["shop/people.py"], &much);
    assert_eq!(code, Some(0), "{answer}");
    let claims = answer["outstanding"].to_string();
    assert!(claims.contains("Unauthorized callers"), "{answer}");
    let little = "def grant(user, permission): return permission\n";
    let (code, answer) = finished_with("unit_tests", &["shop/people.py"], little);
    assert_eq!(
        (code, &answer["outstanding"]),
        (Some(0), &serde_json::json!([]))
    );
}

/// The risk grows with what the change says too, as with the names of `shop/money.py` and
/// `shop/auth.py`.
#[test]
fn a_change_that_says_enough_of_two_things_is_of_high_risk() {
    let now = "def refund(user, permission): return permission\n".repeat(10);
    let (code, answer) = finished_with("unit_tests", &["shop/people.py"], &now);
    assert_eq!(code, Some(2), "{answer}");
    let reason = answer["reason"].as_str().expect("a reason");
    assert!(reason.contains("of HIGH risk"), "{reason}");
}

#[test]
fn a_refusal_says_in_words_what_is_needed() {
    let (_, answer) = finished("unit_tests", &["shop/money.py", "shop/auth.py"]);
    let needs = answer["needs"].as_array().expect("needs");
    assert_eq!(needs.len(), 2, "{answer}");
    let money = needs
        .iter()
        .find(|need| need["files"] == serde_json::json!(["shop/money.py"]))
        .expect("the claim about money");
    let said = |key: &str| money[key].as_str().expect("words").to_owned();
    assert!(said("asked_because").contains("money surface"), "{answer}");
    assert!(
        said("needed").contains("with regression in its name"),
        "{answer}"
    );
    let waive = format!("agentic assurance waive {}", said("obligation_id"));
    assert!(said("owner_can").starts_with(&waive), "{answer}");
    let reason = answer["reason"].as_str().expect("a reason");
    assert!(
        reason.contains("only where the request asks for it"),
        "{reason}"
    );
    assert!(reason.contains("Ask the owner"), "{reason}");
}

#[test]
fn a_request_with_points_is_complete_when_each_one_is_shown() {
    const KEY: &str = ".agentic/control/session";
    let project = Project::installed();
    let gate = r#"{"name": "unit_tests", "command": ["git", "--version"]}"#;
    project.write(
        "agentic.config.json",
        &format!(r#"{{"project": "shop", "gates": [{gate}]}}"#),
    );
    project.write(
        "docs/sales.md",
        "# Sales\n\n1. A sale has a discount.\n2. It ends.\n",
    );
    project.commit();
    let request = "Do docs/sales.md in shop/cart.py";
    let start = ["work", "start", request, "--session-out", KEY];
    let (_, said) = project.ask("agentic", &start);
    assert!(said.contains("  1. A sale has a discount."), "{said}");
    let (_, said) = project.ask("agentic", &[&start[..3], &["--json"]].concat());
    let answer: serde_json::Value = serde_json::from_str(&said).expect("JSON");
    let task = answer["data"]["task"]["id"].as_str().expect("a task");
    let held = ["--task", task, "--session-file", KEY];
    project.write("shop/cart.py", "def total(items):\n    return 1\n");
    let finish = [&["work", "finish"], &held[..]].concat();
    let (code, said) = project.ask("agentic", &finish);
    assert_eq!(code, Some(2), "{said}");
    assert!(said.contains("POINTS_UNPROVEN"), "{said}");
    let shown = [
        "--point",
        "1=HEAD",
        "--untested",
        "2",
        "--why",
        "it is said",
    ];
    let (code, said) = project.ask("agentic", &[&["work", "prove"], &held[..], &shown].concat());
    assert_eq!(code, Some(0), "{said}");
    let (code, said) = project.ask("agentic", &finish);
    assert_eq!(code, Some(0), "{said}");
    assert!(
        said.contains("no test shows these points of the request: 2"),
        "{said}"
    );
}

/// The identifiers of the index are random, so an order that comes from them shows here.
#[test]
fn the_same_request_gives_the_same_scope() {
    let scopes: Vec<serde_json::Value> = (0..3)
        .map(|_| {
            let project = Project::installed();
            let gate = r#"{"name": "unit_tests", "command": ["git", "--version"]}"#;
            let gates = format!(r#"{{"project": "shop", "gates": [{gate}]}}"#);
            project.write("agentic.config.json", &gates);
            for name in [
                "alpha", "beta", "gamma", "delta", "zeta", "eta", "iota", "kappa", "mu",
            ] {
                project.write(
                    &format!("shop/{name}.py"),
                    "def discount():\n    return 1\n",
                );
            }
            let much = "class A:\n    def discount(self):\n        return 1\n\n\nclass B:\n    def discount(self):\n        return 2\n";
            project.write("shop/zz.py", much);
            project.commit();
            let request = "Correct the discount of the shop";
            let (_, said) = project.ask("agentic", &["work", "start", request, "--json"]);
            let answer: serde_json::Value = serde_json::from_str(&said).expect("JSON");
            answer["data"]["task"]["scope"].clone()
        })
        .collect();
    assert_eq!(scopes[0][0], "shop/zz.py", "{scopes:?}");
    assert!(scopes.iter().all(|scope| *scope == scopes[0]), "{scopes:?}");
}

#[test]
fn a_directory_in_the_scope_leaves_place_for_its_files() {
    let project = Project::installed();
    project.write(
        "agentic.config.json",
        r#"{"project": "shop", "gates": [{"name": "unit_tests", "command": ["git", "--version"]}]}"#,
    );
    for name in ["a", "b", "c", "d", "e", "f"] {
        project.write(&format!("stock/{name}.py"), "x = 1\n");
    }
    project.commit();
    let start = ["work", "start", "Add a discount to shop/cart.py", "--json"];
    let (_, said) = project.ask("agentic", &[&start[..], &["--session-out", "s"]].concat());
    let answer: serde_json::Value = serde_json::from_str(&said).expect("JSON");
    let task = answer["data"]["task"]["id"].as_str().expect("a task");
    let held = ["--task", task, "--session-file", "s"];
    let more = ["--path", "stock", "--why", "the stock changes too"];
    let (code, said) = project.ask("agentic", &[&["work", "widen"], &held[..], &more].concat());
    assert_eq!(code, Some(0), "{said}");
    // Four for the file of the request, and twice the six of the directory.
    let said: String = said.split_whitespace().collect();
    assert!(said.contains(r#""max_files":16"#), "{said}");
}

#[test]
fn a_missing_input_is_named() {
    let project = Project::installed();
    let (code, said) = project.ask("agentic", &["migrate", "--input", "missing.json"]);
    assert_eq!(code, Some(2));
    assert!(said.contains("missing.json"), "{said}");
}

#[test]
fn an_input_that_is_not_json_is_named() {
    let project = Project::installed();
    project.write("broken.json", "{");
    let (code, said) = project.ask("agentic", &["migrate", "--input", "broken.json"]);
    assert_eq!(code, Some(2));
    assert!(said.contains("broken.json"), "{said}");
}

#[test]
fn an_agent_whose_session_cannot_be_kept_does_not_join() {
    let project = Project::installed();
    let session = project.0.join("missing/session.json");
    let join = ["agent", "join", "--session-file"];
    let (code, said) = project.ask(
        "agentic",
        &[&join[..], &[session.to_str().expect("UTF-8")]].concat(),
    );
    assert_ne!(code, Some(0), "{said}");
    let (_, status) = project.ask("agentic", &["status", "--json"]);
    assert!(status.contains(r#""agents":[]"#), "{status}");
}
