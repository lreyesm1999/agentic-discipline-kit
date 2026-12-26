//! `migration.py`: brings the payload of an earlier installation to the current layout.

use crate::bootstrap::{Options, initialize_project};
use crate::error::{Result, agentic};
use crate::files::{children, mkdirs, os, resolve, rmtree, write_text};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// What earlier installations placed in the root of the project.
pub const LEGACY_PATHS: [&str; 6] = [
    "MASTER_PROMPT.md",
    "skills",
    "policies",
    "schemas",
    "templates",
    "config/risk-weights.json",
];

fn legacy_present(root: &Path) -> Vec<&'static str> {
    let present = LEGACY_PATHS.into_iter();
    present.filter(|path| root.join(path).exists()).collect()
}

/// `_prune_legacy`.
fn prune_legacy(root: &Path, paths: &[&'static str]) -> Result<Vec<&'static str>> {
    let mut removed = Vec::new();
    for relative in paths {
        let target = root.join(relative);
        if target.is_dir() {
            rmtree(&target)?;
        } else if target.is_file() {
            fs::remove_file(&target).map_err(os(&target))?;
        } else {
            continue;
        }
        removed.push(*relative);
        // `config/` only existed for the kit, unless the project put something else there.
        let parent = target.parent().unwrap_or(root);
        if parent != root && parent.is_dir() && children(parent).is_empty() {
            fs::remove_dir(parent).map_err(os(parent))?;
        }
    }
    Ok(removed)
}

/// `command_migrate`: `to` is the target that the user asked for.
pub fn migrate(project_root: &Path, to: &str, force: bool, prune: bool) -> Result<Value> {
    if to != "3.0" {
        return agentic("only migration target 3.0 is supported");
    }
    migrate_payload(project_root, force, prune)
}

/// `migrate_payload`.
pub fn migrate_payload(project_root: &Path, force: bool, prune: bool) -> Result<Value> {
    let root = resolve(project_root)?;
    let configured = root.join("agentic.config.json").is_file();
    let artifacts = root.join("artifacts");
    let evidence = artifacts.join("evidence-ledger.jsonl").is_file();
    let legacy = legacy_present(&root);
    let options = Options {
        force,
        ..Options::default()
    };
    let bootstrap = initialize_project(&root, &options)?;
    let removed = if prune {
        prune_legacy(&root, &legacy)?
    } else {
        Vec::new()
    };
    let remaining = legacy_present(&root);
    let mut manual = Vec::new();
    if !evidence {
        manual.push("review whether an evidence ledger is required".to_owned());
    }
    if !remaining.is_empty() {
        manual.push(format!(
            "remove the legacy root payload with `agentic-discipline migrate --prune`: {}",
            remaining.join(", ")
        ));
    }
    let kept = ["AGENTS.md", "agentic.config.json"].into_iter();
    let kept: Vec<&str> = kept.filter(|item| root.join(item).exists()).collect();
    let moved = legacy.iter().map(|item| format!("{item} -> .agentic/"));
    let report = json!({
        "from": if configured { "earlier-internal" } else { "unknown" },
        "to": "3.0",
        "kept": kept,
        "moved": moved.collect::<Vec<_>>(),
        "removed": removed,
        "legacy_remaining": remaining,
        "generated": [
            ".agentic/constitution",
            ".agentic/skills",
            ".agentic/playbooks",
            ".agentic/verification",
            ".agentic/config.json",
        ],
        "conflicts": [],
        "manual_actions": manual,
        "existing_evidence_preserved": evidence,
        "bootstrap": bootstrap,
    });
    mkdirs(&artifacts)?;
    let output = artifacts.join("payload-migration-report.json");
    write_text(&output, &format!("{}\n", crate::json::render(&report)))?;
    Ok(report)
}
