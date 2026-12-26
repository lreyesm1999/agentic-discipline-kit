//! `profiles.py`: which kinds of project are in a folder, and the quality gates each needs.

use crate::error::{Error, Result, agentic};
use crate::files::{self, decode_file, opened, posix, resolve, show, which};
use crate::json::{Json, loads};
use crate::text::{str_repr, strip};
use crate::validation::{load_quality_config, validate_quality_config};
use crate::{pattern, payload};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Folders that never hold a project of their own.
const IGNORED_DIRECTORIES: [&str; 14] = [
    ".git",
    ".idea",
    ".tox",
    ".venv",
    ".vscode",
    "__pycache__",
    "artifacts",
    "bin",
    "build",
    "dist",
    "node_modules",
    "obj",
    "target",
    "venv",
];

/// `Profile`, with its quality configuration already read.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub id: String,
    pub label: String,
    pub config: Json,
    /// File patterns, and how sure each one is.
    pub detectors: Vec<(String, f64)>,
}

/// `Detection`.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    pub profile: String,
    pub label: String,
    pub root: PathBuf,
    pub confidence: f64,
    pub evidence: Vec<String>,
}

impl Detection {
    pub fn report(&self, repository_root: &Path) -> Value {
        json!({
            "profile": self.profile,
            "label": self.label,
            "root": location(&self.root, repository_root),
            "confidence": self.confidence,
            "evidence": self.evidence,
        })
    }
}

fn location(folder: &Path, repository_root: &Path) -> String {
    posix(folder.strip_prefix(repository_root).unwrap_or(folder))
}

/// `load_profile`, once its text is read. `config` reads the quality configuration.
fn profile(text: &str, place: &str, config: impl FnOnce(&str) -> Result<Json>) -> Result<Profile> {
    let data = match loads(text) {
        Err(invalid) => {
            return agentic(format!("invalid profile at {place}: {}", invalid.message));
        }
        Ok(data @ Json::Object(_)) => data,
        Ok(_) => return agentic(format!("profile must be a JSON object: {place}")),
    };
    let named = |key: &str| {
        let given = data.get(key).and_then(Json::as_str);
        let given = given.filter(|text| !strip(text).is_empty());
        given.ok_or_else(|| Error::Agentic(format!("profile {key} is required: {place}")))
    };
    let (id, label, config_name) = (named("id")?, named("label")?, named("config")?);
    let listed = match data.get("detectors") {
        None => &[],
        Some(Json::Array(items)) => items.as_slice(),
        Some(_) => return agentic(format!("profile detectors must be an array: {place}")),
    };
    let mut detectors = Vec::new();
    for (index, item) in listed.iter().enumerate() {
        let wrong = |problem: &str| agentic(format!("profile detector {index} {problem}: {place}"));
        if item.as_object().is_none() {
            return wrong("must be an object");
        }
        let pattern = item.get("pattern").and_then(Json::as_str);
        let Some(pattern) = pattern.filter(|text| !strip(text).is_empty()) else {
            return wrong("pattern is required");
        };
        let confidence = match item.get("confidence") {
            // `True` is a number in Python.
            Some(Json::Bool(flag)) => f64::from(u8::from(*flag)),
            Some(number) => number.as_f64().unwrap_or(f64::NAN),
            None => f64::NAN,
        };
        if !(confidence > 0.0 && confidence <= 1.0) {
            return wrong("confidence must be between 0 and 1");
        }
        detectors.push((pattern.to_owned(), confidence));
    }
    Ok(Profile {
        config: config(config_name)?,
        id: strip(id).to_owned(),
        label: strip(label).to_owned(),
        detectors,
    })
}

/// `load_profile` of a file that the user names.
pub fn load_profile(path: &Path) -> Result<Profile> {
    let path = resolve(path)?;
    let place = show(&path);
    let text = match std::fs::read(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return agentic(format!("profile not found: {place}"));
        }
        other => decode_file(&other.map_err(opened(&path))?)?,
    };
    profile(&text, &place, |config| {
        let config = resolve(&path.with_file_name("").join(config))?;
        if !config.is_file() {
            return agentic(format!(
                "profile quality configuration not found: {}",
                show(&config)
            ));
        }
        load_quality_config(&config)
    })
}

/// `load_profiles`: the profiles of the kit, by name, and then those of the user.
pub fn load_profiles(extra: &[PathBuf]) -> Result<Vec<Profile>> {
    let mut profiles: Vec<Profile> = Vec::new();
    let known = payload::names("config/profiles/").map(|name| {
        profile(payload::text(name), name, |config| {
            let config = config.replace("../", "config/");
            let config = loads(payload::text(&config))
                .map_err(|invalid| Error::Value(invalid.to_string()))?;
            match validate_quality_config(&config)?.join("; ") {
                errors if errors.is_empty() => Ok(config),
                errors => agentic(format!("invalid quality configuration: {errors}")),
            }
        })
    });
    let given = extra.iter().map(|path| load_profile(path));
    for profile in known.chain(given) {
        let profile = profile?;
        if profiles.iter().any(|known| known.id == profile.id) {
            return agentic(format!("duplicate profile id: {}", profile.id));
        }
        profiles.push(profile);
    }
    Ok(profiles)
}

/// `_candidate_directories`: folders to look in. Links are not followed.
fn candidate_directories(folder: &Path, depth: i64, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    found.push(folder.to_path_buf());
    if depth <= 0 {
        return;
    }
    let mut below: Vec<PathBuf> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| {
            let name = entry.file_name();
            !IGNORED_DIRECTORIES.iter().any(|ignored| name == *ignored)
        })
        .map(|entry| entry.path())
        .collect();
    below.sort();
    for folder in below {
        candidate_directories(&folder, depth - 1, found);
    }
}

/// `detect_projects`: the shallowest folder of each kind of project.
pub fn detect_projects(root: &Path, profiles: &[Profile], depth: i64) -> Result<Vec<Detection>> {
    if depth < 0 {
        return agentic("max detection depth must be zero or greater");
    }
    let root = resolve(root)?;
    let mut folders = Vec::new();
    candidate_directories(&root, depth, &mut folders);
    let mut detections = Vec::new();
    for folder in &folders {
        for profile in profiles {
            let mut confidence: f64 = 0.0;
            let mut evidence = BTreeSet::new();
            for (pattern, sure) in &profile.detectors {
                let names = pattern::files(folder, pattern)?;
                if !names.is_empty() {
                    confidence = confidence.max(*sure);
                    evidence.extend(names);
                }
            }
            if !evidence.is_empty() {
                detections.push(Detection {
                    profile: profile.id.clone(),
                    label: profile.label.clone(),
                    root: folder.clone(),
                    confidence,
                    evidence: evidence.into_iter().collect(),
                });
            }
        }
    }
    // A manifest at the top normally speaks for the projects of its kind below it.
    detections.sort_by_key(|item| (item.root.components().count(), item.profile.clone()));
    let mut selected: Vec<Detection> = Vec::new();
    for detection in detections {
        let covered = selected.iter().any(|above| {
            above.profile == detection.profile && detection.root.starts_with(&above.root)
        });
        if !covered {
            selected.push(detection);
        }
    }
    selected.sort_by_key(|item| (show(&item.root), item.profile.clone()));
    Ok(selected)
}

/// `requested_projects`.
pub fn requested_projects(
    root: &Path,
    requested: &[String],
    profiles: &[Profile],
) -> Result<Vec<Detection>> {
    let root = resolve(root)?;
    let detection = |id: &String| {
        let Some(profile) = profiles.iter().find(|profile| profile.id == *id) else {
            let mut available: Vec<&str> = profiles.iter().map(|p| p.id.as_str()).collect();
            available.sort_unstable();
            let available = available.join(", ");
            return agentic(format!(
                "profile not found: {id}; available profiles: {available}"
            ));
        };
        Ok(Detection {
            profile: profile.id.clone(),
            label: profile.label.clone(),
            root: root.clone(),
            confidence: 1.0,
            evidence: vec!["explicit profile".into()],
        })
    };
    requested.iter().map(detection).collect()
}

/// `build_quality_config`.
pub fn build_quality_config(
    repository_root: &Path,
    detections: &[Detection],
    profiles: &[Profile],
) -> Result<Json> {
    let root = resolve(repository_root)?;
    let mut gates: Vec<Json> = Vec::new();
    for detection in detections {
        let Some(profile) = profiles.iter().find(|p| p.id == detection.profile) else {
            return agentic(format!("profile not found: {}", detection.profile));
        };
        let place = location(&detection.root, &root);
        let source = profile.config.get("gates").and_then(Json::as_array);
        for gate in source.unwrap_or_default() {
            let mut gate = gate.clone();
            let own = gate.get("name").map(Json::text).unwrap_or_default();
            let name = if place == "." {
                format!("{}/{own}", profile.id)
            } else {
                format!("{}@{place}/{own}", profile.id)
            };
            let name = Json::Str(name);
            if gates.iter().any(|known| known.get("name") == Some(&name)) {
                return agentic(format!("generated duplicate gate name: {}", name.text()));
            }
            gate.set("name", name);
            if place != "." {
                gate.set("working_directory", Json::Str(place.clone()));
            }
            gates.push(gate);
        }
    }
    let text = |text: &str| Json::Str(text.to_owned());
    Ok(Json::Object(vec![
        ("project".into(), Json::Str(files::name(&root))),
        ("artifacts_dir".into(), text("artifacts")),
        ("gates".into(), Json::Array(gates)),
    ]))
}

/// `_command_words`.
fn command_words(command: Option<&Json>) -> Vec<String> {
    match command {
        Some(Json::Array(words)) => words.iter().map(Json::text).collect(),
        Some(Json::Str(text)) => text
            .split(adk_assurance::json::py_isspace)
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// `_package_scripts`: the names of the scripts, or nothing without a readable manifest.
fn package_scripts(folder: &Path) -> Result<Option<Vec<String>>> {
    let manifest = folder.join("package.json");
    if !manifest.is_file() {
        return Ok(None);
    }
    let Ok(bytes) = std::fs::read(&manifest) else {
        return Ok(None);
    };
    let Ok(data) = loads(&decode_file(&bytes)?) else {
        return Ok(None);
    };
    let scripts = data.get("scripts").and_then(Json::as_object);
    let names = scripts.unwrap_or_default().iter();
    Ok(Some(names.map(|(name, _)| name.clone()).collect()))
}

/// The command of a gate for what this machine and this project have, when it is another one.
/// What a project declares is what `pip-audit` has to look at; only a project that declares
/// nothing gets the packages that happen to be installed. `on_path` finds a program.
fn fitted(gate: &Json, folder: &Path, on_path: fn(&str) -> bool) -> Option<&'static str> {
    let words = command_words(gate.get("command"));
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let has = |name: &str| folder.join(name).is_file();
    match words.as_slice() {
        ["python", "-m", "pytest", "-q"] if !on_path("python") && on_path("python3") => {
            Some("python3 -m pytest -q")
        }
        ["pip-audit", "."] if !has("pyproject.toml") => Some(if has("requirements.txt") {
            "pip-audit -r requirements.txt"
        } else {
            "pip-audit"
        }),
        _ => None,
    }
}

/// The folder where a gate runs.
fn folder_of(gate: &Json, root: &Path) -> PathBuf {
    match gate.get("working_directory").and_then(Json::as_str) {
        Some(below) => root.join(below),
        None => root.to_path_buf(),
    }
}

/// `_unavailable_reason`: why a generated gate cannot run here.
fn unavailable_reason(
    gate: &Json,
    root: &Path,
    on_path: fn(&str) -> bool,
) -> Result<Option<String>> {
    let words = command_words(gate.get("command"));
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let Some(executable) = words.first() else {
        return Ok(None);
    };
    if !on_path(executable) {
        return Ok(Some(format!("executable not found on PATH: {executable}")));
    }
    let folder = folder_of(gate, root);
    match words.as_slice() {
        ["python" | "python3", "-m", "pytest", ..] if !on_path("pytest") => {
            Ok(Some("executable not found on PATH: pytest".into()))
        }
        ["npm", rest @ ..] => {
            let Some(scripts) = package_scripts(&folder)? else {
                return Ok(Some("package.json not found".into()));
            };
            let script = match rest {
                ["run" | "run-script", name, ..] => Some(*name),
                ["test", ..] => Some("test"),
                _ => None,
            };
            let missing = script.filter(|script| !scripts.iter().any(|known| known == script));
            Ok(
                missing
                    .map(|script| format!("package.json defines no {} script", str_repr(script))),
            )
        }
        ["npx", binary, ..] => {
            // Without `node_modules` nothing is known yet, and that relaxes nothing.
            let modules = folder.join("node_modules");
            let provides = |ending: &str| {
                let name = format!("{binary}{ending}");
                modules.join(".bin").join(name).exists()
            };
            let missing =
                modules.is_dir() && !["", ".cmd", ".ps1", ".exe"].into_iter().any(provides);
            let binary = str_repr(binary);
            Ok(missing.then(|| format!("node_modules provides no {binary} binary")))
        }
        _ => Ok(None),
    }
}

/// Whether a gate counts: `gate.get("required", True)`.
pub fn is_required(gate: &Json) -> bool {
    gate.get("required").is_none_or(Json::truthy)
}

/// `annotate_gate_availability`: gates that cannot run here are relaxed, and say why.
pub fn annotate_gate_availability(repository_root: &Path, config: &mut Json) -> Result<()> {
    let root = resolve(repository_root)?;
    let mut gates = config
        .get("gates")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .to_vec();
    for gate in &mut gates {
        if let Some(command) = fitted(gate, &folder_of(gate, &root), which) {
            gate.set("command", Json::Str(command.to_owned()));
        }
        if let Some(reason) = unavailable_reason(gate, &root, which)? {
            gate.set("required", Json::Bool(false));
            gate.set("note", Json::Str(format!("disabled by init: {reason}")));
        }
    }
    // A project that checks nothing is not configured, and git needs no other tool.
    if !gates.is_empty() && !gates.iter().any(is_required) {
        gates.push(Json::from(&json!({
            "name": "repository/diff-check",
            "command": ["git", "diff", "--check"],
            "required": true,
            "note": "added by init: every other generated gate needs tooling this project \
                     does not have yet",
        })));
    }
    config.set("gates", Json::Array(gates));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gate(command: &str) -> Json {
        loads(&format!(r#"{{"command": "{command}"}}"#)).unwrap()
    }

    #[test]
    fn a_gate_runs_with_the_python_that_there_is() {
        let tests = gate("python -m pytest -q");
        let folder = Path::new(".");
        let other = Some("python3 -m pytest -q");
        assert_eq!(fitted(&tests, folder, |name| name == "python3"), other);
        assert_eq!(fitted(&tests, folder, |_| true), None);
        assert_eq!(fitted(&tests, folder, |_| false), None);
        assert_eq!(fitted(&gate("ruff check ."), folder, |_| false), None);
    }

    #[test]
    fn the_audit_reads_what_the_project_declares() {
        let folder = format!("adk-project-profiles-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let audit = || fitted(&gate("pip-audit ."), &folder, |_| true);
        assert_eq!(audit(), Some("pip-audit"));
        std::fs::write(folder.join("requirements.txt"), "").unwrap();
        assert_eq!(audit(), Some("pip-audit -r requirements.txt"));
        std::fs::write(folder.join("pyproject.toml"), "").unwrap();
        assert_eq!(audit(), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_gate_needs_pytest_and_not_only_python() {
        let reason = |on_path| {
            let tests = gate("python3 -m pytest -q");
            unavailable_reason(&tests, Path::new("."), on_path).unwrap()
        };
        assert_eq!(reason(|_| true), None);
        let missing = |name: &str| Some(format!("executable not found on PATH: {name}"));
        assert_eq!(reason(|name| name != "pytest"), missing("pytest"));
        assert_eq!(reason(|_| false), missing("python3"));
    }
}
