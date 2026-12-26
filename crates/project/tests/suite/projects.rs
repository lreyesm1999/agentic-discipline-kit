//! Whole commands on real projects: the same exit code, text, files and control state.

use crate::common::{Oracle, Rng, same, setting};
use adk_project::bootstrap::{self, initialize_project};
use adk_project::doctor::{self, doctor, doctor_root};
use adk_project::{Error, adapters, json as text, migration, preflight, readiness, repair};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// A folder that is removed with the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Scratch {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("adk-project-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Scratch(adk_project::files::resolve(&path).unwrap())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(root: &Path, name: &str, content: impl AsRef<[u8]>) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if path.is_dir() {
        fs::remove_dir_all(&path).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn remove(root: &Path, name: &str) {
    let path = root.join(name);
    if path.is_dir() {
        fs::remove_dir_all(path).unwrap();
    } else if path.exists() {
        fs::remove_file(path).unwrap();
    }
}

/// `git`, with the same commit identity and dates each time.
fn git(root: &Path, arguments: &[&str]) {
    let status = Command::new("git")
        .current_dir(root)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(["-c", "core.autocrlf=false"])
        .args(arguments)
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "git {arguments:?}");
}

fn repository(root: &Path) {
    git(root, &["init", "-q"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-qm", "start", "--allow-empty"]);
}

/// What a command answered: exit code, text, and whether it failed at all.
struct Answer {
    exit: i32,
    output: String,
    failed: bool,
}

/// The options of a command line, as the real command line will read them.
struct Arguments<'a>(&'a [String]);

impl Arguments<'_> {
    fn has(&self, flag: &str) -> bool {
        self.0.iter().any(|word| word == flag)
    }

    fn all(&self, option: &str) -> Vec<String> {
        let pairs = self.0.windows(2).filter(|pair| pair[0] == option);
        pairs.map(|pair| pair[1].clone()).collect()
    }

    fn one(&self, option: &str) -> Option<String> {
        self.all(option).pop()
    }
}

fn setup_command(root: &Path, words: &[String]) -> adk_project::Result<(i32, String)> {
    let given = Arguments(words);
    let machine = given.has("--json");
    let shown = |value: &Value| text::render(value) + "\n";
    let project = given.one("--project-root").or(given.one("--target"));
    let project = project.map_or(root.to_path_buf(), |path| root.join(path));
    Ok(match words[0].as_str() {
        "init" => {
            let adopt = given.has("--adopt").then_some(true);
            let names = given.all("--adapter");
            let depth = given.one("--max-depth");
            let options = bootstrap::Options {
                profiles: given.all("--profile"),
                profile_files: given
                    .all("--profile-file")
                    .iter()
                    .map(PathBuf::from)
                    .collect(),
                force: given.has("--force"),
                max_depth: depth.map_or(4, |depth| depth.parse().unwrap()),
                adapters: (!names.is_empty()).then_some(names),
                dry_run: given.has("--dry-run"),
                adopt: if given.has("--no-adopt") {
                    Some(false)
                } else {
                    adopt
                },
                rules_only: given.has("--rules-only"),
            };
            let result = initialize_project(&project, &options)?;
            let output = if machine {
                shown(&result)
            } else {
                bootstrap::render(&result)?
            };
            (bootstrap::exit_code(&result), output)
        }
        "adapters" if words[1] == "list" => (0, shown(&adapters::list(&project)?)),
        "adapters" => {
            let result = adapters::sync(&project, &given.all("--adapter"), given.has("--dry-run"))?;
            let output = if machine {
                shown(&result)
            } else {
                adapters::render(&result, &project)?
            };
            (0, output)
        }
        "doctor" => {
            let options = doctor::Options {
                config: given.one("--config").map(PathBuf::from),
                check_tools: given.has("--check-tools"),
                fast: given.has("--fast"),
            };
            let result = doctor(root, &options)?;
            let table = readiness::render(&result["readiness"]);
            let output = if machine { shown(&result) } else { table };
            (repair::exit_code(&result), output)
        }
        "repair" => {
            let place = doctor_root(root)?;
            let result = repair::apply(&place, given.has("--dry-run"), !given.has("--fast"))?;
            let output = if machine {
                shown(&result)
            } else {
                repair::render(&result)
            };
            (repair::exit_code(&result), output)
        }
        "migrate" => {
            let to = given.one("--to").unwrap_or("3.0".into());
            let (force, prune) = (given.has("--force"), given.has("--prune"));
            (0, shown(&migration::migrate(&project, &to, force, prune)?))
        }
        other => panic!("no such command: {other}"),
    })
}

fn rust(root: &Path, program: &str, words: &[String]) -> Answer {
    let failure = |output: Value| Answer {
        exit: 2,
        output: text::render(&output) + "\n",
        failed: true,
    };
    if program == "agentic-discipline" {
        return match setup_command(root, words) {
            Err(error) => failure(error.report()),
            Ok((exit, output)) => Answer {
                exit,
                output,
                failed: false,
            },
        };
    }
    let given = Arguments(words);
    match preflight::run(root, !given.has("--no-repair"), !given.has("--fast")) {
        Err(error) => failure(json!({"code": error.code(), "message": error.to_string()})),
        Ok(result) => {
            for (orchestration, git) in [(true, false), (false, true), (true, true)] {
                let refused = preflight::requires(&result, orchestration, git).is_err();
                assert_eq!(refused, !supports(&result, orchestration, git), "{result}");
            }
            Answer {
                exit: repair::exit_code(&result),
                output: preflight::render(&result),
                failed: false,
            }
        }
    }
}

/// Whether the mode is enough for work that needs these.
fn supports(result: &Value, orchestration: bool, git: bool) -> bool {
    let requirements = result["requirements"].as_array().unwrap();
    let works = |item: &Value| item["requirement"] == "git" && item["status"] == "PASS";
    let mode = result["mode"].as_str().unwrap();
    let enough = if orchestration { "FULL" } else { mode };
    mode != "BLOCKED" && mode == enough && (!git || requirements.iter().any(works))
}

/// Identities and moments differ from one run to the next.
fn mask(text: &str) -> String {
    static VARYING: LazyLock<Regex> = LazyLock::new(|| {
        let id = "-[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}";
        let hash = r#""payload_hash":"[0-9a-f]+""#;
        let moment = r#""last_reconcile":[0-9.e+]+"#;
        Regex::new(&format!("{id}|{hash}|{moment}")).unwrap()
    });
    VARYING.replace_all(text, "<varies>").into_owned()
}

/// The content of a state database, without identities, moments and what hashes them.
fn state(path: &Path) -> String {
    let copy = Scratch::new();
    for ending in ["", "-wal"] {
        let source = PathBuf::from(format!("{}{ending}", path.display()));
        if source.exists() {
            fs::copy(source, copy.0.join(format!("state.db{ending}"))).unwrap();
        }
    }
    let Ok(database) = rusqlite::Connection::open(copy.0.join("state.db")) else {
        return "unreadable".into();
    };
    let mut content = String::new();
    for query in [
        "SELECT key || '=' || value FROM meta ORDER BY key",
        "SELECT kind || ' ' || version || ' ' || payload FROM records ORDER BY rowid",
        "SELECT version || ' ' || knowledge_version || ' ' || payload FROM revisions ORDER BY rowid",
        "SELECT relation FROM edges ORDER BY rowid",
        "SELECT content FROM search ORDER BY rowid",
        "SELECT actor || ' ' || action || ' ' || payload FROM events ORDER BY seq",
        "SELECT sql FROM sqlite_schema WHERE sql NOT NULL ORDER BY name",
    ] {
        let rows = database.prepare(query).and_then(|mut statement| {
            let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>()
        });
        match rows {
            Ok(rows) => content += &(rows.join("\n") + "\n--\n"),
            Err(_) => return "unreadable".into(),
        }
    }
    mask(&content)
}

/// The text without the folder that the project is in, which differs between the sides. The
/// name of the project itself stays: it may be written in more than one way.
fn neutral(text: &str, root: &Path) -> String {
    let place = root.parent().unwrap().to_string_lossy();
    // Each layer of quotes, `repr` and JSON, doubles every `\\`.
    let once = place.replace('\\', "\\\\");
    text.replace(&once.replace('\\', "\\\\"), "<place>")
        .replace(&once, "<place>")
        .replace(&*place, "<place>")
}

/// Every file, folder and link of a project, with its content.
fn tree(root: &Path) -> BTreeMap<String, String> {
    fn walk(root: &Path, folder: &Path, found: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            // `git` keeps its own index, and SQLite its working files.
            if name == ".git" || name.ends_with("state.db-wal") || name.ends_with("state.db-shm") {
                continue;
            }
            let kind = entry.file_type().unwrap();
            let content = if kind.is_symlink() {
                format!("link to {}", fs::read_link(&path).unwrap().display())
            } else if kind.is_dir() {
                walk(root, &path, found);
                "folder".into()
            } else if name.ends_with("state.db") {
                neutral(&state(&path), root)
            } else {
                let bytes = fs::read(&path).unwrap();
                let text = match String::from_utf8(bytes) {
                    Ok(text) => text,
                    Err(error) => error.as_bytes().escape_ascii().to_string(),
                };
                neutral(&text, root)
            };
            #[cfg(unix)]
            let content = {
                use std::os::unix::fs::PermissionsExt;
                let mode = entry.metadata().unwrap().permissions().mode() & 0o7777;
                format!("{mode:o} {content}")
            };
            found.insert(name, content);
        }
    }
    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

/// Two equal projects, one for each side.
struct Pair {
    scratch: Scratch,
    name: String,
    label: String,
}

impl Pair {
    fn new(label: &str, name: &str, build: &dyn Fn(&Path)) -> Pair {
        let pair = Pair {
            scratch: Scratch::new(),
            name: name.into(),
            label: label.into(),
        };
        pair.change(&|root| {
            fs::create_dir_all(root).unwrap();
            build(root);
        });
        pair
    }

    fn root(&self, side: &str) -> PathBuf {
        self.scratch.0.join(side).join(&self.name)
    }

    fn change(&self, action: &dyn Fn(&Path)) {
        for side in ["py", "rs"] {
            action(&self.root(side));
        }
    }

    /// Runs one command on both sides and compares everything. `@/` in it is the project.
    fn run(&self, oracle: &mut Oracle, line: &str) -> Value {
        let (python, port) = (self.root("py"), self.root("rs"));
        let words = |root: &Path| -> Vec<String> {
            let place = format!("{}/", root.display());
            line.split(' ')
                .map(|word| word.replace("@/", &place))
                .collect()
        };
        let (all, own) = (words(&python), words(&port));
        let request = json!({"op": "run", "cwd": python, "program": all[0], "argv": all[1..]});
        let expected = oracle.ask(&request);
        let actual = rust(&port, &own[0], &own[1..]);
        let context = format!("{}: {line}", self.label);
        let mut output = neutral(expected["stdout"].as_str().unwrap(), &python);
        let mut answered = neutral(&actual.output, &port);
        if !expected["crash"].is_null() {
            // A traceback of Python is a reported failure here.
            assert!(actual.failed, "{context}: {expected} {answered}");
            assert_eq!(actual.exit, 2, "{context}");
            return expected;
        }
        if all[1] == "doctor" && actual.exit != 2 {
            let interpreter = Regex::new("(?m)^  \"python\": .*,$").unwrap();
            output = interpreter
                .replace(&output, "  \"python\": null,")
                .into_owned();
        }
        if all[0] == "agentic" && actual.failed {
            let read = |text: &str| -> Value { serde_json::from_str(text).unwrap() };
            let (theirs, ours) = (read(&output), read(&answered));
            output = format!("{} {}", theirs["code"], theirs["message"]);
            answered = format!("{} {}", ours["code"], ours["message"]);
        }
        // Python loses its own message: `[Errno None] None: PosixPath('...')`.
        let link = Regex::new(r"\[Errno None\] None: \w+Path\('(.*)'\)").unwrap();
        let output = link.replace(&output, "Cannot call rmtree on a symbolic link: '$1'");
        same(&answered, &output, &context);
        assert_eq!(json!(actual.exit), expected["exit"], "{context}: {output}");
        self.same_files(&context);
        expected
    }

    fn same_files(&self, context: &str) {
        let (theirs, ours) = (tree(&self.root("py")), tree(&self.root("rs")));
        let names = |tree: &BTreeMap<String, String>| tree.keys().cloned().collect::<Vec<_>>();
        assert_eq!(names(&ours), names(&theirs), "{context}");
        for (name, content) in &theirs {
            same(&ours[name], content, &format!("{context}: {name}"));
        }
    }
}

/// What tells a document of the kit from one of the person, which Python did not look at.
const MADE: &str = "Measurable claims are proved by execution, not narration.";
const PACKAGE: &str = r#"{"name": "x", "scripts": {"test": "t", "lint": "l", "build": "b"}}"#;

fn python_project(root: &Path) {
    write(root, "pyproject.toml", "[project]\nname = \"x\"\n");
    write(root, "src/x.py", "def f(a):\n    return a\n");
}

fn node_project(root: &Path) {
    write(root, "package.json", PACKAGE);
    write(root, "tsconfig.json", "{}");
    write(root, "src/index.ts", "export const f = (a: number) => a;\n");
    write(root, "node_modules/.bin/eslint", "");
    write(root, ".claude/settings.json", "{}");
    write(root, ".gitignore", "node_modules/\r\n");
}

fn dotnet_project(root: &Path) {
    write(root, "App.sln", "");
    write(root, "src/App/App.csproj", "<Project/>");
    write(
        root,
        "src/App/Program.cs",
        "class P { static void Main() {} }\n",
    );
    write(root, "bin/ignored.csproj", "");
    write(root, ".gitignore", "bin/");
}

/// Several kinds of project in one repository, with names that need care.
fn mixed_project(root: &Path) {
    write(root, "servicio ñ/pyproject.toml", "");
    write(root, "web 'ui'/package.json", "{\"scripts\": {}}");
    write(root, "web 'ui'/node_modules/x/package.json", "{}");
    write(root, "deep/a/b/c/d/e/package.json", "{}");
    write(root, "deep/a/App.csproj", "");
    write(root, "deep/a/b/Other.csproj", "");
    write(root, "docs/日本.md", "# T\n");
    write(root, "GEMINI.md", "# Mine\n\ntext\n\n\n");
    write(root, "AGENTS.md", "\u{feff}# Ours\r\n\r\nKeep this.\r\n");
    for folder in [".cursor", ".windsurf", ".agents", ".github"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
}

fn empty_project(_: &Path) {}

/// A project: what it is, the name of its folder and how it is made.
type Start = (&'static str, &'static str, fn(&Path));

const STARTS: [Start; 5] = [
    ("empty", "empty", empty_project),
    ("python", "my-app", python_project),
    ("node", "web.site", node_project),
    ("dotnet", "Solución", dotnet_project),
    ("mixed", "a b", mixed_project),
];

#[test]
fn the_life_of_a_project() {
    for_each(&STARTS, |oracle, &(label, name, build)| {
        for with_git in [true, false] {
            let label = format!("{label}, git {with_git}");
            let pair = Pair::new(&label, name, &|root| {
                build(root);
                if with_git {
                    repository(root);
                }
            });
            for line in [
                "agentic-discipline doctor --json",
                "agentic-discipline doctor",
                "agentic-discipline repair --dry-run",
                "agentic preflight --no-repair",
                "agentic-discipline init --dry-run",
                "agentic-discipline init --dry-run --json",
                "agentic-discipline init --json",
                "agentic-discipline doctor --json --check-tools",
                "agentic-discipline init",
                "agentic-discipline adapters list",
                "agentic-discipline adapters sync --json",
                "agentic-discipline adapters sync",
                "agentic-discipline repair",
                "agentic preflight",
            ] {
                pair.run(oracle, line);
            }
            pair.change(&|root| {
                write(root, "added é.py", "def g():\n    pass\n");
                write(root, "AGENTS.md", "mine\n");
                remove(root, ".agentic/skills");
            });
            for line in [
                "agentic-discipline doctor",
                "agentic-discipline doctor --json --fast",
                "agentic-discipline repair --dry-run --json",
                "agentic preflight --no-repair --fast",
                "agentic preflight",
                "agentic-discipline doctor --json",
                "agentic-discipline init --force --json",
                "agentic-discipline migrate --prune",
                "agentic-discipline migrate --force",
                "agentic-discipline repair --json",
            ] {
                pair.run(oracle, line);
            }
        }
    });
}

#[test]
fn every_choice_of_init() {
    let everything = "agentic-discipline init --adapter claude --adapter codex --adapter cursor \
                      --adapter windsurf --adapter copilot --adapter gemini --adapter chatgpt \
                      --adapter antigravity --adapter claude-plugin --adapter aider";
    let start = |root: &Path| {
        python_project(root);
        let gate = r#"{"name": "own", "command": ["git", "status"], "required": false}"#;
        let config = format!("{{\"project\": \"p\", \"gates\": [{gate}]}}");
        write(root, "own/config.json", config);
        write(
            root,
            "own/good.json",
            r#"{"id": " own ", "label": "Own ", "config": "config.json",
            "detectors": [{"pattern": "*.py", "confidence": true}]}"#,
        );
        write(
            root,
            "own/same.json",
            r#"{"id": "python", "label": "x", "config": "config.json"}"#,
        );
        write(
            root,
            "own/lost.json",
            r#"{"id": "a", "label": "x", "config": "none.json"}"#,
        );
        write(root, "own/bad.json", "{\"id\": }");
        write(root, "own/list.json", "[]");
        write(root, "own/blank.json", r#"{"id": "  "}"#);
        write(
            root,
            "own/shape.json",
            r#"{"id": "a", "label": "a", "config": "config.json",
            "detectors": {}}"#,
        );
        write(
            root,
            "own/item.json",
            r#"{"id": "a", "label": "a", "config": "config.json",
            "detectors": [1]}"#,
        );
        write(
            root,
            "own/sure.json",
            r#"{"id": "a", "label": "a", "config": "config.json",
            "detectors": [{"pattern": "a", "confidence": 1}, {"pattern": "b", "confidence": 2}]}"#,
        );
        write(
            root,
            "own/none.json",
            r#"{"id": "a", "label": "a", "config": "config.json",
            "detectors": [{"confidence": 1}]}"#,
        );
        write(
            root,
            "own/wrong.json",
            r#"{"id": "a", "label": "a", "config": "bad.json"}"#,
        );
        write(
            root,
            "own/odd.json",
            r#"{"id": "a", "label": "a", "config": "list.json"}"#,
        );
        repository(root);
    };
    let choices = [
        everything,
        "agentic-discipline init --rules-only",
        "agentic-discipline init --no-adopt --json",
        "agentic-discipline init --adopt",
        "agentic-discipline init --rules-only --dry-run --json",
        "agentic-discipline init --profile node --profile python --json",
        "agentic-discipline init --profile generic",
        "agentic-discipline init --profile python --profile python",
        "agentic-discipline init --profile unknown",
        "agentic-discipline init --max-depth 0",
        "agentic-discipline init --max-depth -1",
        "agentic-discipline init --target below/new --json",
        "agentic-discipline init --target own/good.json",
        "agentic-discipline init --target /",
        "agentic-discipline init --profile-file @/own/good.json --json",
        "agentic-discipline init --profile-file @/own/good.json --profile own",
        "agentic-discipline init --profile-file @/own/good.json --profile-file @/own/good.json",
        "agentic-discipline init --profile-file @/own/same.json",
        "agentic-discipline init --profile-file @/own/lost.json",
        "agentic-discipline init --profile-file @/own/bad.json",
        "agentic-discipline init --profile-file @/own/list.json",
        "agentic-discipline init --profile-file @/own/blank.json",
        "agentic-discipline init --profile-file @/own/shape.json",
        "agentic-discipline init --profile-file @/own/item.json",
        "agentic-discipline init --profile-file @/own/sure.json",
        "agentic-discipline init --profile-file @/own/none.json",
        "agentic-discipline init --profile-file @/own/wrong.json",
        "agentic-discipline init --profile-file @/own/odd.json",
        "agentic-discipline init --profile-file @/own/absent.json",
        "agentic-discipline init --profile-file @/own",
        "agentic-discipline adapters sync --adapter unknown",
        "agentic-discipline adapters sync --adapter claude-plugin",
        "agentic-discipline adapters sync --adapter chatgpt --dry-run",
        "agentic-discipline adapters sync --project-root absent",
        "agentic-discipline migrate --to 2.0",
        "agentic-discipline migrate --project-root absent",
    ];
    for_each(&choices, |oracle, line| {
        let pair = Pair::new("choice", "p", &start);
        for line in [
            line,
            "agentic-discipline doctor",
            line,
            "agentic-discipline init --rules-only --json",
            "agentic-discipline doctor --json",
            "agentic preflight",
            "agentic-discipline init --adopt --json",
        ] {
            pair.run(oracle, line);
        }
    });
}

/// One way in which an installed project goes wrong.
type Damage = (&'static str, fn(&Path));

fn edit(root: &Path, name: &str, change: impl Fn(String) -> String) {
    let path = root.join(name);
    let content = fs::read_to_string(&path).unwrap_or_default();
    write(root, name, change(content));
}

fn sql(root: &Path, statement: &str) {
    let path = root.join(".agentic/control/state.db");
    if path.is_file() {
        let database = rusqlite::Connection::open(path).unwrap();
        // The database of an earlier damage may not be one any more.
        let _ = database.execute_batch(statement);
    }
}

const DAMAGES: [Damage; 47] = [
    ("no master prompt", |root| {
        remove(root, ".agentic/MASTER_PROMPT.md")
    }),
    ("no schemas", |root| remove(root, ".agentic/schemas")),
    ("no payload", |root| remove(root, ".agentic")),
    ("no index", |root| remove(root, "AGENTS.md")),
    ("no quality configuration", |root| {
        remove(root, "agentic.config.json")
    }),
    ("one skill less", |root| {
        remove(root, ".agentic/skills/agentic-coding")
    }),
    ("fewer skills", |root| {
        for entry in fs::read_dir(root.join(".agentic/skills"))
            .into_iter()
            .flatten()
            .take(3)
        {
            fs::remove_dir_all(entry.unwrap().path()).unwrap();
        }
    }),
    ("edited skill", |root| {
        let folder = fs::read_dir(root.join(".agentic/skills"))
            .into_iter()
            .flatten()
            .next();
        if let Some(folder) = folder {
            fs::write(folder.unwrap().path().join("SKILL.md"), "changed\r\n").unwrap();
        }
    }),
    ("gates that are not JSON", |root| {
        write(root, "agentic.config.json", "{\"gates\": [}")
    }),
    ("gates of the wrong shape", |root| {
        write(root, "agentic.config.json", "[]")
    }),
    ("gates that break rules", |root| {
        let gates = r#"[{"name": "", "command": []}, {"name": "a", "command": "x",
            "parser": {"type": "regex", "metrics": {"m": "("}}}]"#;
        write(
            root,
            "agentic.config.json",
            format!("{{\"project\": 1, \"gates\": {gates}}}"),
        );
    }),
    ("gates in bad UTF-8", |root| {
        write(root, "agentic.config.json", b"{\"a\": \"\xff\"}")
    }),
    ("gates with a mark", |root| {
        write(root, "agentic.config.json", "\u{feff}{}")
    }),
    ("a gate as a line", |root| {
        let gates = r#"[{"name": "a", "command": "'no such' --x"}, {"name": "b", "command": "git x"},
            {"name": "c", "command": ["absent"], "required": false}]"#;
        write(
            root,
            "agentic.config.json",
            format!("{{\"project\": \"p\", \"gates\": {gates}}}"),
        );
    }),
    ("a gate with an open quote", |root| {
        let gates = r#"[{"name": "a", "command": "echo 'x"}]"#;
        write(
            root,
            "agentic.config.json",
            format!("{{\"project\": \"p\", \"gates\": {gates}}}"),
        );
    }),
    ("a blank gate", |root| {
        let gates = r#"[{"name": "a", "command": "  "}]"#;
        write(
            root,
            "agentic.config.json",
            format!("{{\"project\": \"p\", \"gates\": {gates}}}"),
        );
    }),
    ("gates in a folder", |root| {
        remove(root, "agentic.config.json");
        fs::create_dir_all(root.join("agentic.config.json")).unwrap();
    }),
    ("payload configuration not JSON", |root| {
        write(root, ".agentic/config.json", "{")
    }),
    ("payload configuration is a list", |root| {
        write(root, ".agentic/config.json", "[1]")
    }),
    ("payload configuration in bad UTF-8", |root| {
        write(root, ".agentic/config.json", b"\xfe")
    }),
    ("payload configuration in UTF-16", |root| {
        let text = "{\"schema_version\": \"3\"}".encode_utf16();
        write(
            root,
            ".agentic/config.json",
            text.flat_map(u16::to_le_bytes).collect::<Vec<u8>>(),
        );
    }),
    ("rules only", |root| {
        edit(root, ".agentic/config.json", |text| {
            text.replacen(
                '{',
                "{\"control\": {\"mode\": \"rules-only\", \"é\": 1.0},",
                1,
            )
        });
    }),
    ("unknown mode", |root| {
        edit(root, ".agentic/config.json", |text| {
            text.replacen('{', "{\"control\": [\"mode\"],", 1)
        });
    }),
    ("older schema", |root| {
        edit(root, ".agentic/config.json", |text| {
            text.replace("\"schema_version\": \"3\"", "\"schema_version\": \"2\"")
        });
    }),
    ("newer schema", |root| {
        edit(root, ".agentic/config.json", |text| {
            text.replace("\"schema_version\": \"3\"", "\"schema_version\": 4")
        });
    }),
    ("odd schema", |root| {
        edit(root, ".agentic/config.json", |text| {
            text.replace(
                "\"schema_version\": \"3\"",
                "\"schema_version\": [1.50, null]",
            )
        });
    }),
    ("older layout", |root| {
        for name in [
            "MASTER_PROMPT.md",
            "schemas/a.json",
            "skills/x/SKILL.md",
            "templates/t",
        ] {
            write(root, name, "old");
        }
        write(root, "config/risk-weights.json", "{}");
        write(root, "policies/own.md", "mine");
    }),
    ("part of the older layout", |root| {
        write(root, "config/risk-weights.json", "{}");
        write(root, "config/mine.json", "{}");
        write(root, "artifacts/evidence-ledger.jsonl", "");
    }),
    ("no state", |root| remove(root, ".agentic/control/state.db")),
    ("no control plane", |root| remove(root, ".agentic/control")),
    ("state that is no database", |root| {
        write(
            root,
            ".agentic/control/state.db",
            "not a database at all, but text ".repeat(99),
        );
    }),
    ("empty state", |root| {
        write(root, ".agentic/control/state.db", "")
    }),
    ("state of another version", |root| {
        sql(
            root,
            "UPDATE meta SET value = '99' WHERE key = 'schema_version'",
        );
    }),
    ("altered history", |root| {
        sql(
            root,
            "DROP TRIGGER events_no_update; UPDATE events SET action = 'x' WHERE seq = 2",
        );
    }),
    ("no history", |root| {
        sql(root, "DROP TRIGGER events_no_delete; DELETE FROM events")
    }),
    ("no events", |root| sql(root, "DROP TABLE events")),
    ("no project", |root| {
        sql(root, "DELETE FROM records WHERE kind = 'project'")
    }),
    ("no policy", |root| {
        sql(root, "DELETE FROM records WHERE kind = 'policy'")
    }),
    ("another place", |root| {
        // With its drive: a path without one is read from the folder of each process.
        let other = if cfg!(windows) { "C:/other" } else { "/other" };
        sql(
            root,
            &format!(
                "UPDATE records SET payload = replace(payload, '\"root\":\"', '\"root\":\"{other}')"
            ),
        );
    }),
    ("never indexed", |root| {
        sql(
            root,
            "PRAGMA foreign_keys = OFF; DELETE FROM records WHERE kind = 'entity'",
        );
    }),
    ("changed files", |root| {
        write(root, "src/x.py", "def other():\n    pass\n")
    }),
    ("no version control", |root| remove(root, ".git")),
    ("generated files left behind", |root| {
        write(root, ".claude/skills/agentic-old/SKILL.md", MADE);
        write(root, ".claude/skills/agentic-loose.md", MADE);
        write(root, ".claude/skills/mine/SKILL.md", "mine");
        write(root, ".cursor/rules/agentic-old.mdc", MADE);
    }),
    ("index with marks out of order", |root| {
        let (start, end) = ("managed:start -->", "managed:end -->");
        let mark = "<!-- agentic-discipline:";
        write(
            root,
            "AGENTS.md",
            format!("a\n{mark}{end}\nb\n{mark}{start}\nc\n"),
        );
    }),
    ("index in bad UTF-8", |root| {
        write(root, "AGENTS.md", b"caf\xe9 \xff\n")
    }),
    ("ignore rules with part of the block", |root| {
        write(
            root,
            ".gitignore",
            "a\r\n# Agentic Discipline managed outputs\r\nartifacts/\r\n\r\nb",
        );
    }),
    ("a manifest that is a list", |root| {
        remove(root, "agentic.config.json");
        write(root, "package.json", "{\"scripts\": [\"test\"]}");
    }),
];

const REPAIRS: [&str; 9] = [
    "agentic-discipline doctor --json --check-tools",
    "agentic-discipline doctor",
    "agentic-discipline repair --dry-run",
    "agentic preflight --no-repair",
    "agentic preflight",
    "agentic-discipline repair --json",
    "agentic-discipline adapters sync",
    "agentic-discipline init --json",
    "agentic-discipline migrate --prune",
];

fn committed(root: &Path) {
    python_project(root);
    repository(root);
}

impl Pair {
    /// Each side installs its own. A state database written by one is not read by the other:
    /// they may write a time that is half way between two texts differently, and so its hash.
    fn installed(oracle: &mut Oracle, label: &str) -> Pair {
        let pair = Pair::new(label, "p", &committed);
        pair.run(oracle, "agentic-discipline init");
        pair
    }
}

/// Runs `check` for each item, on a few threads with an oracle each.
fn for_each<T: Sync>(items: &[T], check: impl Fn(&mut Oracle, &T) + Sync) {
    let next = AtomicU32::new(0);
    let work = || {
        let mut oracle = Oracle::start();
        while let Some(item) = items.get(next.fetch_add(1, Ordering::Relaxed) as usize) {
            check(&mut oracle, item);
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(work);
        }
    });
}

#[test]
fn every_damage_alone() {
    for_each(&DAMAGES, |oracle, (label, damage)| {
        // Seen first and then repaired, and repaired by each command that repairs.
        let pair = Pair::installed(oracle, label);
        pair.change(damage);
        for line in REPAIRS {
            pair.run(oracle, line);
        }
        for line in REPAIRS[5..]
            .iter()
            .chain(&["agentic-discipline init --force"])
        {
            let pair = Pair::installed(oracle, label);
            pair.change(damage);
            pair.run(oracle, line);
            pair.run(oracle, "agentic-discipline doctor --json");
        }
    });
}

#[test]
fn damages_together() {
    let mut oracle = Oracle::start();
    let mut rng = Rng(setting("ADK_DIFF_SEED", 210) ^ 7);
    for case in 0..setting("ADK_DIFF_PROJECTS", 12) {
        let (kind, name, build) = *rng.pick(&STARTS);
        let mut label = format!("case {case}, {kind}");
        let install = rng.below(5) > 0;
        let pair = Pair::new(&label, name, &|root| {
            build(root);
            repository(root);
        });
        if install {
            pair.run(&mut oracle, "agentic-discipline init");
        }
        for _ in 0..4 {
            for _ in 0..=rng.below(2) {
                let (damage, apply) = *rng.pick(&DAMAGES);
                label += &format!(", {damage}");
                pair.change(&apply);
            }
            let line = *rng.pick(&REPAIRS);
            label += &format!(", then {line}");
            eprintln!("{label}");
            let answer = pair.run(&mut oracle, line);
            if !answer["crash"].is_null() {
                break;
            }
        }
    }
}

#[test]
fn a_configuration_chosen_by_hand() {
    let mut oracle = Oracle::start();
    let pair = Pair::installed(&mut oracle, "--config");
    pair.change(&|root| {
        write(root, "other.json", "{\"project\": \"p\", \"gates\": []}");
        fs::create_dir_all(root.join("src/below")).unwrap();
    });
    for line in [
        "agentic-discipline doctor --json --config @/other.json",
        "agentic-discipline doctor --json --config @/absent.json --check-tools",
        "agentic-discipline doctor --json --config @/src",
        "agentic-discipline doctor --config @/agentic.config.json --check-tools --json",
    ] {
        pair.run(&mut oracle, line);
    }
}

/// Links in the places that the commands write to.
#[cfg(unix)]
#[test]
fn links() {
    use std::os::unix::fs::symlink;
    let mut oracle = Oracle::start();
    let links: [Damage; 6] = [
        ("control", |root| {
            fs::create_dir_all(root.join("elsewhere")).unwrap();
            fs::create_dir_all(root.join(".agentic")).unwrap();
            symlink("../elsewhere", root.join(".agentic/control")).unwrap();
        }),
        ("payload", |root| {
            fs::create_dir_all(root.join("elsewhere")).unwrap();
            symlink("elsewhere", root.join(".agentic")).unwrap();
        }),
        ("index", |root| {
            write(root, "docs/agents.md", "# Mine\n");
            symlink("docs/agents.md", root.join("AGENTS.md")).unwrap();
        }),
        ("nowhere", |root| {
            symlink("absent", root.join("agentic.config.json")).unwrap();
            symlink("absent", root.join(".gitignore")).unwrap();
        }),
        ("projects", |root| {
            write(root, "real/package.json", PACKAGE);
            symlink("real", root.join("also")).unwrap();
            symlink("pyproject.toml", root.join("Link.csproj")).unwrap();
        }),
        ("legacy", |root| {
            write(root, "mine/SKILL.md", "x");
            symlink("mine", root.join("skills")).unwrap();
            symlink("pyproject.toml", root.join("MASTER_PROMPT.md")).unwrap();
        }),
    ];
    for (label, link) in links {
        for line in [
            "agentic-discipline init --json",
            "agentic-discipline migrate --prune",
            "agentic-discipline repair",
            "agentic preflight",
        ] {
            let pair = Pair::new(&format!("link: {label}"), "p", &|root| {
                python_project(root);
                link(root);
                repository(root);
            });
            pair.run(&mut oracle, line);
            pair.run(&mut oracle, "agentic-discipline doctor --json");
            pair.run(&mut oracle, "agentic-discipline init --force --json");
        }
    }
}

/// Files and folders that the process may not read or write.
#[cfg(unix)]
#[test]
fn permissions() {
    use std::os::unix::fs::PermissionsExt;
    let mut oracle = Oracle::start();
    let places: [&str; 6] = [
        ".",
        ".agentic",
        "src",
        "AGENTS.md",
        ".gitignore",
        ".agentic/config.json",
    ];
    for place in places {
        for mode in [0o000, 0o500] {
            let allow = |root: &Path, mode: u32| {
                fs::set_permissions(root.join(place), fs::Permissions::from_mode(mode)).unwrap();
            };
            let pair = Pair::installed(&mut oracle, &format!("{place} {mode:o}"));
            if place == "." && mode == 0 {
                continue;
            }
            for line in [
                "agentic-discipline init --force",
                "agentic-discipline doctor --json",
            ] {
                let request = |root: &Path| {
                    let words: Vec<&str> = line.split(' ').collect();
                    json!({"op": "run", "cwd": root, "program": words[0], "argv": words[1..]})
                };
                pair.change(&|root| allow(root, mode));
                let words: Vec<String> = line.split(' ').skip(1).map(str::to_owned).collect();
                let theirs = oracle.ask(&request(&pair.root("py")));
                let ours = rust(&pair.root("rs"), "agentic-discipline", &words);
                pair.change(&|root| allow(root, if place.contains("md") { 0o644 } else { 0o755 }));
                if theirs["crash"].is_null() {
                    assert_eq!(json!(ours.exit), theirs["exit"], "{}: {line}", pair.label);
                } else {
                    assert!(ours.failed, "{}: {line}", pair.label);
                }
            }
        }
    }
}

#[test]
fn the_source_tree_of_the_kit_is_left_alone() {
    let scratch = Scratch::new();
    write(&scratch.0, "AGENTS.md", "");
    write(&scratch.0, "disciplines/x/SKILL.md", "");
    write(&scratch.0, "config/profiles/x.json", "");
    let before = tree(&scratch.0);
    match initialize_project(&scratch.0, &bootstrap::Options::default()) {
        Err(Error::Agentic(message)) => {
            assert_eq!(message, "refusing to bootstrap the kit into itself");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(tree(&scratch.0), before);
}
