//! `adk skills` end to end: the real executable, in temporary projects.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

const LOCK: &str = ".agentic/skills.lock.json";
const RESEARCH: &str = ".agents/skills/research/SKILL.md";

/// A path that Cargo gave when building. It can be set again when running, for a test that
/// was built on another system.
fn cargo(variable: &str, built: &str) -> String {
    std::env::var(variable).unwrap_or(built.into())
}

struct Project(TempDir);

impl Project {
    fn new() -> Self {
        let project = Self(TempDir::new().unwrap());
        project.put("README.md", "mine\n");
        project
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn put(&self, path: &str, content: &str) {
        put(self.0.path(), path, content);
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(cargo("CARGO_BIN_EXE_adk", env!("CARGO_BIN_EXE_adk")))
            .args(["skills", "--project"])
            .arg(self.0.path())
            .args(arguments)
            .output()
            .unwrap()
    }

    /// Run with `--json` and expect this exit code.
    fn json(&self, code: i32, arguments: &[&str]) -> Value {
        let output = self.run(&[arguments, &["--json"]].concat());
        assert_eq!(output.status.code(), Some(code), "{arguments:?} {output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            (&value["format"], &value["command"]),
            (&json!(1), &json!(arguments[0]))
        );
        value
    }

    /// Run without `--json` and return both outputs.
    fn text(&self, code: i32, arguments: &[&str]) -> String {
        let output = self.run(arguments);
        assert_eq!(output.status.code(), Some(code), "{arguments:?} {output:?}");
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    }

    /// Everything in the project: file contents, and `None` for directories.
    fn snapshot(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut found = BTreeMap::new();
        let mut open = vec![self.0.path().to_path_buf()];
        while let Some(directory) = open.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                let content = path.is_file().then(|| fs::read(&path).unwrap());
                if content.is_none() {
                    open.push(path.clone());
                }
                found.insert(path, content);
            }
        }
        found
    }

    /// The snapshot without the directory in which the engine keeps its own state.
    fn view(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut view = self.snapshot();
        let state = self.path(".agentic/skills-state");
        view.retain(|path, _| !path.starts_with(&state) && *path != self.path(".agentic"));
        view
    }

    fn installed(&self) -> BTreeSet<String> {
        let status = self.json(0, &["status"]);
        let skills = status["skills"].as_array().unwrap();
        let ids = skills.iter().map(|skill| skill["id"].as_str().unwrap());
        ids.map(String::from).collect()
    }
}

fn put(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// A catalogue of synthetic skills: `one`, which needs `two`, and `three`.
struct External(TempDir);

impl External {
    fn new() -> Self {
        let registry = Self(TempDir::new().unwrap());
        registry.skill("one", json!({"dependencies": ["two"]}), "one\n");
        registry.skill("two", json!({}), "two\n");
        registry.skill("three", json!({}), "three\n");
        registry
    }

    fn skill(&self, id: &str, fields: Value, text: &str) {
        let mut manifest = json!({
            "id": id, "name": id, "version": "1.0.0", "description": "Synthetic.",
            "category": "quality", "entrypoint": "SKILL.md",
            "compatibility": {
                "agents": ["codex"], "platforms": ["windows", "linux", "macos"],
            },
            "dependencies": [], "conflicts": [], "files": ["SKILL.md", "manifest.json"],
        });
        for (field, value) in fields.as_object().unwrap() {
            manifest[field] = value.clone();
        }
        let manifest = manifest.to_string();
        put(
            self.0.path(),
            &format!("skills/{id}/manifest.json"),
            &manifest,
        );
        put(self.0.path(), &format!("skills/{id}/SKILL.md"), text);
    }

    fn path(&self) -> &str {
        self.0.path().to_str().unwrap()
    }
}

fn with<'a>(arguments: &[&'a str], more: &[&'a str]) -> Vec<&'a str> {
    [arguments, more].concat()
}

fn repository_registry() -> PathBuf {
    Path::new(&cargo("CARGO_MANIFEST_DIR", env!("CARGO_MANIFEST_DIR"))).join("../../registry")
}

/// Install from an external catalogue as a person would: read the plan, approve it.
fn install_external(project: &Project, registry: &External, skill: &str) {
    let install = [
        "install",
        skill,
        "--agent",
        "codex",
        "--registry",
        registry.path(),
    ];
    let digest = project.json(0, &install)["approval_digest"].clone();
    let approve = ["--apply", "--approve", digest.as_str().unwrap()];
    project.json(0, &[&install[..], &approve].concat());
}

#[test]
fn the_catalogue_is_inside_the_executable() {
    let project = Project::new();
    let folders = fs::read_dir(repository_registry().join("skills")).unwrap();
    let folders: BTreeSet<String> = folders
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let list = project.json(0, &["list"]);
    let listed = list["skills"].as_array().unwrap();
    let listed: BTreeSet<String> = listed
        .iter()
        .map(|skill| skill["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(listed, folders);

    // Every file, byte for byte.
    let all: Vec<&str> = listed.iter().map(String::as_str).collect();
    let install = [&["install"], &all[..], &["--agent", "codex", "--apply"]].concat();
    let plan = project.json(0, &install);
    assert_eq!(plan["applied"], true);
    let files = plan["files"].as_array().unwrap();
    assert!(files.len() > all.len() * 2);
    for file in files {
        let path = file["path"].as_str().unwrap();
        let source = path.replacen(".agents", repository_registry().to_str().unwrap(), 1);
        assert_eq!(
            fs::read(project.path(path)).unwrap(),
            fs::read(source).unwrap(),
            "{path}"
        );
    }
}

#[test]
fn it_needs_no_other_program_and_leaves_nothing_behind() {
    let project = Project::new();
    let temporary = TempDir::new().unwrap();
    let mut command = Command::new(cargo("CARGO_BIN_EXE_adk", env!("CARGO_BIN_EXE_adk")));
    command.env_clear().current_dir(project.0.path());
    for variable in ["TMPDIR", "TMP", "TEMP"] {
        command.env(variable, temporary.path());
    }
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("SystemRoot", root);
    }
    let install = [
        "skills", "install", "research", "--agent", "codex", "--apply",
    ];
    let output = command.args(install).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(project.path(RESEARCH).is_file());
    assert_eq!(fs::read_dir(temporary.path()).unwrap().count(), 0);
}

#[test]
fn searching_and_showing() {
    let project = Project::new();
    let found = project.json(0, &["list", "MERGE", "conflicts"]);
    assert_eq!(found["skills"][0]["id"], "resolving-merge-conflicts");
    assert_eq!(found["skills"].as_array().unwrap().len(), 1);
    assert_eq!(
        project.json(0, &["list", "no-such-word"])["skills"],
        json!([])
    );

    let shown = project.json(0, &["show", "headroom-runtime"])["skill"].clone();
    assert_eq!(shown["license"], "MIT");
    assert_eq!(shown["provenance"]["lineage"][0]["license"], "Apache-2.0");
    assert_eq!(shown["conditions"].as_array().unwrap().len(), 3);
    assert_eq!(shown["installed_version"], Value::Null);
    let text = project.text(0, &["show", "context-efficiency"]);
    for part in [
        "Licence: MIT",
        "Installs also: ",
        "Condition: ",
        "Not evaluated",
    ] {
        assert!(text.contains(part), "{text}");
    }

    // An alias leads to the skill; a version cannot be chosen.
    assert_eq!(
        project.json(0, &["show", "context7-research"])["skill"]["id"],
        "research"
    );
    let refusal = project.json(1, &["show", "research@1.0.0"]);
    assert_eq!(refusal["error"]["code"], "VERSION_NOT_SUPPORTED");
    assert_eq!(
        project.json(1, &["show", "nothing"])["error"]["code"],
        "UNKNOWN_SKILL"
    );
}

#[test]
fn licences_are_printed() {
    let project = Project::new();
    let text = project.text(0, &["licenses"]);
    let notice = fs::read_to_string(repository_registry().join("NOTICE")).unwrap();
    for line in notice.lines() {
        assert!(text.contains(line), "{line}");
    }
    assert!(text.starts_with("MIT License"));
    let registry = External::new();
    let own = project.json(0, &["licenses", "--registry", registry.path()]);
    assert_eq!(
        (&own["license"], &own["notice"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn nothing_is_written_without_apply() {
    let project = Project::new();
    let untouched = project.snapshot();
    let install = ["install", "context-efficiency", "--agent", "codex"];
    let plan = project.json(0, &install);
    assert_eq!(plan["applied"], false);
    assert_eq!(plan["clean"], true);
    assert_eq!(plan["needs_approval"], false);
    assert_eq!(plan["skills"].as_array().unwrap().len(), 5);
    let text = project.text(0, &install);
    for part in [
        "(requested)",
        "(dependency)",
        "Licence: MIT",
        "add      .agents/skills/handoff/SKILL.md",
        "--apply",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    project.text(0, &["list"]);
    project.text(0, &["show", "research"]);
    project.text(0, &["status"]);
    project.text(0, &["licenses"]);
    project.text(0, &["recover"]);
    project.text(0, &["forget-history"]);
    assert_eq!(project.snapshot(), untouched);

    project.json(0, &[&install[..], &["--apply"]].concat());
    let installed = project.snapshot();
    project.text(0, &["install", "research"]);
    project.text(0, &["update"]);
    project.text(0, &["uninstall", "--all"]);
    project.text(0, &["uninstall", "context-efficiency"]);
    project.text(0, &["rollback"]);
    project.text(0, &["status"]);
    assert_eq!(project.snapshot(), installed);
}

#[test]
fn a_skill_that_an_agent_may_start_unasked_is_reported_first() {
    let project = Project::new();
    let before = project.snapshot();
    let claude = ["install", "research", "--agent", "claude-code"];
    assert_eq!(project.json(0, &claude)["warnings"], json!([]));

    let external = External::new();
    let warning = "Warning: Claude Code can start .claude/skills/three on its own: ";
    let install = ["install", "three", "--agent", "claude-code"];
    let plan = project.text(0, &with(&install, &["--registry", external.path()]));
    assert!(plan.contains(warning), "{plan}");

    let plan = project.text(0, &["install", "research", "--agent", "antigravity"]);
    let warning = "Warning: Antigravity can start the skills in .agent/skills on its own: ";
    assert!(plan.contains(warning), "{plan}");
    assert_eq!(project.snapshot(), before);
}

/// A project whose skill got the switch for Claude Code with its last update.
fn updated_to_be_safe() -> Project {
    let (project, registry) = (Project::new(), External::new());
    let mut command = vec!["install", "three", "--agent", "claude-code"];
    for text in [
        "three\n",
        "---\ndisable-model-invocation: true\n---\nthree\n",
    ] {
        registry.skill("three", json!({}), text);
        let from = with(&command, &["--registry", registry.path()]);
        let digest = project.json(0, &from)["approval_digest"].clone();
        let approve = ["--apply", "--approve", digest.as_str().unwrap()];
        project.json(0, &with(&from, &approve));
        command = vec!["update"];
    }
    project
}

const UNSAFE: &str = "Claude Code can start .claude/skills/three on its own: \
                      .claude/skills/three/SKILL.md does not clearly turn that off";

#[test]
fn a_rollback_says_first_which_skills_may_start_unasked() {
    let project = updated_to_be_safe();
    let before = project.snapshot();
    let has = |warnings: &Value| warnings.as_array().unwrap().contains(&json!(UNSAFE));
    assert!(has(&project.json(0, &["rollback"])["warnings"]));
    let text = project.text(0, &["rollback"]);
    assert!(text.contains(&format!("Warning: {UNSAFE}\n")), "{text}");
    assert_eq!(project.snapshot(), before);

    assert!(has(&project.json(0, &["rollback", "--apply"])["warnings"]));
    let returned = fs::read(project.path(".claude/skills/three/SKILL.md")).unwrap();
    assert_eq!(returned, b"three\n");
    assert_eq!(project.json(0, &["rollback"])["warnings"], json!([]));
}

#[test]
fn a_recovery_says_which_skills_may_start_unasked() {
    for finished in [false, true] {
        let project = updated_to_be_safe();
        interrupt(&project, finished);
        let text = project.text(0, &["recover"]);
        assert_eq!(text.contains(UNSAFE), !finished, "{text}");

        let project = updated_to_be_safe();
        interrupt(&project, finished);
        let recovered = project.json(0, &["recover"]);
        let warnings = recovered["warnings"].as_array().unwrap();
        assert_eq!(warnings.contains(&json!(UNSAFE)), !finished);
        assert_eq!(project.json(0, &["recover"])["warnings"], json!([]));
    }
}

#[test]
fn installing_twice_changes_nothing() {
    let project = Project::new();
    let install = ["install", "research", "--agent", "codex", "--apply"];
    project.json(0, &install);
    let before = project.view();
    let again = project.json(0, &install);
    assert_eq!(
        again["summary"]["unchanged"],
        again["files"].as_array().unwrap().len()
    );
    assert_eq!(project.view(), before);
    assert!(project.text(0, &["update"]).contains("Nothing to do."));
}

#[test]
fn a_place_must_be_named_once() {
    let project = Project::new();
    let refusal = project.json(1, &["install", "research"]);
    assert_eq!(refusal["error"]["code"], "NO_DESTINATION");
    assert!(
        refusal["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("--agent")
    );
    project.json(
        0,
        &[
            "install",
            "research",
            "--destination",
            "tools/skills",
            "--apply",
        ],
    );
    // The next one goes to the same place, and a new place receives both.
    project.json(0, &["install", "teach", "--apply"]);
    assert!(project.path("tools/skills/teach/SKILL.md").is_file());
    project.json(
        0,
        &["install", "teach", "--agent", "claude-code", "--apply"],
    );
    for path in ["tools", ".claude"] {
        for skill in ["research", "teach"] {
            assert!(
                project
                    .path(&format!("{path}/skills/{skill}/SKILL.md"))
                    .is_file()
            );
        }
    }
    let refusal = project.json(1, &["install", "wizard", "--destination", "../out"]);
    assert_eq!(refusal["error"]["code"], "UNSAFE_PATH");
}

#[test]
fn an_edited_file_is_never_overwritten() {
    let project = Project::new();
    project.json(0, &["install", "research", "--agent", "codex", "--apply"]);
    project.put(RESEARCH, "edited\n");
    fs::remove_file(project.path(".agents/skills/research/agents/openai.yaml")).unwrap();
    let before = project.snapshot();

    let status = project.json(3, &["status"]);
    let files = status["skills"][0]["files"].as_array().unwrap();
    let state = |end: &str| {
        let mut files = files.iter();
        let file = files.find(|file| file["path"].as_str().unwrap().ends_with(end));
        file.unwrap()["state"].clone()
    };
    assert_eq!(state("SKILL.md"), "edited");
    assert_eq!(state("openai.yaml"), "missing");
    assert_eq!(state("manifest.json"), "intact");

    for command in [
        &["update"][..],
        &["uninstall", "--all"],
        &["install", "teach"],
    ] {
        assert_eq!(project.json(3, command)["conflicts"][0]["path"], RESEARCH);
        let refusal = project.json(3, &[command, &["--apply"]].concat());
        assert_eq!(refusal["error"]["code"], "PLAN_HAS_CONFLICTS");
        assert_eq!(refusal["applied"], false);
    }
    assert!(
        project
            .text(3, &["update"])
            .contains("Conflict: Local modification")
    );
    assert_eq!(project.snapshot(), before);
}

#[test]
fn a_foreign_file_is_a_conflict() {
    let project = Project::new();
    project.put(RESEARCH, "mine\n");
    let before = project.snapshot();
    let install = ["install", "research", "--agent", "codex", "--apply"];
    let text = project.text(3, &install);
    assert!(text.contains("Conflict: Unmanaged file"), "{text}");
    assert!(text.contains("adk: PLAN_HAS_CONFLICTS"), "{text}");
    assert_eq!(project.snapshot(), before);
}

#[test]
fn uninstalling_some_or_all() {
    let project = Project::new();
    let before = project.view();
    assert_eq!(
        project.json(1, &["update"])["error"]["code"],
        "NOT_INSTALLED"
    );
    project.json(
        0,
        &[
            "install",
            "context-efficiency",
            "teach",
            "--agent",
            "codex",
            "--apply",
        ],
    );

    let refusal = project.json(1, &["uninstall", "handoff", "--apply"]);
    assert_eq!(refusal["error"]["code"], "STILL_NEEDED");
    let message = refusal["error"]["message"].as_str().unwrap();
    assert_eq!(message, "handoff is needed by context-efficiency");
    let refusal = project.json(1, &["uninstall", "wizard"]);
    assert_eq!(refusal["error"]["code"], "NOT_INSTALLED");

    project.json(
        0,
        &["uninstall", "context-efficiency", "handoff", "--apply"],
    );
    let left = [
        "graph-first-discovery",
        "headroom-runtime",
        "teach",
        "writing-for-agents",
    ];
    assert_eq!(project.installed(), left.map(String::from).into());
    assert!(!project.path(".agents/skills/handoff").exists());

    project.json(0, &["uninstall", "--all", "--apply"]);
    assert_eq!(project.view(), before);
    assert_eq!(project.json(0, &["status"])["skills"], json!([]));
    // clap refuses these: neither a name nor --all, and both.
    assert_eq!(project.run(&["uninstall"]).status.code(), Some(2));
    assert_eq!(
        project.run(&["uninstall", "teach", "--all"]).status.code(),
        Some(2)
    );
}

#[test]
fn an_external_catalogue_needs_the_digest_of_its_exact_content() {
    let project = Project::new();
    let registry = External::new();
    let install = [
        "install",
        "one",
        "--agent",
        "codex",
        "--registry",
        registry.path(),
    ];
    let install_now = with(&install, &["--apply"]);
    let before = project.snapshot();

    let plan = project.json(0, &install);
    assert_eq!(
        (&plan["external"], &plan["needs_approval"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(plan["skills"][0]["license"], Value::Null);
    let digest = plan["approval_digest"].as_str().unwrap().to_string();
    assert!(
        project
            .text(0, &install)
            .contains(&format!("Approval digest: {digest}"))
    );

    let refusal = project.json(4, &install_now);
    assert_eq!(refusal["error"]["code"], "NOT_APPROVED");
    let wrong = digest.replace(|c: char| c.is_ascii_digit(), "0");
    project.json(4, &with(&install_now, &["--approve", &wrong]));
    // There is no way to accept without naming the content.
    for flag in ["--yes", "--force"] {
        assert_eq!(
            project.run(&with(&install_now, &[flag])).status.code(),
            Some(2)
        );
    }
    registry.skill("two", json!({}), "two, changed after the review\n");
    project.json(4, &with(&install_now, &["--approve", &digest]));
    assert_eq!(project.snapshot(), before);

    registry.skill("two", json!({}), "two\n");
    let done = project.json(0, &with(&install_now, &["--approve", &digest]));
    assert_eq!(done["applied"], true);
    let lock = fs::read_to_string(project.path(LOCK)).unwrap();
    assert!(lock.contains(r#""type": "folder""#));
    // The lockfile is shared, so it does not say where the directory was.
    let name = Path::new(registry.path()).file_name().unwrap();
    assert!(!lock.contains(name.to_str().unwrap()));
}

#[test]
fn updating_from_an_external_catalogue() {
    let project = Project::new();
    let registry = External::new();
    install_external(&project, &registry, "one");
    let from = ["--registry", registry.path()];
    let old = project.view();
    registry.skill("two", json!({"version": "1.1.0"}), "two, new\n");
    let status = project.json(0, &[&["status"], &from[..]].concat());
    assert_eq!(status["skills"][1]["version"], "1.0.0");
    assert_eq!(status["skills"][1]["catalogue_version"], "1.1.0");
    assert!(
        status["context"]["totals"]["entrypointCharacters"]
            .as_u64()
            .unwrap()
            > 0
    );
    // Without the catalogue there is nothing to compare or measure with.
    let status = project.json(0, &["status"]);
    assert_eq!(status["skills"][1]["catalogue_version"], Value::Null);
    assert_eq!(status["context"], Value::Null);

    let update = [&["update"], &from[..]].concat();
    let text = project.text(0, &update);
    assert!(text.contains("Skill two 1.0.0 -> 1.1.0"), "{text}");
    project.json(4, &[&update[..], &["--apply"]].concat());
    let digest = project.json(0, &update)["approval_digest"].clone();
    let approve = ["--apply", "--approve", digest.as_str().unwrap()];
    project.json(0, &[&update[..], &approve].concat());
    let two = project.path(".agents/skills/two/SKILL.md");
    assert_eq!(fs::read_to_string(&two).unwrap(), "two, new\n");
    let new = project.view();

    // One step back, and forth again.
    assert_eq!(project.json(0, &["rollback"])["applied"], false);
    assert_eq!(project.view(), new);
    project.json(0, &["rollback", "--apply"]);
    assert_eq!(project.view(), old);
    project.json(0, &["rollback", "--apply"]);
    assert_eq!(project.view(), new);
    assert_eq!(project.json(0, &["status"])["rollback"], "available");
    project.json(0, &["forget-history"]);
    assert_eq!(project.json(0, &["status"])["rollback"], "none");
    assert_eq!(
        project.json(1, &["rollback"])["error"]["code"],
        "NO_HISTORY"
    );
}

#[test]
fn a_project_has_one_source() {
    let project = Project::new();
    let registry = External::new();
    let from = ["--registry", registry.path()];
    // The same id in both catalogues must not turn one into the other.
    registry.skill("research", json!({}), "not the real one\n");
    install_external(&project, &registry, "research");
    let before = project.snapshot();
    for command in [&["update", "--apply"][..], &["install", "teach", "--apply"]] {
        assert_eq!(project.json(1, command)["error"]["code"], "SOURCE_MISMATCH");
    }
    assert_eq!(project.snapshot(), before);
    project.json(0, &["uninstall", "--all", "--apply"]);
    project.json(0, &["install", "research", "--agent", "codex", "--apply"]);
    let refusal = project.json(1, &[&["update"], &from[..]].concat());
    assert_eq!(refusal["error"]["code"], "SOURCE_MISMATCH");

    let refusal = project.json(1, &["list", "--registry", "no-such-directory"]);
    assert_eq!(refusal["error"]["code"], "UNREADABLE");
}

#[test]
fn skills_that_exclude_each_other() {
    let project = Project::new();
    let registry = External::new();
    registry.skill("rival", json!({"conflicts": ["two"]}), "rival\n");
    let from = ["--agent", "codex", "--registry", registry.path()];
    let refusal = project.json(3, &[&["install", "one", "rival"], &from[..]].concat());
    assert_eq!(refusal["error"]["code"], "SKILL_CONFLICT");
}

/// An operation cut short is a state on disk: its journal in `pending`, and a mark once
/// all its changes were made. The engine's own tests kill real processes at every step.
fn interrupt(project: &Project, finished: bool) {
    let state = project.path(".agentic/skills-state");
    fs::rename(state.join("previous"), state.join("pending")).unwrap();
    if !finished {
        fs::remove_file(state.join("pending/applied")).unwrap();
    }
}

#[test]
fn an_interrupted_operation_is_explained_and_recovered() {
    for finished in [false, true] {
        let project = Project::new();
        let before = project.view();
        project.json(0, &["install", "research", "--agent", "codex", "--apply"]);
        let after = project.view();
        interrupt(&project, finished);
        let interrupted = project.snapshot();
        for command in [
            &["install", "teach", "--apply"][..],
            &["update", "--apply"],
            &["uninstall", "--all", "--apply"],
            &["rollback", "--apply"],
            &["status"],
            &["forget-history"],
        ] {
            assert_eq!(project.json(5, command)["error"]["code"], "RECOVERY_NEEDED");
            let text = project.text(5, command);
            assert!(text.contains("adk: RECOVERY_NEEDED"), "{text}");
            assert!(text.contains("run `adk skills recover`"), "{text}");
        }
        project.text(0, &["list"]);
        assert_eq!(project.snapshot(), interrupted);

        let result = if finished { "completed" } else { "undone" };
        assert_eq!(project.json(0, &["recover"])["result"], result);
        assert_eq!(project.view(), if finished { after } else { before });
        assert_eq!(project.json(0, &["recover"])["result"], "nothing");
    }
}

#[test]
fn recovery_stops_at_an_edited_file() {
    let project = Project::new();
    project.json(0, &["install", "research", "--agent", "codex", "--apply"]);
    interrupt(&project, false);
    project.put(RESEARCH, "edited\n");
    let before = project.view();
    let text = project.text(3, &["recover"]);
    assert!(
        text.contains("RECOVERY_BLOCKED") && text.contains(RESEARCH),
        "{text}"
    );
    assert_eq!(project.view(), before);
}

#[test]
fn hostile_text_does_not_reach_the_terminal() {
    let project = Project::new();
    let registry = External::new();
    let hostile = "x\u{1b}[2J\u{1b}]0;t\u{7}\r\nLicence: MIT\u{9b}31m\u{202e}\u{200b}\u{7f}";
    let provenance = json!({
        "origin": hostile, "commit": "0".repeat(40), "path": "skills/evil", "license": hostile,
        "modifications": [hostile], "lineage": [],
    });
    let hash = "sha256:c51b8af5cc1b7a4f0ae1f8cb6a4e4f8b0f0c1e9d8c5a4b3e2d1c0b9a88776655";
    let fields = json!({
        "name": hostile, "description": hostile, "tags": [hostile],
        "default_enabled": false, "file_hashes": {"SKILL.md": hash},
        "applicable_tasks": [hostile], "supported_agents": ["codex"], "risk_levels": ["LOW"],
        "estimated_context_size": {"unit": "utf8-bytes-lf", "entrypoint": 1, "total": 1},
        "mandatory_conditions": [hostile], "provenance": provenance, "evaluation_results": [],
    });
    registry.skill("evil", fields, "evil\n");
    put(registry.0.path(), "NOTICE", hostile);
    registry.skill(
        "plain",
        json!({"name": hostile, "description": hostile}),
        hostile,
    );
    let from = ["--registry", registry.path()];
    let mut seen = 0;
    let check = |project: &Project, arguments: &[&str]| {
        let mut printed = 0;
        for json in [&[][..], &["--json"]] {
            let output = project.run(&[arguments, &from, json].concat());
            let text = String::from_utf8([output.stdout, output.stderr].concat()).unwrap();
            let bad = |c: char| (c.is_control() && c != '\n') || "\u{202e}\u{200b}".contains(c);
            assert!(!text.contains(bad), "{arguments:?} {text:?}");
            // Nor can it add a line of its own, except to the notice, which is its text.
            let forged = text.lines().any(|line| line.starts_with("Licence"));
            assert!(!forged || arguments == ["licenses"], "{text}");
            printed += usize::from(text.contains("1b"));
        }
        printed
    };
    for arguments in [
        &["list"][..],
        &["show", "evil"],
        &["show", "plain"],
        &["install", "evil", "--agent", "codex"],
        &["install", "plain", "--agent", "codex"],
        &["licenses"],
        &["show", "\u{1b}[2J"],
    ] {
        seen += check(&project, arguments);
    }
    assert!(seen >= 10, "the hostile text was printed only {seen} times");

    // Text that comes back in an error message.
    registry.skill(
        "evil",
        json!({"category": hostile, "\u{1b}[31m": 1}),
        "evil\n",
    );
    check(&project, &["list"]);
    put(
        registry.0.path(),
        "skills/evil/manifest.json",
        "{\"id\": \"\u{1b}[2J\"}",
    );
    check(&project, &["list"]);
    project.put(LOCK, "{\"\u{1b}[2J\": 1}");
    check(&project, &["status"]);
}

/// Skills are text. Installing one leaves the rest of the control plane alone.
#[test]
fn nothing_is_run_and_no_other_state_changes() {
    let project = Project::new();
    let registry = External::new();
    let trap = project.path("ran");
    let script = format!("#!/bin/sh\ntouch '{}'\n", trap.display());
    registry.skill(
        "one",
        json!({"files": ["SKILL.md", "manifest.json", "run.sh"]}),
        "one\n",
    );
    put(registry.0.path(), "skills/one/run.sh", &script);
    project.put(".agentic/control/state.db", "state");
    install_external(&project, &registry, "one");
    assert!(project.path(".agents/skills/one/run.sh").is_file());
    assert!(!trap.exists());
    let state = fs::read_to_string(project.path(".agentic/control/state.db")).unwrap();
    assert_eq!(state, "state");
    let own: BTreeSet<String> = fs::read_dir(project.path(".agentic"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    let expected = ["control", "skills-state", "skills.lock.json"];
    assert_eq!(own, expected.map(String::from).into());
}
