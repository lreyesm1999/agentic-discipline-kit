//! The part of JSON Schema (draft 2020-12) that the schemas of the kit use, with the messages
//! of the Python library `jsonschema`. `keywords_are_known` keeps the two in step.

use crate::json::Json;
use crate::text::str_repr;
use regex::Regex;
use std::cmp::Ordering;

/// One step from a document to a part of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Index(usize),
    Key(String),
}

/// A violation, and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub path: Vec<Step>,
    pub message: String,
}

impl Violation {
    /// `gates.0.name: ...`, and `$` for the whole document.
    pub fn text(&self) -> String {
        let steps: Vec<String> = self
            .path
            .iter()
            .map(|step| match step {
                Step::Index(index) => index.to_string(),
                Step::Key(key) => key.clone(),
            })
            .collect();
        let place = steps.join(".");
        let place = if place.is_empty() { "$" } else { &place };
        format!("{place}: {}", self.message)
    }
}

/// Every violation, ordered by place and then as the schema states its rules.
pub fn violations(schema: &Json, instance: &Json) -> Vec<Violation> {
    let mut found = Vec::new();
    visit(schema, instance, &mut Vec::new(), &mut found);
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// Keywords that say nothing about a document.
const NOTES: [&str; 4] = ["$schema", "title", "description", "default"];

fn is_type(instance: &Json, name: &str) -> bool {
    match name {
        "null" => *instance == Json::Null,
        "boolean" => matches!(instance, Json::Bool(_)),
        "integer" => match instance {
            Json::Int(_) => true,
            Json::Float(number) => number.is_finite() && number.fract() == 0.0,
            _ => false,
        },
        "number" => matches!(instance, Json::Int(_) | Json::Float(_)),
        "string" => matches!(instance, Json::Str(_)),
        "array" => matches!(instance, Json::Array(_)),
        _ => matches!(instance, Json::Object(_)),
    }
}

/// `jsonschema._utils.equal`: `1` equals `1.0` and does not equal `true`.
fn equal(one: &Json, other: &Json) -> bool {
    match (one, other) {
        (Json::Int(_) | Json::Float(_), Json::Int(_) | Json::Float(_)) => {
            one.number_cmp(other) == Some(Ordering::Equal)
        }
        (Json::Array(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| equal(a, b))
        }
        (Json::Object(a), Json::Object(b)) => {
            let same =
                |(key, value): &(String, Json)| other.get(key).is_some_and(|v| equal(value, v));
            a.len() == b.len() && a.iter().all(same)
        }
        _ => one == other,
    }
}

/// A pattern of the schemas in a text. `$` is the end of the text: Python's also accepted a
/// line break there.
fn found_in(pattern: &str, text: &str) -> bool {
    Regex::new(pattern).is_ok_and(|regex| regex.is_match(text))
}

fn count(value: &Json) -> usize {
    value.as_f64().unwrap_or_default() as usize
}

fn visit(schema: &Json, instance: &Json, path: &mut Vec<Step>, found: &mut Vec<Violation>) {
    for (keyword, rule) in schema.as_object().unwrap_or_default() {
        let mut messages = Vec::new();
        let short = |size: usize, least: usize, otherwise: &str| {
            (size < least).then(|| {
                let problem = if least == 1 {
                    "should be non-empty"
                } else {
                    otherwise
                };
                format!("{} {problem}", instance.repr())
            })
        };
        match (keyword.as_str(), instance) {
            ("type", _) => {
                let one = std::slice::from_ref(rule);
                let types = rule.as_array().unwrap_or(one);
                if !types.iter().any(|name| is_type(instance, &name.text())) {
                    let names: Vec<String> = types.iter().map(Json::repr).collect();
                    let names = names.join(", ");
                    messages.push(format!("{} is not of type {names}", instance.repr()));
                }
            }
            ("enum", _) => {
                let choices = rule.as_array().unwrap_or_default();
                if !choices.iter().any(|choice| equal(choice, instance)) {
                    let message = format!("{} is not one of {}", instance.repr(), rule.repr());
                    messages.push(message);
                }
            }
            ("const", _) => {
                if !equal(instance, rule) {
                    messages.push(format!("{} was expected", rule.repr()));
                }
            }
            ("oneOf", _) => messages.extend(one_of(rule, instance)),
            ("required", Json::Object(_)) => {
                for name in rule.as_array().unwrap_or_default() {
                    if instance.get(&name.text()).is_none() {
                        messages.push(format!("{} is a required property", name.repr()));
                    }
                }
            }
            ("properties", Json::Object(_)) => {
                for (name, rule) in rule.as_object().unwrap_or_default() {
                    if let Some(value) = instance.get(name) {
                        path.push(Step::Key(name.clone()));
                        visit(rule, value, path, found);
                        path.pop();
                    }
                }
            }
            ("additionalProperties", Json::Object(entries)) => {
                let known = schema.get("properties");
                let mut extras: Vec<&(String, Json)> = entries
                    .iter()
                    .filter(|(name, _)| known.is_none_or(|known| known.get(name).is_none()))
                    .collect();
                if *rule != Json::Bool(false) {
                    for (name, value) in extras {
                        path.push(Step::Key(name.clone()));
                        visit(rule, value, path, found);
                        path.pop();
                    }
                } else if !extras.is_empty() {
                    extras.sort_by(|a, b| a.0.cmp(&b.0));
                    let names: Vec<String> =
                        extras.iter().map(|(name, _)| str_repr(name)).collect();
                    let verb = if names.len() == 1 { "was" } else { "were" };
                    messages.push(format!(
                        "Additional properties are not allowed ({} {verb} unexpected)",
                        names.join(", ")
                    ));
                }
            }
            ("items", Json::Array(items)) => {
                for (index, item) in items.iter().enumerate() {
                    path.push(Step::Index(index));
                    visit(rule, item, path, found);
                    path.pop();
                }
            }
            ("minLength", Json::Str(text)) => {
                messages.extend(short(text.chars().count(), count(rule), "is too short"));
            }
            ("minItems", Json::Array(items)) => {
                messages.extend(short(items.len(), count(rule), "is too short"));
            }
            ("minProperties", Json::Object(entries)) => {
                let otherwise = "does not have enough properties";
                messages.extend(short(entries.len(), count(rule), otherwise));
            }
            ("uniqueItems", Json::Array(items)) => {
                let repeated =
                    |(at, item): (usize, &Json)| items[..at].iter().any(|i| equal(i, item));
                if rule.truthy() && items.iter().enumerate().any(repeated) {
                    messages.push(format!("{} has non-unique elements", instance.repr()));
                }
            }
            ("pattern", Json::Str(text)) => {
                if !found_in(&rule.text(), text) {
                    let message = format!("{} does not match {}", instance.repr(), rule.repr());
                    messages.push(message);
                }
            }
            ("minimum" | "maximum" | "exclusiveMinimum", Json::Int(_) | Json::Float(_)) => {
                let order = instance.number_cmp(rule);
                let problem = match (keyword.as_str(), order) {
                    ("minimum", Some(Ordering::Less)) => "less than the minimum of",
                    ("maximum", Some(Ordering::Greater)) => "greater than the maximum of",
                    ("exclusiveMinimum", Some(Ordering::Less | Ordering::Equal)) => {
                        "less than or equal to the minimum of"
                    }
                    _ => continue,
                };
                messages.push(format!("{} is {problem} {}", instance.repr(), rule.repr()));
            }
            // Rules about another type, and notes.
            _ => {}
        }
        found.extend(messages.into_iter().map(|message| Violation {
            path: path.clone(),
            message,
        }));
    }
}

fn one_of(rule: &Json, instance: &Json) -> Option<String> {
    let choices = rule.as_array().unwrap_or_default();
    let fits = |choice: &&Json| violations(choice, instance).is_empty();
    let mut valid = choices.iter().filter(fits);
    let Some(first) = valid.next() else {
        let shown = instance.repr();
        return Some(format!(
            "{shown} is not valid under any of the given schemas"
        ));
    };
    let mut more: Vec<String> = valid.map(Json::repr).collect();
    if more.is_empty() {
        return None;
    }
    more.push(first.repr());
    let more = more.join(", ");
    Some(format!("{} is valid under each of {more}", instance.repr()))
}

/// The keywords of a schema that this module does not implement.
pub fn unknown_keywords(schema: &Json) -> Vec<String> {
    let mut unknown = Vec::new();
    for (keyword, rule) in schema.as_object().unwrap_or_default() {
        match keyword.as_str() {
            "properties" => {
                for (_, rule) in rule.as_object().unwrap_or_default() {
                    unknown.extend(unknown_keywords(rule));
                }
            }
            "items" | "additionalProperties" => unknown.extend(unknown_keywords(rule)),
            "oneOf" => {
                for rule in rule.as_array().unwrap_or_default() {
                    unknown.extend(unknown_keywords(rule));
                }
            }
            "type" | "enum" | "const" | "required" | "minLength" | "minItems" | "minProperties"
            | "uniqueItems" | "pattern" | "minimum" | "maximum" | "exclusiveMinimum" => {}
            note if NOTES.contains(&note) => {}
            other => unknown.push(other.to_owned()),
        }
    }
    unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::loads;
    use crate::payload;

    #[test]
    fn keywords_are_known() {
        let mut seen = 0;
        for name in payload::names("schemas/") {
            let schema = loads(payload::text(name)).unwrap();
            assert_eq!(unknown_keywords(&schema), Vec::<String>::new(), "{name}");
            seen += 1;
        }
        assert!(seen > 5);
        let foreign = loads(r#"{"items": {"$ref": "x"}, "oneOf": [{"format": "x"}]}"#).unwrap();
        assert_eq!(unknown_keywords(&foreign), ["$ref", "format"]);
    }

    #[test]
    fn a_pattern_ends_where_the_text_does() {
        let schema = loads(r#"{"pattern": "^AC-[0-9]+$"}"#).unwrap();
        let refused = |text: &str| violations(&schema, &loads(text).unwrap()).len();
        assert_eq!(refused(r#""AC-1""#), 0);
        assert_eq!(refused(r#""AC-1\n""#), 1);
        assert_eq!(refused(r#""AC-""#), 1);
    }

    #[test]
    fn a_document_that_fits_two_choices_names_both() {
        let schema = loads(r#"{"oneOf": [{"type": "number"}, {"type": "integer"}]}"#).unwrap();
        let found = violations(&schema, &loads("1").unwrap());
        assert_eq!(
            found[0].text(),
            "$: 1 is valid under each of {'type': 'integer'}, {'type': 'number'}"
        );
    }
}
