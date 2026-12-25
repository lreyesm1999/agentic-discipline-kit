//! Reading JSON objects that come from outside: every mistake names its field.

use crate::error::SkillError;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

pub struct Fields<'a> {
    code: &'static str,
    label: String,
    map: &'a Map<String, Value>,
}

impl<'a> Fields<'a> {
    pub fn new(
        value: &'a Value,
        code: &'static str,
        label: impl Into<String>,
    ) -> Result<Self, SkillError> {
        let label = label.into();
        match value {
            Value::Object(map) => Ok(Self { code, label, map }),
            _ => Err(SkillError::new(
                code,
                format!("{label}: expected an object"),
            )),
        }
    }

    pub fn error(&self, field: &str, problem: &str) -> SkillError {
        let label = &self.label;
        SkillError::new(self.code, format!("{label}: {field} {problem}"))
    }

    /// Refuse fields nobody would read: a typo must not pass as a setting.
    pub fn only(&self, known: &[&str]) -> Result<(), SkillError> {
        match self.map.keys().find(|key| !known.contains(&key.as_str())) {
            Some(key) => Err(self.error(&format!("{:?}", key), "is not a known field")),
            None => Ok(()),
        }
    }

    pub fn get(&self, field: &str) -> Option<&'a Value> {
        self.map.get(field)
    }

    pub fn required(&self, field: &str) -> Result<&'a Value, SkillError> {
        self.get(field)
            .ok_or_else(|| self.error(field, "is missing"))
    }

    pub fn text(&self, field: &str) -> Result<String, SkillError> {
        match self.required(field)? {
            Value::String(text) if !text.trim().is_empty() => Ok(text.clone()),
            _ => Err(self.error(field, "must be a non-empty string")),
        }
    }

    pub fn optional_text(&self, field: &str) -> Result<Option<String>, SkillError> {
        self.get(field).map(|_| self.text(field)).transpose()
    }

    /// A list of distinct, non-empty strings.
    pub fn list(&self, field: &str) -> Result<Vec<String>, SkillError> {
        let problem = || self.error(field, "must be a list of distinct, non-empty strings");
        let items = self.required(field)?.as_array().ok_or_else(problem)?;
        let texts: Vec<String> = items
            .iter()
            .filter_map(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(String::from)
            .collect();
        let distinct: BTreeSet<&String> = texts.iter().collect();
        if texts.len() != items.len() || distinct.len() != items.len() {
            return Err(problem());
        }
        Ok(texts)
    }

    pub fn optional_list(&self, field: &str) -> Result<Vec<String>, SkillError> {
        match self.get(field) {
            Some(_) => self.list(field),
            None => Ok(Vec::new()),
        }
    }
}

/// `major.minor.patch`, digits only: the only version form SkillMesh accepts.
pub fn is_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}
