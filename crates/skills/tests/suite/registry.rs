//! ADK's own catalogue (`registry/`) is readable and matches its declared hashes.

use crate::disk::Tree;
use adk_skills::audit::{AuditOptions, audit_context};
use adk_skills::lock::Source;
use adk_skills::{Catalog, InstallRequest, plan_install};
use serde_json::json;
use std::fs;
use std::path::Path;

#[test]
fn every_catalogue_skill_can_be_planned() {
    let registry = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../registry");
    let catalog = Catalog::load(&registry).unwrap();
    let ids: Vec<String> = catalog.skill_ids().map(String::from).collect();
    let directories = fs::read_dir(registry.join("skills")).unwrap().count();
    assert!(directories > 0);
    assert_eq!(ids.len(), directories);
    for id in &ids {
        let skill = catalog.skill(id).unwrap();
        assert!(skill.catalogue.is_some(), "{id} lacks the catalogue fields");
    }
    assert_eq!(catalog.alias_errors(), Vec::<String>::new());

    let project = Tree::new(&json!({}));
    let antigravity = |root: &str| {
        format!(
            "Antigravity can start the skills in {root} on its own: \
             it has no known way to turn that off"
        )
    };
    // No agent that can be told to leave our skills alone starts one unasked.
    for (root, warnings) in [
        (".claude/skills", vec![]),
        (".cursor/skills", vec![]),
        (".codex/skills", vec![]),
        (".agents/skills", vec![antigravity(".agents/skills")]),
        (".agent/skills", vec![antigravity(".agent/skills")]),
    ] {
        let request = InstallRequest {
            skills: ids.clone(),
            preset: None,
            destinations: vec![root.into()],
            overrides: None,
            source: Source::bundled(),
            approval: None,
        };
        let plan = plan_install(project.path(), &registry, &catalog, &request).unwrap();
        assert!(plan.is_clean());
        assert_eq!(plan.warnings, warnings);
        assert_eq!(plan.skills.len(), ids.len());
    }

    let audit = audit_context(&registry, &catalog, &ids, &AuditOptions::default()).unwrap();
    assert_eq!(audit.skills.len(), ids.len());
}
