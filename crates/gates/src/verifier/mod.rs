//! `verifier`: contracts of deterministic checks, their registry, and running them.

pub mod executor;
pub mod protection;
pub mod registry;
pub mod schema;

use crate::error::{Result, refuse};
use crate::files::{self, sha256_file};
use serde_json::{Value, json};
use std::path::Path;

/// `result.artifact_hashes`: the files among `paths` that exist inside the project.
pub fn artifact_hashes(project_root: &Path, paths: &[String]) -> Result<Vec<Value>> {
    let root = files::resolve(project_root)?;
    let mut found = Vec::new();
    for relative in paths {
        found.extend(artifact(&root, &root.join(relative))?);
    }
    Ok(found)
}

/// The record of one file, if it is a file inside the resolved `root`.
fn artifact(root: &Path, path: &Path) -> Result<Option<Value>> {
    let path = files::resolve(path)?;
    if !files::is_file(&path)? {
        return Ok(None);
    }
    let Ok(relative) = path.strip_prefix(root) else {
        return Ok(None);
    };
    Ok(Some(json!({
        "path": files::posix(relative),
        "sha256": sha256_file(&path)?,
    })))
}

/// `sensitivity.sensitivity_status`: whether a contract that claims to be proven has the
/// evidence it names.
pub fn sensitivity_status(
    metadata: &Value,
    project_root: &Path,
    directory: &Path,
) -> Result<&'static str> {
    let sensitivity = &metadata["sensitivity"];
    if sensitivity["status"] != "PROVEN" {
        return Ok("DRAFT");
    }
    let Some(evidence) = sensitivity["evidence"].as_str().filter(|e| !e.is_empty()) else {
        return refuse("validated verifier is missing sensitivity evidence");
    };
    let in_project = files::resolve(&project_root.join(evidence))?;
    let inside = in_project.starts_with(files::resolve(project_root)?);
    if inside && files::is_file(&in_project)?
        || files::is_file(&files::resolve(&directory.join(evidence))?)?
    {
        Ok("VALIDATED")
    } else {
        refuse(format!("sensitivity evidence not found: {evidence}"))
    }
}
