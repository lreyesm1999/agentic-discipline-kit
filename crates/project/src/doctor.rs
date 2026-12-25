//! `command_doctor`: the facts of an installation, and the readiness of the project.

use crate::error::{Error, Result};
use crate::files::{resolve, show, which};
use crate::json::Json;
use crate::profiles::is_required;
use crate::readiness::{self, EXPECTED_DISCIPLINES, skill_count};
use crate::report::usable;
use crate::text::first_word;
use crate::validation::load_quality_config;
use adk_assurance_plane::measure::git;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

/// The options of `doctor`.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// `--config`, relative to the working directory of the process.
    pub config: Option<PathBuf>,
    pub check_tools: bool,
    /// `--fast`: without comparing the files with the index.
    pub fast: bool,
}

/// `_doctor_root`: the installed project, or the checkout of the kit, that encloses `current`.
pub fn doctor_root(current: &Path) -> Result<PathBuf> {
    let current = resolve(current)?;
    let holds = |folder: &&Path| {
        let either = [".agentic", "disciplines"].map(|name| folder.join(name).is_dir());
        folder.join("AGENTS.md").is_file() && either.contains(&true)
    };
    let found = current.ancestors().find(holds).unwrap_or(&current);
    Ok(found.to_path_buf())
}

/// The program that a gate runs.
fn program(command: Option<&Json>) -> Result<String> {
    let word = match command {
        Some(Json::Array(words)) => words.first().map(Json::text),
        Some(command) => first_word(&command.text())?,
        None => None,
    };
    word.ok_or_else(|| Error::Value("a gate has a command without words".into()))
}

/// The report of `doctor` for the project that encloses `current`. Its text for a person is
/// `readiness::render` of its `readiness`.
pub fn doctor(current: &Path, options: &Options) -> Result<Value> {
    let root = doctor_root(current)?;
    let git_available = which("git");
    let inside = || git(&root, &["rev-parse", "--is-inside-work-tree"]);
    let git_worktree = git_available && inside().is_ok_and(|answer| answer == "true");
    let skills = skill_count(&root);
    let given = options.config.clone();
    let config_path = given
        .filter(|path| !path.as_os_str().is_empty())
        .or_else(|| {
            ["agentic.config.json", "agentic.config.example.json"]
                .map(|name| root.join(name))
                .into_iter()
                .find(|path| path.is_file())
        });
    let mut tools = Map::new();
    let mut tool_missing = false;
    let mut config_error = None;
    let config = match config_path.as_deref().map(load_quality_config) {
        Some(Err(error)) if error.is_agentic() => {
            config_error = Some(error.to_string());
            None
        }
        other => other.transpose()?,
    };
    if let Some(config) = config.as_ref().filter(|_| options.check_tools) {
        let gates = config.get("gates").and_then(Json::as_array);
        for gate in gates.unwrap_or_default() {
            let program = program(gate.get("command"))?;
            let available = which(&program);
            tools.insert(program, available.into());
            // A gate that `init` relaxed is shown and fails nothing.
            tool_missing |= !available && is_required(gate);
        }
    }
    let either =
        |name: &str| root.join(".agentic").join(name).is_file() || root.join(name).is_file();
    let agents_md = root.join("AGENTS.md").is_file();
    let master_prompt = either("MASTER_PROMPT.md");
    let config_file = config_path.as_ref().is_some_and(|path| path.is_file());
    let config_schema = either("schemas/agentic-config.schema.json");
    let report = readiness::inspect(&root, !options.fast, config_path.as_deref())?;
    let passed = usable(&report)
        && git_worktree
        && skills >= EXPECTED_DISCIPLINES
        && [agents_md, master_prompt, config_file, config_schema] == [true; 4]
        && config.is_some()
        && !tool_missing;
    Ok(json!({
        "python": null,
        "git": git_available,
        "git_worktree": git_worktree,
        "package_version": crate::VERSION,
        "agents_md": agents_md,
        "master_prompt": master_prompt,
        "config": config_file,
        "config_schema": config_schema,
        "config_path": config_path.as_deref().map(show),
        "config_valid": config.is_some(),
        "config_error": config_error,
        "tools": tools,
        "skills": skills,
        "readiness": report,
        "status": if passed { "PASS" } else { "FAIL" },
    }))
}
