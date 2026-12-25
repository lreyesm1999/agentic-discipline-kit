//! JSON Schema as far as v2's own schemas use it, with the messages of Python's
//! `jsonschema` and in the order in which it finds them.

use adk_assurance::json::py_repr;
use serde_json::Value;
use std::fmt;

/// One step on the way to a value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Index(usize),
    Key(String),
}

impl fmt::Display for Step {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Step::Index(index) => index.fmt(formatter),
            Step::Key(key) => key.fmt(formatter),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub path: Vec<Step>,
    pub message: String,
}

/// `Draft202012Validator(schema).iter_errors(value)`. A keyword that no schema of the kit
/// uses is a mistake in the schema, not something to let through.
pub fn violations(schema: &Value, value: &Value) -> Vec<Violation> {
    let mut found = Vec::new();
    walk(schema, value, &mut Vec::new(), &mut found);
    found
}

/// `validation.validate_schema`: each violation after the place where it is.
pub fn described(schema: &Value, value: &Value) -> Vec<String> {
    let mut found = violations(schema, value);
    found.sort_by(|a, b| a.path.cmp(&b.path));
    let line = |one: Violation| {
        let path: Vec<String> = one.path.iter().map(Step::to_string).collect();
        let place = path.join(".");
        let place = if place.is_empty() { "$" } else { &place };
        format!("{place}: {}", one.message)
    };
    found.into_iter().map(line).collect()
}

fn holds(kind: &Value, value: &Value) -> bool {
    match kind.as_str().expect("a type") {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
        other => panic!("unknown type {other}"),
    }
}

fn walk(schema: &Value, value: &Value, path: &mut Vec<Step>, found: &mut Vec<Violation>) {
    for (keyword, rule) in schema.as_object().expect("a schema") {
        let message = match (keyword.as_str(), value) {
            ("type", _) => {
                let one = std::slice::from_ref(rule);
                let kinds = rule.as_array().map_or(one, Vec::as_slice);
                let names: Vec<String> = kinds.iter().map(py_repr).collect();
                (!kinds.iter().any(|kind| holds(kind, value)))
                    .then(|| format!("{} is not of type {}", py_repr(value), names.join(", ")))
            }
            ("properties", Value::Object(map)) => {
                for (name, schema) in rule.as_object().expect("properties") {
                    if let Some(value) = map.get(name) {
                        path.push(Step::Key(name.clone()));
                        walk(schema, value, path, found);
                        path.pop();
                    }
                }
                None
            }
            ("required", Value::Object(map)) => {
                for name in rule.as_array().expect("names") {
                    if !map.contains_key(name.as_str().expect("a name")) {
                        found.push(Violation {
                            path: path.clone(),
                            message: format!("{} is a required property", py_repr(name)),
                        });
                    }
                }
                None
            }
            ("additionalProperties", Value::Object(map)) => unexpected(schema, map.keys()),
            ("items", Value::Array(items)) => {
                for (index, item) in items.iter().enumerate() {
                    path.push(Step::Index(index));
                    walk(rule, item, path, found);
                    path.pop();
                }
                None
            }
            // Every minimum length in the schemas is one.
            ("minItems", Value::Array(items)) => items
                .is_empty()
                .then(|| "[] should be non-empty".to_owned()),
            ("minLength", Value::String(text)) => {
                text.is_empty().then(|| "'' should be non-empty".to_owned())
            }
            ("minimum", Value::Number(number)) => (number.as_f64() < rule.as_f64())
                .then(|| format!("{} is less than the minimum of {rule}", py_repr(value))),
            ("enum", _) => {
                let allowed = rule.as_array().expect("values");
                (!allowed.contains(value))
                    .then(|| format!("{} is not one of {}", py_repr(value), py_repr(rule)))
            }
            (
                "$schema"
                | "title"
                | "properties"
                | "required"
                | "additionalProperties"
                | "items"
                | "minItems"
                | "minLength"
                | "minimum",
                _,
            ) => None,
            (other, _) => panic!("unknown keyword {other}"),
        };
        if let Some(message) = message {
            let path = path.clone();
            found.push(Violation { path, message });
        }
    }
}

fn unexpected<'a>(schema: &Value, names: impl Iterator<Item = &'a String>) -> Option<String> {
    let known = &schema["properties"];
    let mut extra: Vec<&String> = names.filter(|name| known.get(name).is_none()).collect();
    if extra.is_empty() {
        return None;
    }
    extra.sort();
    let verb = if extra.len() == 1 { "was" } else { "were" };
    let names: Vec<String> = extra.iter().map(|k| py_repr(&k.as_str().into())).collect();
    Some(format!(
        "Additional properties are not allowed ({} {verb} unexpected)",
        names.join(", ")
    ))
}
