//! `verifier/schema.py`.

use crate::Validate;
use crate::error::{GateError, Result, refuse};
use crate::files::{escapes_project_root, load_json};
use crate::json::Json;
use serde_json::Value;
use std::path::Path;

pub fn validate_verifier(metadata: &Value, validate: Validate<'_>) -> Result<Vec<String>> {
    let mut errors = validate(metadata, "verifier.schema.json")?;
    if metadata["working_directory"]
        .as_str()
        .is_some_and(escapes_project_root)
    {
        errors.push("working_directory: must stay inside the project root".to_owned());
    }
    let sensitivity = &metadata["sensitivity"];
    let proven = sensitivity["status"] == "PROVEN";
    if proven && sensitivity["evidence"].as_str().is_none_or(str::is_empty) {
        errors.push("sensitivity.evidence: required when status is PROVEN".to_owned());
    }
    if metadata["protected"] == true && !proven {
        if let Some(other) = metadata.get("sensitivity").filter(|s| !s.is_object()) {
            return Err(GateError::Crash(format!(
                "AttributeError: '{}' object has no attribute 'get'",
                Json::from(other).type_name()
            )));
        }
        errors.push("protected verifiers must have PROVEN sensitivity".to_owned());
    }
    Ok(errors)
}

pub fn load_and_validate_verifier(path: &Path, validate: Validate<'_>) -> Result<Value> {
    let metadata = load_json(path, "verifier contract")?;
    let errors = validate_verifier(&metadata, validate)?;
    if errors.is_empty() {
        Ok(metadata)
    } else {
        refuse(format!("invalid verifier contract: {}", errors.join("; ")))
    }
}
