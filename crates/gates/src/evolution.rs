//! `evolution.py`: what a change leaves behind.

use crate::Validate;
use crate::error::{GateError, Result, refuse};
use crate::files::{self, load_json, write_text};
use crate::git;
use crate::integrity::is_added;
use crate::json::{Json, dict, list};
use crate::pattern::{IGNORECASE, characters, pattern};
use crate::text::{after_first, split_lines, strip};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const TEMPORARY_PREFIXES: [&str; 4] = ["debug_", "inspect_", "reproduce_", "migration_helper"];

pattern!(
    fallback,
    r"except\s+[^:]+:\s*[\r\n]+\s*(?:return|use_|fallback)",
    IGNORECASE
);

pub fn lifecycle_path(project_root: &Path) -> Result<PathBuf> {
    Ok(files::resolve(project_root)?
        .join(".agentic")
        .join("evolution")
        .join("lifecycle.json"))
}

pub fn load_lifecycle(project_root: &Path, validate: Validate<'_>) -> Result<Value> {
    let path = lifecycle_path(project_root)?;
    if !files::exists(&path)? {
        return Ok(json!({"schema_version": "1", "artifacts": []}));
    }
    let registry = load_json(&path, "evolution registry")?;
    let errors = validate(&registry, "evolution.schema.json")?;
    if errors.is_empty() {
        Ok(registry)
    } else {
        refuse(format!("invalid evolution registry: {}", errors.join("; ")))
    }
}

pub fn register_lifecycle(project_root: &Path, item: &Value, validate: Validate<'_>) -> Result<()> {
    if ["id", "path", "state"]
        .iter()
        .any(|key| item.get(key).is_none())
    {
        return refuse("lifecycle item requires id, path, and state");
    }
    let mut registry = load_lifecycle(project_root, validate)?;
    if let Some(Value::Array(artifacts)) = registry.get_mut("artifacts") {
        artifacts.retain(|existing| existing["id"] != item["id"]);
        artifacts.push(item.clone());
    }
    let output = lifecycle_path(project_root)?;
    files::make_folders(files::parent(&output))?;
    write_text(&output, &format!("{}\n", Json::from(&registry).pretty()))
}

/// Groups consecutive added lines, so that a fallback over several lines is seen whole.
fn added_blocks(diff: &str) -> Vec<Vec<&str>> {
    let mut blocks = vec![Vec::new()];
    for line in split_lines(diff) {
        if !is_added(line) {
            blocks.push(Vec::new());
        } else if let Some(block) = blocks.last_mut() {
            block.push(after_first(line));
        }
    }
    blocks.retain(|block| !block.is_empty());
    blocks
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hygiene {
    pub temporary_artifacts: Vec<Value>,
    pub unauthorized_fallbacks: Vec<String>,
    pub unresolved_deprecations: Vec<Value>,
    pub unresolved_removals: Vec<String>,
    pub new_temporary_artifacts: Vec<String>,
}

impl Hygiene {
    pub fn passed(&self) -> bool {
        self.unauthorized_fallbacks.is_empty()
            && self.unresolved_deprecations.is_empty()
            && self.unresolved_removals.is_empty()
            && self.new_temporary_artifacts.is_empty()
    }
}

impl From<&Hygiene> for Json {
    fn from(hygiene: &Hygiene) -> Json {
        let none = || Json::List(Vec::new());
        dict([
            ("status", crate::verdict(hygiene.passed()).into()),
            ("temporary_artifacts", list(&hygiene.temporary_artifacts)),
            (
                "unauthorized_fallbacks",
                list(&hygiene.unauthorized_fallbacks),
            ),
            ("superseded_active", none()),
            ("stale_feature_flags", none()),
            ("orphan_tests", none()),
            ("stale_instructions", none()),
            (
                "unresolved_deprecations",
                list(&hygiene.unresolved_deprecations),
            ),
            ("unresolved_removals", list(&hygiene.unresolved_removals)),
            (
                "new_temporary_artifacts",
                list(&hygiene.new_temporary_artifacts),
            ),
        ])
    }
}

pub fn hygiene(
    project_root: &Path,
    base_ref: Option<&str>,
    validate: Validate<'_>,
) -> Result<Hygiene> {
    let root = files::resolve(project_root)?;
    let mut changed = Vec::new();
    let mut diff = String::new();
    if let Some(base_ref) = base_ref.filter(|base_ref| !base_ref.is_empty()) {
        // What git refuses leaves nothing to look at, as in Python.
        let mut ask = || -> Result<()> {
            changed = git::changed_files(base_ref, Some(&root))?;
            diff = git::diff(base_ref, Some(&root))?;
            Ok(())
        };
        match ask() {
            Ok(()) | Err(GateError::Agentic(_)) => {}
            Err(error) => return Err(error),
        }
    }
    let mut new_temporary_artifacts: Vec<String> = Vec::new();
    for relative in changed {
        let name = files::name(Path::new(&relative)).to_lowercase();
        let temporary = TEMPORARY_PREFIXES.iter().any(|p| name.starts_with(p));
        if temporary && !new_temporary_artifacts.contains(&relative) {
            new_temporary_artifacts.push(relative);
        }
    }
    let mut unauthorized_fallbacks = Vec::new();
    for block in added_blocks(&diff) {
        let text = characters(&block.join("\n"));
        for found in fallback().find_all(&text) {
            let line = text[..found.start()].iter().filter(|c| **c == '\n').count();
            unauthorized_fallbacks.push(strip(block[line]).to_owned());
        }
    }
    let lifecycle = load_lifecycle(&root, validate)?;
    let artifacts = lifecycle["artifacts"].as_array().cloned();
    let artifacts = artifacts.unwrap_or_default();
    let in_state =
        |state: &'static str| artifacts.iter().filter(move |item| item["state"] == state);
    let mut unresolved_removals = Vec::new();
    for item in in_state("REMOVE") {
        let path = item["path"].as_str().unwrap_or_default();
        if files::exists(&root.join(path))? {
            unresolved_removals.push(item["id"].as_str().unwrap_or_default().to_owned());
        }
    }
    Ok(Hygiene {
        temporary_artifacts: in_state("TEMPORARY").cloned().collect(),
        unauthorized_fallbacks,
        unresolved_deprecations: in_state("DEPRECATE")
            .filter(|item| {
                item.get("removal_condition")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
            })
            .cloned()
            .collect(),
        unresolved_removals,
        new_temporary_artifacts,
    })
}
