//! `validation.py`: documents, their schemas and the quality configuration.

use crate::error::{Error, Result, agentic};
use crate::files::{decode_file, opened, show};
use crate::json::{Json, loads};
use crate::text::str_repr;
use crate::{payload, regex_syntax, schema};
use std::io::ErrorKind;
use std::path::Path;

/// `escapes_project_root`: a path is read with the rules of Windows, which know every way out.
pub fn escapes_project_root(relative: &str) -> bool {
    relative.starts_with(['/', '\\'])
        || relative.chars().nth(1) == Some(':')
        || relative.split(['/', '\\']).any(|part| part == "..")
}

/// `load_json`.
pub fn load_json(path: &Path, label: &str) -> Result<Json> {
    let bytes = match std::fs::read(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return agentic(format!("{label} not found: {}", show(path)));
        }
        other => other.map_err(opened(path))?,
    };
    match loads(&decode_file(&bytes)?) {
        Err(invalid) => agentic(format!(
            "{label} is invalid JSON at line {}, column {}: {}",
            invalid.line, invalid.column, invalid.message
        )),
        Ok(document @ Json::Object(_)) => Ok(document),
        Ok(_) => agentic(format!("{label} must be a JSON object")),
    }
}

/// `load_schema`, always from the payload.
pub fn load_schema(name: &str) -> Result<Json> {
    let path = format!("schemas/{name}");
    if payload::names(&path).next() != Some(path.as_str()) {
        return agentic(format!("schema not found: {name}"));
    }
    loads(payload::text(&path)).map_err(|invalid| Error::Value(invalid.to_string()))
}

/// `validate_schema`.
pub fn validate_schema(data: &Json, name: &str) -> Result<Vec<String>> {
    let found = schema::violations(&load_schema(name)?, data);
    Ok(found.iter().map(schema::Violation::text).collect())
}

/// `validate_quality_config`.
pub fn validate_quality_config(config: &Json) -> Result<Vec<String>> {
    let mut errors = validate_schema(config, "agentic-config.schema.json")?;
    let Some(gates) = config.get("gates").and_then(Json::as_array) else {
        return Ok(errors);
    };
    let mut names: Vec<&str> = Vec::new();
    let mut has_required = false;
    for (index, gate) in gates.iter().enumerate() {
        if gate.as_object().is_none() {
            continue;
        }
        if let Some(name) = gate.get("name").and_then(Json::as_str) {
            if names.contains(&name) {
                let name = str_repr(name);
                errors.push(format!("gates.{index}.name: duplicate gate name {name}"));
            }
            names.push(name);
        }
        has_required |= gate
            .get("required")
            .is_none_or(|flag| *flag == Json::Bool(true));
        let directory = gate.get("working_directory").and_then(Json::as_str);
        if directory.is_some_and(escapes_project_root) {
            errors.push(format!(
                "gates.{index}.working_directory: must stay inside the project root"
            ));
        }
        check_metrics(gate, index, &mut errors);
    }
    if !gates.is_empty() && !has_required {
        errors.push("gates: at least one gate must be required".into());
    }
    Ok(errors)
}

fn check_metrics(gate: &Json, index: usize, errors: &mut Vec<String>) {
    let parser = gate.get("parser");
    let metrics = parser.and_then(|parser| parser.get("metrics"));
    let metrics = metrics.and_then(Json::as_object).unwrap_or_default();
    let kind = parser.and_then(|parser| parser.get("type"));
    if kind.and_then(Json::as_str) == Some("regex") {
        for (metric, pattern) in metrics {
            let problem = match pattern {
                Json::Str(pattern) => regex_syntax::check(pattern).err(),
                Json::Array(_) => Some("unhashable type: 'list'".into()),
                Json::Object(_) => Some("unhashable type: 'dict'".into()),
                _ => Some("first argument must be string or compiled pattern".into()),
            };
            if let Some(problem) = problem {
                errors.push(format!(
                    "gates.{index}.parser.metrics.{metric}: invalid regex: {problem}"
                ));
            }
        }
    }
    let thresholds = gate.get("thresholds").and_then(Json::as_object);
    for (metric, rules) in thresholds.unwrap_or_default() {
        let place = format!("gates.{index}.thresholds.{metric}");
        if !metrics.iter().any(|(declared, _)| declared == metric) {
            errors.push(format!("{place}: metric is not declared by the parser"));
        }
        for (operator, limit) in rules.as_object().unwrap_or_default() {
            if limit.as_f64().is_some_and(|limit| !limit.is_finite()) {
                errors.push(format!("{place}.{operator}: value must be finite"));
            }
        }
    }
}

/// `load_quality_config`.
pub fn load_quality_config(path: &Path) -> Result<Json> {
    let config = load_json(path, "quality configuration")?;
    let errors = validate_quality_config(&config)?;
    if !errors.is_empty() {
        let errors = errors.join("; ");
        return agentic(format!("invalid quality configuration: {errors}"));
    }
    for gate in config
        .get("gates")
        .and_then(Json::as_array)
        .unwrap_or_default()
    {
        // The one number that the schema lets through as `NaN`.
        let timeout = gate.get("timeout_seconds").and_then(Json::as_f64);
        if timeout.is_some_and(f64::is_nan) {
            return agentic("invalid quality configuration: timeout_seconds must be finite");
        }
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_limit_that_is_no_number_is_refused() {
        let path = std::env::temp_dir().join(format!("adk-project-nan-{}", std::process::id()));
        let gate = r#"{"name": "a", "command": "b", "timeout_seconds": NaN}"#;
        std::fs::write(&path, format!(r#"{{"project": "p", "gates": [{gate}]}}"#)).unwrap();
        let error = load_quality_config(&path).unwrap_err();
        assert!(
            error
                .to_string()
                .ends_with("timeout_seconds must be finite")
        );
        std::fs::remove_file(path).unwrap();
        assert!(load_schema("agentic-config").is_err());
    }
}
