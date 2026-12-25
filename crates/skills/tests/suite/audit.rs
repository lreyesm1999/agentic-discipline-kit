//! The limits of the context audit, at the exact values. The recorded answers in
//! `vectors.rs` cover the rest of the report.

use crate::disk::{Tree, manifest};
use adk_skills::audit::{
    AuditOptions, Budgets, ContextAudit, Duplicate, ProjectContext, audit_context,
};
use adk_skills::{Catalog, SkillError};
use serde_json::json;

const SHARED: &str = "Say what was run.";

/// Two skills with one line in common.
fn registry() -> Tree {
    Tree::new(&json!({
        "skills/one/manifest.json": manifest("one", json!({})).to_string(),
        "skills/one/SKILL.md": format!("{SHARED}\nFirst.\n"),
        "skills/two/manifest.json": manifest("two", json!({})).to_string(),
        "skills/two/SKILL.md": format!("{SHARED}\nOther.\n"),
    }))
}

fn audit(options: &AuditOptions) -> Result<ContextAudit, SkillError> {
    let registry = registry();
    let catalog = Catalog::load(registry.path()).unwrap();
    let ids = ["one".to_string(), "two".to_string()];
    audit_context(registry.path(), &catalog, &ids, options)
}

#[test]
fn a_budget_may_be_used_up_but_not_exceeded() {
    let project = Tree::new(&json!({"context.md": "Synthetic context.\n"}));
    let mut options = AuditOptions {
        project: Some(ProjectContext {
            root: project.path(),
            context: "context.md".into(),
            overrides: "overrides".into(),
        }),
        ..AuditOptions::default()
    };
    let used = audit(&options).unwrap();
    let exact = Budgets {
        discovery: used.skills.iter().map(|skill| skill.discovery).sum(),
        entrypoint: used.skills[0].entrypoint,
        project_context: used.project_context,
    };
    options.budgets = exact;
    assert_eq!(audit(&options).unwrap().issues, []);

    options.budgets = Budgets {
        discovery: exact.discovery - 1,
        entrypoint: exact.entrypoint - 1,
        project_context: exact.project_context - 1,
    };
    let codes: Vec<&str> = audit(&options)
        .unwrap()
        .issues
        .iter()
        .map(|issue| issue.code)
        .collect();
    let entrypoint = "skill-entrypoint-budget";
    let expected = [
        "discovery-budget",
        entrypoint,
        entrypoint,
        "project-context-budget",
    ];
    assert_eq!(codes, expected);
}

#[test]
fn a_repeated_line_counts_from_the_minimum_length() {
    let duplicates = |duplicate_minimum| {
        let options = AuditOptions {
            duplicate_minimum,
            ..AuditOptions::default()
        };
        audit(&options).unwrap().duplicates
    };
    let shared = Duplicate {
        instruction: SHARED.into(),
        skills: vec!["one".into(), "two".into()],
    };
    assert_eq!(duplicates(SHARED.len()), [shared]);
    assert_eq!(duplicates(SHARED.len() + 1), []);
}

/// Too long a name for any file system: looking at it fails, which is not absence.
#[test]
fn a_context_that_cannot_be_examined_is_an_error() {
    let project = Tree::new(&json!({}));
    let options = AuditOptions {
        project: Some(ProjectContext {
            root: project.path(),
            context: "x".repeat(300),
            overrides: "overrides".into(),
        }),
        ..AuditOptions::default()
    };
    assert_eq!(audit(&options).unwrap_err().code, "UNREADABLE");
}
