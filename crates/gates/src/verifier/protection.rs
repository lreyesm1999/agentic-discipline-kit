//! `verifier/protection.py`.

use super::registry::{load_registry, text, write_registry};
use super::schema::load_and_validate_verifier;
use crate::Validate;
use crate::error::{Result, refuse};
use crate::files::{self, sha256_file};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn metadata_path(project_root: &Path, entry: &Value) -> Result<PathBuf> {
    let directory = project_root.join(text(entry, "path"));
    files::resolve(&directory.join("verifier.json"))
}

/// The protected verifiers that are missing or no longer what was protected.
pub fn check_protected_verifiers(
    project_root: &Path,
    validate: Validate<'_>,
) -> Result<Vec<String>> {
    let registry = load_registry(project_root, validate)?;
    let mut findings = Vec::new();
    for entry in registry["verifiers"].as_array().into_iter().flatten() {
        if text(entry, "trust") != "PROTECTED" {
            continue;
        }
        let metadata = metadata_path(project_root, entry)?;
        let recorded = text(entry, "metadata_sha256");
        let state = if !files::is_file(&metadata)? {
            "missing"
        } else if !recorded.is_empty() && sha256_file(&metadata)? != recorded {
            "changed"
        } else {
            continue;
        };
        findings.push(format!("protected verifier {state}: {}", text(entry, "id")));
    }
    Ok(findings)
}

pub fn protect_verifier(
    project_root: &Path,
    verifier_id: &str,
    validate: Validate<'_>,
) -> Result<Value> {
    let mut registry = load_registry(project_root, validate)?;
    let mut entries = registry["verifiers"].as_array_mut().into_iter().flatten();
    let Some(entry) = entries.find(|entry| text(entry, "id") == verifier_id) else {
        return refuse(format!("verifier not found: {verifier_id}"));
    };
    let metadata = metadata_path(project_root, entry)?;
    if !files::is_file(&metadata)? {
        return refuse(format!("verifier metadata not found: {verifier_id}"));
    }
    let contract = load_and_validate_verifier(&metadata, validate)?;
    if contract["sensitivity"]["status"] != "PROVEN" {
        return refuse("only sensitivity-validated verifiers can be protected");
    }
    entry["trust"] = "PROTECTED".into();
    entry["metadata_sha256"] = sha256_file(&metadata)?.into();
    let entry = entry.clone();
    write_registry(project_root, &registry)?;
    Ok(entry)
}
