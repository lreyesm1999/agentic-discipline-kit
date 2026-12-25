use crate::disk::{Tree, manifest};
use adk_skills::hash::raw_hash;
use adk_skills::lock::{LOCK_PATH, Source};
use adk_skills::plan::{Action, ConflictKind};
use adk_skills::{Catalog, InstallPlan, InstallRequest, SkillError, plan_install};
use serde_json::{Value, json};

const AT: &str = ".agents/skills";

fn request(skills: &[&str]) -> InstallRequest {
    InstallRequest {
        skills: skills.iter().map(|id| id.to_string()).collect(),
        preset: None,
        destinations: vec![AT.into()],
        overrides: None,
        source: Source::bundled(),
        approval: None,
    }
}

/// `one` needs `two`; `one` also ships `extra`.
fn registry(extra: &str) -> Tree {
    let files = json!(["SKILL.md", "manifest.json", extra]);
    let one = manifest("one", json!({"dependencies": ["two"], "files": files}));
    let mut tree = json!({
        "skills/one/manifest.json": one.to_string(),
        "skills/one/SKILL.md": "one\n",
        "skills/two/manifest.json": manifest("two", json!({})).to_string(),
        "skills/two/SKILL.md": "two\n",
    });
    tree[format!("skills/one/{extra}")] = json!("extra\n");
    Tree::new(&tree)
}

fn plan(
    project: &Tree,
    registry: &Tree,
    request: &InstallRequest,
) -> Result<InstallPlan, SkillError> {
    let catalog = Catalog::load(registry.path())?;
    plan_install(project.path(), registry.path(), &catalog, request)
}

/// Do what a clean plan says, without any of the care a real installation needs.
fn carry_out(project: &Tree, plan: &InstallPlan) {
    assert!(plan.is_clean(), "{:?}", plan.conflicts);
    for removal in &plan.removals {
        std::fs::remove_file(project.path().join(&removal.path)).unwrap();
    }
    for write in &plan.writes {
        project.put(&write.path, &write.content);
    }
    project.put(LOCK_PATH, &plan.lock.to_bytes());
}

fn conflicts(plan: &InstallPlan) -> Vec<(ConflictKind, &str)> {
    let conflicts = plan.conflicts.iter();
    conflicts.map(|c| (c.kind, c.path.as_str())).collect()
}

fn removed(plan: &InstallPlan) -> Vec<&str> {
    plan.removals.iter().map(|r| r.path.as_str()).collect()
}

#[test]
fn a_dry_run_writes_nothing() {
    let registry = registry("refs/a.md");
    let project = Tree::new(&json!({"README.md": "mine\n"}));
    carry_out(
        &project,
        &plan(&project, &registry, &request(&["one"])).unwrap(),
    );
    project.put(&format!("{AT}/one/SKILL.md"), b"edited");
    project.put(".cursor/skills/two/SKILL.md", b"foreign");
    let mut wanted = request(&["one"]);
    wanted.destinations.push(".cursor/skills".into());
    wanted.overrides = Some("overrides".into());

    let before = (project.snapshot(), registry.snapshot());
    let found = plan(&project, &registry, &wanted).unwrap();
    found.to_value();
    assert_eq!((project.snapshot(), registry.snapshot()), before);

    assert_eq!(
        conflicts(&found),
        [
            (ConflictKind::Unmanaged, ".cursor/skills/two/SKILL.md"),
            (ConflictKind::LocalEdit, ".agents/skills/one/SKILL.md"),
        ]
    );
    let paths: Vec<&str> = found.writes.iter().map(|w| w.path.as_str()).collect();
    assert!(!paths.contains(&".cursor/skills/two/SKILL.md"));
    assert!(!paths.contains(&".agents/skills/one/SKILL.md"));
}

#[test]
fn the_report_counts_actions_and_names_conflicts() {
    let registry = registry("refs/a.md");
    let project = Tree::new(&json!({
        ".agents/skills/one/SKILL.md": "mine", ".agents/skills/two/SKILL.md": "two\r\n",
    }));
    let mut wanted = request(&["one"]);
    wanted.source = Source::github("owner/name", "v1");
    let found = plan(&project, &registry, &wanted).unwrap();
    let report = found.to_value();
    assert_eq!(report["clean"], false);
    assert_eq!(report["external"], true);
    assert_eq!(
        report["summary"],
        json!({
            "conflicts": 1, "add": 3, "update": 0, "unchanged": 0, "adopt": 1,
            "remove": 0, "missing": 0, "release": 0,
        })
    );
    assert_eq!(
        report["conflicts"][0]["message"],
        "Unmanaged file detected: .agents/skills/one/SKILL.md"
    );
    assert_eq!(
        report["skills"],
        json!([
            {"id": "two", "version": "1.0.0", "requested": false},
            {"id": "one", "version": "1.0.0", "requested": true},
        ])
    );
    let adopted = &found.writes[0];
    assert_eq!(adopted.action, Action::Adopt);
    let before = adopted.before.as_ref().unwrap();
    assert_eq!(before.raw_hash, raw_hash(b"two\r\n"));
    assert_eq!(before.content_hash, adopted.content_hash);
}

#[test]
fn a_second_plan_has_nothing_to_do() {
    let registry = registry("refs/a.md");
    let project = Tree::new(&json!({}));
    let first = plan(&project, &registry, &request(&["one"])).unwrap();
    assert_eq!(first.prior_lock, None);
    carry_out(&project, &first);
    let second = plan(&project, &registry, &request(&["one"])).unwrap();
    assert!(second.writes.iter().all(|w| w.action == Action::Unchanged));
    assert!(second.removals.is_empty());
    assert_eq!(second.lock, first.lock);
    assert_eq!(second.prior_lock, Some(first.lock.to_bytes()));
}

#[test]
fn files_no_longer_wanted_are_removed() {
    let project = Tree::new(&json!({}));
    let mut wanted = request(&["one"]);
    wanted.destinations.push("other".into());
    carry_out(
        &project,
        &plan(&project, &registry("old.md"), &wanted).unwrap(),
    );

    // A dropped file and a dropped destination: SkillMesh left both behind.
    let found = plan(&project, &registry("new.md"), &request(&["one"])).unwrap();
    assert_eq!(
        removed(&found),
        [
            ".agents/skills/one/old.md",
            "other/one/SKILL.md",
            "other/one/manifest.json",
            "other/one/old.md",
            "other/two/SKILL.md",
            "other/two/manifest.json",
        ]
    );
    project.put("other/one/old.md", b"edited");
    let found = plan(&project, &registry("new.md"), &request(&["one"])).unwrap();
    assert_eq!(
        conflicts(&found),
        [(ConflictKind::LocalEdit, "other/one/old.md")]
    );
    assert!(!removed(&found).contains(&"other/one/old.md"));
}

#[test]
fn a_file_in_a_new_destination_is_not_ours() {
    // The locked hash of a skill says nothing about a directory the lock does not list,
    // even when the file there equals the version installed elsewhere.
    let project = Tree::new(&json!({}));
    carry_out(
        &project,
        &plan(&project, &registry("a.md"), &request(&["two"])).unwrap(),
    );
    project.put("other/two/SKILL.md", b"two\n");
    let newer = registry("a.md");
    newer.put("skills/two/SKILL.md", b"two, revised\n");
    let mut wanted = request(&["two"]);
    wanted.destinations.push("other".into());
    let found = plan(&project, &newer, &wanted).unwrap();
    assert_eq!(
        conflicts(&found),
        [(ConflictKind::Unmanaged, "other/two/SKILL.md")]
    );
}

#[test]
fn a_change_of_case_is_a_conflict() {
    let project = Tree::new(&json!({}));
    carry_out(
        &project,
        &plan(&project, &registry("Notes.md"), &request(&["one"])).unwrap(),
    );
    let found = plan(&project, &registry("notes.md"), &request(&["one"])).unwrap();
    let kinds = conflicts(&found);
    assert!(kinds.contains(&(ConflictKind::CaseRename, ".agents/skills/one/Notes.md")));
    assert!(found.removals.is_empty());
}

#[test]
fn things_in_the_way_are_conflicts() {
    let registry = registry("a.md");
    for (path, message) in [
        (
            ".agents/skills/two/SKILL.md/x",
            "Directory in place of a file detected: .agents/skills/two/SKILL.md",
        ),
        (
            ".agents/skills",
            "File in place of a directory detected: .agents/skills/two/SKILL.md",
        ),
    ] {
        let mut files = json!({});
        files[path] = json!("");
        let project = Tree::new(&files);
        let found = plan(&project, &registry, &request(&["two"])).unwrap();
        assert_eq!(found.conflicts[0].message(), message);
    }
}

#[test]
fn a_package_must_match_its_promised_hashes() {
    let commit = "0".repeat(40);
    let full = manifest(
        "one",
        json!({
            "compatibility": {"agents": ["x"], "platforms": []},
            "supported_agents": ["x"], "default_enabled": false, "evaluation_results": [],
            "applicable_tasks": ["t"], "risk_levels": ["LOW"], "mandatory_conditions": [],
            "estimated_context_size": {"unit": "utf8-bytes-lf", "entrypoint": 4, "total": 4},
            "provenance": {
                "origin": "o", "commit": commit, "path": "p", "license": "MIT",
                "modifications": [], "lineage": [],
            },
            "file_hashes": {"SKILL.md": raw_hash(b"one\n")},
        }),
    );
    let project = Tree::new(&json!({}));
    let registry = Tree::new(&json!({
        "skills/one/manifest.json": full.to_string(), "skills/one/SKILL.md": "one\r\n",
    }));
    assert!(plan(&project, &registry, &request(&["one"])).is_ok());
    registry.put("skills/one/SKILL.md", b"one!\n");
    let refusal = plan(&project, &registry, &request(&["one"])).unwrap_err();
    assert_eq!(refusal.code, "INTEGRITY");
}

#[test]
fn unacceptable_requests_have_no_plan() {
    let registry = registry("a.md");
    let project = Tree::new(&json!({}));
    let refusal = |change: fn(&mut InstallRequest)| {
        let mut wanted = request(&["one"]);
        change(&mut wanted);
        plan(&project, &registry, &wanted).unwrap_err().code
    };
    assert_eq!(refusal(|r| r.destinations.clear()), "NO_DESTINATION");
    assert_eq!(
        refusal(|r| r.destinations = vec!["../x".into()]),
        "UNSAFE_PATH"
    );
    assert_eq!(
        refusal(|r| r.destinations = vec![".git".into()]),
        "PROTECTED_PATH"
    );
    assert_eq!(
        refusal(|r| r.destinations = vec!["x".into(), "X".into()]),
        "PATH_COLLISION"
    );
    assert_eq!(refusal(|r| r.overrides = Some("/x".into())), "UNSAFE_PATH");
    assert_eq!(
        refusal(|r| r.preset = Some("gone".into())),
        "UNKNOWN_PRESET"
    );
    assert_eq!(refusal(|r| r.skills = vec!["gone".into()]), "UNKNOWN_SKILL");
    assert_eq!(
        refusal(|r| r.skills = vec!["agentic-x".into()]),
        "RESERVED_ID"
    );
    project.put(LOCK_PATH, b"{}");
    assert_eq!(refusal(|_| ()), "INVALID_LOCK");
    let catalog = Catalog::load(registry.path()).unwrap();
    let nowhere = project.path().join("nowhere");
    let refusal = plan_install(&nowhere, registry.path(), &catalog, &request(&["one"]));
    assert_eq!(refusal.unwrap_err().code, "UNREADABLE");
}

#[test]
fn a_conflict_with_itself_means_nothing() {
    let one = manifest("one", json!({"conflicts": ["one"]}));
    let registry = Tree::new(&json!({
        "skills/one/manifest.json": one.to_string(), "skills/one/SKILL.md": "",
    }));
    let found = plan(&Tree::new(&json!({})), &registry, &request(&["one"])).unwrap();
    assert!(found.is_clean());
    assert!(!found.warnings.iter().any(|text| text.contains("conflict")));
}

#[test]
fn a_one_sided_conflict_is_a_warning() {
    let one = manifest("one", json!({"conflicts": ["two"]}));
    let registry = Tree::new(&json!({
        "skills/one/manifest.json": one.to_string(), "skills/one/SKILL.md": "",
        "skills/two/manifest.json": manifest("two", json!({})).to_string(),
        "skills/two/SKILL.md": "",
    }));
    let project = Tree::new(&json!({}));
    let found = plan(&project, &registry, &request(&["one", "two"])).unwrap();
    assert_eq!(found.warnings[0], "one declares a conflict with two");
    let refusal = plan(&project, &registry, &request(&["two", "one"])).unwrap_err();
    assert_eq!(refusal.code, "SKILL_CONFLICT");
}

#[test]
fn malformed_registries_are_refused() {
    let good = manifest("one", json!({}));
    let preset = |id: &str| json!({"id": id, "version": "1.0.0", "extends": [], "skills": [], "technologies": []});
    for (path, content, code) in [
        ("skills/other/manifest.json", good.clone(), "ID_MISMATCH"),
        ("skills/other/x", json!(""), "MISSING_FILE"),
        ("skills/Other/manifest.json", good.clone(), "INVALID_ID"),
        ("skills/agentic-x/manifest.json", good, "RESERVED_ID"),
        ("presets/a.json", preset("b"), "ID_MISMATCH"),
        ("presets/a.json", json!({"id": "a"}), "INVALID_PRESET"),
        (
            "aliases.json",
            json!({"schemaVersion": 2}),
            "INVALID_ALIASES",
        ),
        (
            "aliases.json",
            json!({"schemaVersion": 1, "skills": {"a": 1}, "presets": {}}),
            "INVALID_ALIASES",
        ),
    ] {
        let registry = Tree::new(&json!({}));
        registry.put(path, content.to_string().as_bytes());
        let refusal = Catalog::load(registry.path()).unwrap_err();
        assert_eq!(refusal.code, code, "{path}");
    }
    let registry = Tree::new(&json!({"aliases.json": "{"}));
    let refusal = Catalog::load(registry.path()).unwrap_err();
    assert_eq!(refusal.code, "INVALID_JSON");
    assert!(Value::is_object(&preset("a")) && Catalog::load(Tree::new(&json!({})).path()).is_ok());
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    use std::os::unix::fs::symlink;

    let registry = registry("a.md");
    let outside = Tree::new(&json!({"two/SKILL.md": "two\n"}));
    let project = Tree::new(&json!({".agents/x": ""}));
    symlink(outside.path(), project.path().join(AT)).unwrap();
    let found = plan(&project, &registry, &request(&["two"])).unwrap();
    assert!(found.writes.is_empty());
    assert_eq!(
        found.conflicts[0].message(),
        "Link detected: .agents/skills/two/SKILL.md"
    );

    // A hostile package cannot publish a file of this machine either.
    let secret = outside.path().join("two/SKILL.md");
    let entry = registry.path().join("skills/one/a.md");
    std::fs::remove_file(&entry).unwrap();
    symlink(secret, entry).unwrap();
    let refusal = plan(&project, &registry, &request(&["one"])).unwrap_err();
    assert_eq!(refusal.code, "NOT_A_REGULAR_FILE");
}

#[cfg(windows)]
#[test]
fn junctions_are_not_followed() {
    // Unlike symbolic links, junctions need no privilege on Windows.
    let outside = Tree::new(&json!({"two/SKILL.md": "two\n"}));
    let project = Tree::new(&json!({".agents/x": ""}));
    let link = project.path().join(".agents").join("skills");
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([&link, outside.path()])
        .status()
        .unwrap();
    assert!(made.success());
    let found = plan(&project, &registry("a.md"), &request(&["two"])).unwrap();
    std::fs::remove_dir(link).unwrap();
    assert!(found.writes.is_empty());
    assert_eq!(
        found.conflicts[0].message(),
        "Link detected: .agents/skills/two/SKILL.md"
    );
}
