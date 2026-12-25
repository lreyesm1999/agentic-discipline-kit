//! What a plan says about agents that could start a skill unasked.

use crate::disk::{Tree, manifest};
use adk_skills::apply::{apply, apply_rollback, plan_rollback};
use adk_skills::lock::Source;
use adk_skills::{Catalog, InstallPlan, InstallRequest, plan_install, plan_uninstall};
use serde_json::json;

const OFF: &str = "---\nname: one\ndisable-model-invocation: true\n---\n";
const ON: &str = "---\nname: one\n---\n";
const CODEX_OFF: &str = "policy:\n  allow_implicit_invocation: false\n";

fn warnings(files: &[(&str, &str)], destinations: &[&str]) -> Vec<String> {
    let plan = plan(&Tree::new(&json!({})), files, destinations);
    assert_eq!(plan.to_value()["warnings"], json!(plan.warnings));
    plan.warnings
}

fn plan(project: &Tree, files: &[(&str, &str)], destinations: &[&str]) -> InstallPlan {
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    let names = [names, vec!["manifest.json"]].concat();
    let registry = Tree::new(&json!({
        "skills/one/manifest.json": manifest("one", json!({"files": names})).to_string(),
    }));
    for (name, content) in files {
        registry.put(&format!("skills/one/{name}"), content.as_bytes());
    }
    let request = InstallRequest {
        skills: vec!["one".into()],
        preset: None,
        destinations: destinations.iter().map(|path| path.to_string()).collect(),
        overrides: None,
        source: Source::bundled(),
        approval: None,
    };
    let catalog = Catalog::load(registry.path()).unwrap();
    plan_install(project.path(), registry.path(), &catalog, &request).unwrap()
}

fn unprotected(agent: &str, skill: &str, file: &str) -> String {
    format!("{agent} can start {skill} on its own: {skill}/{file} does not clearly turn that off")
}

#[test]
fn each_destination_is_judged_by_what_its_agents_obey() {
    let codex_only = [("SKILL.md", ON), ("agents/openai.yaml", CODEX_OFF)];
    let frontmatter_only = [("SKILL.md", OFF)];
    let both = [("SKILL.md", OFF), ("agents/openai.yaml", CODEX_OFF)];
    let claude = ".claude/skills/one";
    assert_eq!(
        warnings(&codex_only, &[".claude/skills"]),
        [
            unprotected("Claude Code", claude, "SKILL.md"),
            unprotected("Cursor", claude, "SKILL.md"),
        ]
    );
    assert_eq!(
        warnings(&codex_only, &[".cursor/skills"]),
        [unprotected("Cursor", ".cursor/skills/one", "SKILL.md")]
    );
    let shared = ".agents/skills/one";
    let antigravity = "Antigravity can start the skills in .agents/skills on its own: \
                       it has no known way to turn that off";
    assert_eq!(
        warnings(&codex_only, &[".agents/skills"]),
        [
            antigravity.to_string(),
            unprotected("Cursor", shared, "SKILL.md"),
        ]
    );
    assert_eq!(
        warnings(&frontmatter_only, &[".agents/skills"]),
        [
            antigravity.to_string(),
            unprotected("Codex", shared, "agents/openai.yaml"),
        ]
    );
    assert_eq!(warnings(&both, &[".agents/skills"]), [antigravity]);
    let two = [".claude/skills", ".agents/skills"];
    assert_eq!(warnings(&both, &two), [antigravity]);
    let clear = [".claude/skills", ".cursor/skills", ".codex/skills"];
    assert_eq!(warnings(&both, &clear), Vec::<String>::new());
}

#[test]
fn a_destination_of_unknown_agents_is_reported() {
    assert_eq!(
        warnings(&[("SKILL.md", OFF)], &["fresh/skills"]),
        ["It is not known which agents read fresh/skills, \
          nor whether they start skills on their own"]
    );
}

#[test]
fn an_agent_is_recognised_below_the_root_and_in_any_case() {
    assert_eq!(
        warnings(&[("SKILL.md", ON)], &["app/.Cursor/skills"]),
        [unprotected("Cursor", "app/.Cursor/skills/one", "SKILL.md")]
    );
}

#[test]
fn a_skill_inside_a_skill_is_judged_too() {
    let files = [("SKILL.md", OFF), ("more/two/skill.md", ON)];
    let inner = ".cursor/skills/one/more/two";
    assert_eq!(
        warnings(&files, &[".cursor/skills"]),
        [unprotected("Cursor", inner, "skill.md")]
    );
}

#[test]
fn a_rollback_warns_of_what_comes_back() {
    let destinations = [".agents/skills", ".claude/skills", "fresh/skills"];
    // Only one of the two files changes, and Codex obeys the other.
    let old = [("SKILL.md", ON), ("agents/openai.yaml", CODEX_OFF)];
    let new = [("SKILL.md", OFF), ("agents/openai.yaml", CODEX_OFF)];
    let project = Tree::new(&json!({}));
    let mut expected = Vec::new();
    for files in [&old, &new] {
        let plan = plan(&project, files, &destinations);
        apply(project.path(), &plan).unwrap();
        expected.push(plan.warnings);
    }
    let [unsafe_again, safe] = &expected[..] else {
        panic!("two plans")
    };
    let missing = unprotected("Claude Code", ".claude/skills/one", "SKILL.md");
    assert!(unsafe_again.contains(&missing) && !safe.contains(&missing));

    let rollback = |expected: &[String]| {
        let plan = plan_rollback(project.path()).unwrap();
        assert_eq!(plan.warnings, expected);
        assert_eq!(plan.to_value()["warnings"], json!(expected));
        apply_rollback(project.path(), &plan).unwrap();
    };
    rollback(unsafe_again);
    rollback(safe);
    rollback(unsafe_again);
    apply(project.path(), &plan_uninstall(project.path()).unwrap()).unwrap();
    rollback(unsafe_again);
    // Back to no skills at all.
    rollback(&[]);
}

#[test]
fn a_rollback_judges_the_files_it_leaves_as_they_are_now() {
    let project = Tree::new(&json!({}));
    let old = [
        ("SKILL.md", OFF),
        ("agents/openai.yaml", CODEX_OFF),
        ("a.md", "1"),
    ];
    let new = [
        ("SKILL.md", OFF),
        ("agents/openai.yaml", CODEX_OFF),
        ("a.md", "2"),
    ];
    for files in [&old, &new] {
        let plan = plan(&project, files, &[".codex/skills"]);
        apply(project.path(), &plan).unwrap();
    }
    assert_eq!(plan_rollback(project.path()).unwrap().warnings, [""; 0]);
    project.put(".codex/skills/one/agents/openai.yaml", b"");
    let codex = unprotected("Codex", ".codex/skills/one", "agents/openai.yaml");
    assert_eq!(plan_rollback(project.path()).unwrap().warnings, [codex]);
}
