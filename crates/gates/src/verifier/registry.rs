//! `verifier/registry.py`.

use super::schema::load_and_validate_verifier;
use crate::Validate;
use crate::clock;
use crate::error::{GateError, Result, refuse};
use crate::files::{self, Call, failure, load_json, sha256_file, write_text};
use crate::json::Json;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub fn verification_root(project_root: &Path) -> Result<PathBuf> {
    Ok(files::resolve(project_root)?
        .join(".agentic")
        .join("verification"))
}

pub fn registry_path(project_root: &Path) -> Result<PathBuf> {
    Ok(verification_root(project_root)?.join("registry.json"))
}

pub fn load_registry(project_root: &Path, validate: Validate<'_>) -> Result<Value> {
    let path = registry_path(project_root)?;
    if !files::exists(&path)? {
        return Ok(json!({"schema_version": "1", "verifiers": []}));
    }
    let registry = load_json(&path, "verifier registry")?;
    let errors = validate(&registry, "verifier-registry.schema.json")?;
    if errors.is_empty() {
        Ok(registry)
    } else {
        refuse(format!("invalid verifier registry: {}", errors.join("; ")))
    }
}

pub(super) fn write_registry(project_root: &Path, registry: &Value) -> Result<()> {
    let path = registry_path(project_root)?;
    files::make_folders(files::parent(&path))?;
    write_text(&path, &format!("{}\n", Json::from(registry).pretty()))
}

pub fn list_verifiers(project_root: &Path, validate: Validate<'_>) -> Result<Vec<Value>> {
    let registry = load_registry(project_root, validate)?;
    Ok(registry["verifiers"]
        .as_array()
        .cloned()
        .unwrap_or_default())
}

/// The text of a field its schema requires.
pub(super) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

/// The contract of a registered verifier, checked again, and the folder it lives in.
pub fn load_verifier(
    project_root: &Path,
    verifier_id: &str,
    validate: Validate<'_>,
) -> Result<(Value, PathBuf)> {
    let entries = list_verifiers(project_root, validate)?;
    let Some(entry) = entries.iter().find(|e| text(e, "id") == verifier_id) else {
        return refuse(format!("verifier not found: {verifier_id}"));
    };
    let root = files::resolve(project_root)?;
    let directory = files::resolve(&root.join(text(entry, "path")))?;
    if !directory.starts_with(&root) {
        return refuse(format!(
            "verifier path escapes project root: {}",
            text(entry, "path")
        ));
    }
    let metadata_path = directory.join("verifier.json");
    let recorded = text(entry, "metadata_sha256");
    if text(entry, "trust") == "PROTECTED" && !recorded.is_empty() {
        let same = files::is_file(&metadata_path)? && sha256_file(&metadata_path)? == recorded;
        if !same {
            return refuse(format!("protected verifier changed: {verifier_id}"));
        }
    }
    let metadata = load_and_validate_verifier(&metadata_path, validate)?;
    if text(&metadata, "id") != verifier_id {
        return refuse(format!(
            "verifier id mismatch: registry={verifier_id}, metadata={}",
            text(&metadata, "id")
        ));
    }
    Ok((metadata, directory))
}

/// Copies a verifier package into the project and records it. A failure leaves neither.
pub fn register_verifier(
    source: &Path,
    project_root: &Path,
    validate: Validate<'_>,
) -> Result<Value> {
    let source = files::resolve(source)?;
    let source = if files::is_dir(&source)? {
        source.as_path()
    } else {
        files::parent(&source)
    };
    let metadata = load_and_validate_verifier(&source.join("verifier.json"), validate)?;
    let id = text(&metadata, "id");
    let destination = verification_root(project_root)?.join("generated").join(id);
    let registered = || refuse(format!("verifier already registered: {id}"));
    if files::exists(&destination)? {
        return registered();
    }
    if destination.starts_with(source) {
        return refuse(format!(
            "a verifier package cannot contain the project it is registered in: {}",
            files::show(source)
        ));
    }
    files::make_folders(files::parent(&destination))?;
    let copy = files::beside(&destination);
    let finish = || {
        let problems = files::copy_tree(source, &copy)?;
        if !problems.is_empty() {
            return Err(GateError::Other(format!("[{}]", problems.join(", "))));
        }
        let mut registry = load_registry(project_root, validate)?;
        let Some(entries) = registry["verifiers"].as_array_mut() else {
            return refuse("invalid verifier registry: verifiers");
        };
        if entries.iter().any(|entry| text(entry, "id") == id) {
            return registered();
        }
        let proven = metadata["sensitivity"]["status"] == "PROVEN";
        let root = files::resolve(project_root)?;
        let relative = destination.strip_prefix(&root).unwrap_or(&destination);
        let entry = json!({
            "id": id,
            "path": files::posix(relative),
            "trust": if proven { "VALIDATED" } else { "DRAFT" },
            "persistence": metadata["persistence"],
            "last_validation": proven.then(clock::now),
            "metadata_sha256": sha256_file(&copy.join("verifier.json"))?,
        });
        entries.push(entry.clone());
        std::fs::rename(&copy, &destination)
            .map_err(|error| failure(&error, Call::System, &destination))?;
        if let Err(error) = write_registry(project_root, &registry) {
            discard(&destination)?;
            return Err(error);
        }
        Ok(entry)
    };
    let finished = finish();
    if finished.is_err() && copy.exists() {
        discard(&copy)?;
    }
    finished
}

fn discard(folder: &Path) -> Result<()> {
    std::fs::remove_dir_all(folder).map_err(|error| failure(&error, Call::System, folder))
}
