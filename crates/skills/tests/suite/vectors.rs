//! The recorded answers of SkillMesh 1.1.0 (`tests/vectors/generate.mjs`), compared with
//! this crate. Where the original overflowed its stack, a cycle must be reported.

use crate::disk::{Tree, bytes, manifest};
use adk_skills::audit::{AuditOptions, Budgets, ProjectContext, audit_context};
use adk_skills::catalog::{Aliases, Catalog, Preset};
use adk_skills::hash::content_hash;
use adk_skills::lock::{LOCK_PATH, Source};
use adk_skills::plan::{Action, InstallRequest, destination_roots, plan_install};
use adk_skills::{Manifest, SkillError};
use serde_json::{Value, json};

const VECTORS: &str = include_str!("../vectors/skillmesh-1.1.0.json");

fn section(name: &str) -> Vec<Value> {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    let cases = vectors[name].as_array().unwrap().clone();
    assert!(!cases.is_empty());
    cases
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| item.as_str().unwrap().to_string())
        .collect()
}

fn aliases(value: &Value) -> Aliases {
    let pairs = value.as_object().into_iter().flatten();
    pairs
        .map(|(from, to)| (from.clone(), to.as_str().unwrap().to_string()))
        .collect()
}

fn preset(id: &str, value: &Value) -> Preset {
    Preset {
        id: id.into(),
        version: "1.0.0".into(),
        extends: strings(&value["extends"]),
        skills: strings(&value["skills"]),
        technologies: strings(&value["technologies"]),
    }
}

/// Whether a refusal is the one recorded.
fn same_refusal(error: &SkillError, recorded: &Value) -> bool {
    match recorded["error"].as_str() {
        Some("stack overflow") => error.code == "DEPENDENCY_CYCLE",
        Some("missing file") => error.code == "UNKNOWN_PRESET",
        Some(message) if message.contains("missing on disk") => error.code == "MISSING_FILE",
        Some(message) => error.message == message,
        None => false,
    }
}

#[test]
fn hashes() {
    for case in section("hashes") {
        assert_eq!(
            content_hash(&bytes(&case["content"])),
            case["hash"],
            "{case}"
        );
    }
}

#[test]
fn resolutions() {
    let mut conflicts = 0;
    for case in section("resolutions") {
        let skills = case["skills"].as_object().unwrap();
        let manifests = skills.iter().map(|(id, lists)| {
            let extra = json!({"dependencies": lists[0], "conflicts": lists[1]});
            Manifest::parse(&manifest(id, extra)).unwrap()
        });
        let catalog = Catalog::new(
            manifests.collect(),
            Vec::new(),
            aliases(&case["aliases"]),
            Aliases::new(),
        )
        .unwrap();
        match catalog.resolve(&strings(&case["requested"])) {
            Ok(resolution) => {
                let order: Vec<&str> = resolution.skills.iter().map(|s| s.id.as_str()).collect();
                assert_eq!(json!({"order": order}), case["expected"], "{case}");
            }
            Err(error) => {
                assert!(same_refusal(&error, &case["expected"]), "{error}: {case}");
                conflicts += usize::from(error.code == "SKILL_CONFLICT");
            }
        }
    }
    assert!(conflicts > 10, "the vectors no longer exercise conflicts");
}

#[test]
fn presets() {
    let cases = section("presets");
    let declared = cases[0]["declared"].as_object().unwrap();
    let presets = declared.iter().map(|(id, value)| preset(id, value));
    let catalog = Catalog::new(
        Vec::new(),
        presets.collect(),
        Aliases::new(),
        aliases(&cases[0]["aliases"]),
    )
    .unwrap();
    for case in &cases[1..] {
        match catalog.resolve_preset(case["id"].as_str().unwrap()) {
            Ok(found) => {
                let found = json!({"skills": found.skills, "technologies": found.technologies});
                assert_eq!(found, case["expected"], "{case}");
            }
            Err(error) => assert!(same_refusal(&error, &case["expected"]), "{error}: {case}"),
        }
    }
}

#[test]
fn alias_errors() {
    for case in section("aliasErrors") {
        let manifests = ["a", "b"].map(|id| Manifest::parse(&manifest(id, json!({}))).unwrap());
        let catalog = Catalog::new(
            manifests.into(),
            vec![preset("base", &json!({}))],
            aliases(&case["aliases"]["skills"]),
            aliases(&case["aliases"]["presets"]),
        )
        .unwrap();
        let mut expected = strings(&case["errors"]);
        let mut errors = catalog.alias_errors();
        expected.sort();
        errors.sort();
        assert_eq!(errors, expected);
    }
}

#[test]
fn destinations() {
    for case in section("destinations") {
        let config = &case["config"];
        let roots = destination_roots(
            &strings(&config["destinations"]),
            &strings(&config["agents"]),
            config["destination"].as_str(),
        );
        match roots {
            Ok(roots) => assert_eq!(json!({"roots": roots}), case["expected"]),
            Err(error) => {
                let recorded = case["expected"]["error"].as_str().unwrap();
                assert!(recorded.starts_with(&error.message), "{error}: {recorded}");
            }
        }
    }
}

#[test]
fn plans() {
    for case in section("plans") {
        let name = &case["name"];
        let registry = Tree::new(&case["registry"]);
        let mut files = case["project"].clone();
        if let Some(lock) = files.as_object_mut().unwrap().remove("skillmesh.lock.json") {
            files[LOCK_PATH] = lock;
        }
        let project = Tree::new(&files);
        let config = &case["config"];
        let request = InstallRequest {
            skills: strings(&config["skills"]),
            preset: config["preset"].as_str().map(String::from),
            destinations: destination_roots(
                &strings(&config["destinations"]),
                &strings(&config["agents"]),
                config["destination"].as_str(),
            )
            .unwrap(),
            overrides: config["overridesDirectory"].as_str().map(String::from),
            source: Source::bundled(),
            approval: None,
        };
        let catalog = Catalog::load(registry.path()).unwrap();
        let plan = match plan_install(project.path(), registry.path(), &catalog, &request) {
            Ok(plan) => plan,
            Err(error) => {
                assert!(same_refusal(&error, &case["expected"]), "{name}: {error}");
                continue;
            }
        };
        let expected = &case["expected"];
        if let Some(error) = expected["error"].as_str() {
            let first = plan.conflicts[0].message();
            let advice = "Create an override or rerun with --force.";
            assert_eq!(format!("{first}. {advice}"), error, "{name}");
            continue;
        }
        assert!(plan.is_clean(), "{name}: {:?}", plan.conflicts);
        assert_eq!(plan.lock.preset.as_deref(), expected["preset"].as_str());
        let order: Vec<&str> = plan.skills.iter().map(|skill| skill.id.as_str()).collect();
        assert_eq!(json!(order), expected["order"], "{name}");

        // SkillMesh also writes the first destination on its own.
        let mut locked = expected["skills"].clone();
        for (_, skill) in locked.as_object_mut().unwrap() {
            skill.as_object_mut().unwrap().remove("destination");
        }
        let mut ours = plan.lock.to_value()["skills"].clone();
        for (_, skill) in ours.as_object_mut().unwrap() {
            skill.as_object_mut().unwrap().remove("adopted");
        }
        assert_eq!(ours, locked, "{name}");

        let planned: Vec<Value> = plan
            .writes
            .iter()
            .map(|write| {
                let action = match write.action {
                    Action::Adopt => Action::Unchanged,
                    other => other,
                };
                let mut entry = json!({
                    "skill": write.skill, "file": write.file, "path": write.path,
                    "action": action.name(), "sourceHash": write.content_hash,
                });
                if let Some(before) = &write.before {
                    entry["targetHash"] = json!(before.content_hash);
                }
                entry
            })
            .collect();
        assert_eq!(json!(planned), expected["planned"], "{name}");

        let mut removals: Vec<Value> = plan
            .removals
            .iter()
            .map(|removal| {
                let mut entry = json!({
                    "skill": removal.skill, "file": removal.file, "path": removal.path,
                    "action": removal.action.name(),
                });
                if let Some(before) = &removal.before {
                    entry["targetHash"] = json!(before.content_hash);
                }
                entry
            })
            .collect();
        let mut recorded = expected["removals"].as_array().unwrap().clone();
        for list in [&mut removals, &mut recorded] {
            list.sort_by_key(|entry| entry["path"].to_string());
        }
        assert_eq!(removals, recorded, "{name}");
    }
}

#[test]
fn audits() {
    let cases = section("audits");
    let registry = Tree::new(&cases[0]["registry"]);
    let project = Tree::new(&cases[0]["project"]);
    let catalog = Catalog::load(registry.path()).unwrap();
    for case in &cases[1..] {
        let recorded = &case["options"];
        let mut options = AuditOptions::default();
        if let Some(scope) = recorded["scope"].as_str() {
            options.scope = scope.into();
        }
        let size = |value: &Value| value.as_u64().map(|size| size as usize);
        let limits = &recorded["budgets"];
        let default = Budgets::default();
        options.budgets = Budgets {
            discovery: size(&limits["discoveryCharacters"]).unwrap_or(default.discovery),
            entrypoint: size(&limits["skillEntrypointCharacters"]).unwrap_or(default.entrypoint),
            project_context: size(&limits["projectContextCharacters"])
                .unwrap_or(default.project_context),
        };
        if let Some(minimum) = size(&recorded["duplicateLineMinimumCharacters"]) {
            options.duplicate_minimum = minimum;
        }
        if recorded["project"] == true {
            options.project = Some(ProjectContext {
                root: project.path(),
                context: ".skillmesh/project-context.md".into(),
                overrides: ".skillmesh/overrides".into(),
            });
        }
        let requested = strings(&case["requested"]);
        let audit = audit_context(registry.path(), &catalog, &requested, &options).unwrap();
        assert_eq!(audit.to_value(), case["expected"], "{requested:?}");
    }
}
