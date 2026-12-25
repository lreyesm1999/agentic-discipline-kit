//! `acceptance.py`: from acceptance features to their checked form.

use crate::Validate;
use crate::error::{Result, refuse};
use crate::files;
use crate::json::Json;
use crate::pattern::{IGNORECASE, characters, pattern};
use crate::text::{repr, split_lines, strip, words};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;

pattern!(requirement, r"#\s*REQ:\s*(.+)", IGNORECASE);
pattern!(identifier, r"@AC-\d+", IGNORECASE);
pattern!(scenario_line, r"Scenario:\s*(.+)", IGNORECASE);
pattern!(step_line, r"(Given|When|Then|And)\s+(.+)", IGNORECASE);
pattern!(
    unsupported_line,
    r"(Scenario Outline|Background|Examples|Rule|But):?\b",
    IGNORECASE
);

pub fn parse_feature_text(text: &str, feature_id: &str, validate: Validate<'_>) -> Result<Value> {
    let mut scenarios: Vec<Value> = Vec::new();
    let mut requirements: Vec<String> = Vec::new();
    let mut pending_id = String::new();
    let mut pending_tags: Vec<String> = Vec::new();
    let mut unsupported = Vec::new();

    for raw in split_lines(text) {
        let line = strip(raw);
        let letters = characters(line);
        let part =
            |found: &crate::pattern::Match, group| found.group(&letters, group).unwrap_or_default();
        if let Some(found) = requirement().match_start(&letters) {
            requirements = part(&found, 1)
                .split(',')
                .flat_map(words)
                .map(str::to_owned)
                .collect();
            continue;
        }
        if line.starts_with('@') {
            for tag in words(line).filter(|word| word.starts_with('@')) {
                pending_tags.push(tag[1..].to_owned());
                if identifier().full_match(&characters(tag)).is_some() {
                    pending_id = tag[1..].to_uppercase();
                }
            }
            continue;
        }
        if let Some(found) = scenario_line().match_start(&letters) {
            let id = if pending_id.is_empty() {
                format!("AC-{:03}", scenarios.len() + 1)
            } else {
                std::mem::take(&mut pending_id)
            };
            scenarios.push(json!({
                "id": id,
                "requirements": requirements,
                "name": strip(&part(&found, 1)),
                "tags": std::mem::take(&mut pending_tags),
                "steps": [],
            }));
            continue;
        }
        if let Some(found) = step_line().match_start(&letters)
            && let Some(Value::Array(steps)) = scenarios.last_mut().map(|s| &mut s["steps"])
        {
            steps.push(json!({
                "kind": part(&found, 1).to_lowercase(),
                "text": part(&found, 2),
            }));
        }
        if unsupported_line().match_start(&letters).is_some() {
            unsupported.push(line);
        }
    }

    let result = json!({"feature_id": feature_id, "scenarios": scenarios});
    let mut errors = validate_acceptance_ir(&result, validate)?;
    if !unsupported.is_empty() {
        errors.push(format!(
            "unsupported Gherkin syntax: {}",
            unsupported.join(", ")
        ));
    }
    if errors.is_empty() {
        Ok(result)
    } else {
        refuse(format!("invalid acceptance feature: {}", errors.join("; ")))
    }
}

pub fn validate_acceptance_ir(result: &Value, validate: Validate<'_>) -> Result<Vec<String>> {
    let mut errors = validate(result, "acceptance-ir.schema.json")?;
    let empty = Vec::new();
    let list = |value: &Value, key: &str| match value.get(key) {
        Some(Value::Array(items)) => items.clone(),
        _ => Vec::new(),
    };
    let scenarios = result["scenarios"].as_array().unwrap_or(&empty);
    let mut seen = HashSet::new();
    for (index, scenario) in scenarios.iter().enumerate() {
        if !scenario.is_object() {
            continue;
        }
        if let Some(id) = scenario["id"].as_str()
            && !seen.insert(id)
        {
            errors.push(format!(
                "scenarios.{index}.id: duplicate scenario id {}",
                repr(id)
            ));
        }
        if list(scenario, "requirements").is_empty() {
            errors.push(format!(
                "scenarios.{index}.requirements: at least one requirement is required"
            ));
        }
        let steps = list(scenario, "steps");
        for kind in ["given", "when", "then"] {
            if !steps.iter().any(|step| step["kind"] == kind) {
                errors.push(format!("scenarios.{index}.steps: missing {kind} step"));
            }
        }
    }
    if scenarios.is_empty() {
        errors.push("scenarios: at least one scenario is required".to_owned());
    }
    Ok(errors)
}

pub fn compile_feature(input: &Path, output: &Path, validate: Validate<'_>) -> Result<Value> {
    let text = files::read_text(input)?;
    let name = files::name(input);
    let suffix = adk_assurance::paths::suffix(&name);
    let stem = &name[..name.len() - suffix.len()];
    let result = parse_feature_text(&text, stem, validate)?;
    files::make_folders(files::parent(output))?;
    files::write_text(output, &Json::from(&result).pretty())?;
    Ok(result)
}
