//! The record of one operation: enough to undo it, half done or complete.
//!
//! The state directory holds at most two of them. `pending` is an operation that has begun
//! and not finished; `previous` is the last finished one, kept for one step back. Each is a
//! directory with `journal.json`, a copy of every file the operation replaced or removed,
//! and, once all changes are made, the marker `applied`.

use crate::disk::read_optional;
use crate::error::SkillError;
use crate::fields::Fields;
use crate::hash::{is_hash, raw_hash};
use crate::lock::LOCK_PATH;
use crate::paths::{check_collisions, destination_path};
use crate::write::Content;
use serde_json::{Value, json};
use std::path::Path;

pub(crate) const STATE: &str = ".agentic/skills-state";
pub(crate) const PENDING: &str = ".agentic/skills-state/pending";
pub(crate) const PREVIOUS: &str = ".agentic/skills-state/previous";
/// Leftovers that nothing refers to any more.
pub(crate) const DISCARDED: &str = ".agentic/skills-state/discarded";

const CODE: &str = "INVALID_JOURNAL";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Journal {
    /// In the order they are carried out; the lockfile, if it changes, is last.
    pub steps: Vec<Step>,
    /// Directories the operation creates, outermost first.
    pub create: Vec<String>,
    /// Directories it removes if they are left empty, innermost first.
    pub remove: Vec<String>,
    /// Content hash of the lockfile when the operation is complete.
    pub lock: Option<String>,
}

/// One file: what was there and what will be. `None` is no file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    pub path: String,
    pub old: Option<Old>,
    pub new: Option<New>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Old {
    pub raw_hash: String,
    pub mode: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct New {
    pub raw_hash: String,
    pub content_hash: String,
}

/// The temporary file of a step, next to its target so that a rename can replace it.
pub(crate) fn temporary(path: &str, index: usize) -> String {
    let directory = path.rfind('/').map_or("", |end| &path[..=end]);
    format!("{directory}.adk-skills-{index}.tmp")
}

pub(crate) fn journal_path(directory: &str) -> String {
    format!("{directory}/journal.json")
}

pub(crate) fn marker_path(directory: &str) -> String {
    format!("{directory}/applied")
}

pub(crate) fn copy_path(directory: &str, index: usize) -> String {
    format!("{directory}/old-{index}")
}

/// Refuse to work on a project in which an operation has begun and not finished.
pub(crate) fn refuse_interrupted(project: &Path) -> Result<(), SkillError> {
    match read_optional(project, &journal_path(PENDING))? {
        None => Ok(()),
        Some(_) => Err(SkillError::new(
            "RECOVERY_NEEDED",
            "An operation on the skills is running or was interrupted; recover first",
        )),
    }
}

impl Journal {
    pub fn load(project: &Path, directory: &str) -> Result<Option<Self>, SkillError> {
        let bytes = read_optional(project, &journal_path(directory))?;
        bytes.map(|bytes| Self::parse(&bytes)).transpose()
    }

    /// The copy kept of the file that step `index` replaced or removed.
    pub fn copy(
        &self,
        project: &Path,
        directory: &str,
        index: usize,
    ) -> Result<Option<Content>, SkillError> {
        let Some(old) = &self.steps[index].old else {
            return Ok(None);
        };
        let bytes = read_optional(project, &copy_path(directory, index))?
            .filter(|bytes| raw_hash(bytes) == old.raw_hash)
            .ok_or_else(|| {
                let path = &self.steps[index].path;
                SkillError::new(
                    "DAMAGED_COPY",
                    format!("The kept copy of {path} is damaged"),
                )
            })?;
        Ok(Some(Content {
            bytes,
            mode: old.mode,
        }))
    }

    /// The paths are checked as if they came from outside: this is a file in the project.
    pub fn parse(bytes: &[u8]) -> Result<Self, SkillError> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|error| SkillError::new(CODE, format!("Journal: {error}")))?;
        let fields = Fields::new(&value, CODE, "Journal")?;
        fields.only(&["version", "steps", "create", "remove", "lock"])?;
        if fields.required("version")? != &json!(1) {
            return Err(fields.error("version", "must be 1"));
        }
        let steps = fields
            .required("steps")?
            .as_array()
            .ok_or_else(|| fields.error("steps", "must be a list"))?
            .iter()
            .map(Step::parse)
            .collect::<Result<Vec<_>, _>>()?;
        check_collisions(steps.iter().map(|step| step.path.as_str()))?;
        let directories = |field: &str| {
            let list = fields.list(field)?;
            list.iter()
                .map(|path| target_path(path))
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(Self {
            steps,
            create: directories("create")?,
            remove: directories("remove")?,
            lock: fields
                .get("lock")
                .map(|_| hash(&fields, "lock"))
                .transpose()?,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let steps: Vec<Value> = self
            .steps
            .iter()
            .map(|step| {
                let mut value = json!({"path": step.path});
                if let Some(old) = &step.old {
                    value["old"] = json!({"raw_hash": old.raw_hash});
                    if let Some(mode) = old.mode {
                        value["old"]["mode"] = json!(mode);
                    }
                }
                if let Some(new) = &step.new {
                    value["new"] =
                        json!({"raw_hash": new.raw_hash, "content_hash": new.content_hash});
                }
                value
            })
            .collect();
        let mut value = json!({
            "version": 1, "steps": steps, "create": self.create, "remove": self.remove,
        });
        if let Some(lock) = &self.lock {
            value["lock"] = json!(lock);
        }
        format!("{value:#}\n").into_bytes()
    }
}

impl Step {
    fn parse(value: &Value) -> Result<Self, SkillError> {
        let fields = Fields::new(value, CODE, "Step")?;
        fields.only(&["path", "old", "new"])?;
        let old = fields.get("old").map(|value| {
            let old = Fields::new(value, CODE, "old")?;
            old.only(&["raw_hash", "mode"])?;
            let mode = old.get("mode").map(|mode| {
                let mode = mode.as_u64().and_then(|mode| u32::try_from(mode).ok());
                mode.filter(|mode| *mode <= 0o7777)
                    .ok_or_else(|| old.error("mode", "must be permission bits"))
            });
            Ok::<_, SkillError>(Old {
                raw_hash: hash(&old, "raw_hash")?,
                mode: mode.transpose()?,
            })
        });
        let new = fields.get("new").map(|value| {
            let new = Fields::new(value, CODE, "new")?;
            new.only(&["raw_hash", "content_hash"])?;
            Ok::<_, SkillError>(New {
                raw_hash: hash(&new, "raw_hash")?,
                content_hash: hash(&new, "content_hash")?,
            })
        });
        let step = Self {
            path: target_path(&fields.text("path")?)?,
            old: old.transpose()?,
            new: new.transpose()?,
        };
        if step.old.is_none() && step.new.is_none() {
            return Err(fields.error("old", "or new must be present"));
        }
        Ok(step)
    }
}

fn hash(fields: &Fields, field: &str) -> Result<String, SkillError> {
    let hash = fields.text(field)?;
    if !is_hash(&hash) {
        return Err(fields.error(field, "must be a sha256 hash"));
    }
    Ok(hash)
}

fn target_path(path: &str) -> Result<String, SkillError> {
    if path == LOCK_PATH {
        return Ok(path.into());
    }
    destination_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        let hash = raw_hash(b"");
        json!({
            "version": 1,
            "steps": [
                {"path": "a/b", "old": {"raw_hash": hash, "mode": 420}},
                {"path": LOCK_PATH, "new": {"raw_hash": hash, "content_hash": hash}},
            ],
            "create": ["c"], "remove": ["a"], "lock": hash,
        })
    }

    fn parse(value: &Value) -> Result<Journal, SkillError> {
        Journal::parse(value.to_string().as_bytes())
    }

    #[test]
    fn a_journal_survives_a_round_trip() {
        let journal = parse(&sample()).unwrap();
        assert_eq!(journal.steps[0].old.as_ref().unwrap().mode, Some(0o644));
        assert_eq!(Journal::parse(&journal.to_bytes()).unwrap(), journal);
    }

    #[test]
    fn a_planted_journal_cannot_reach_outside() {
        for (pointer, value, code) in [
            ("/steps/0/path", json!("../a"), "UNSAFE_PATH"),
            ("/steps/0/path", json!(".git/config"), "PROTECTED_PATH"),
            ("/steps/0/path", json!(".agentic/other"), "PROTECTED_PATH"),
            ("/steps/0", json!({"path": "a"}), CODE),
            ("/steps/0/old/mode", json!(65535), CODE),
            ("/steps/0/old/raw_hash", json!("x"), CODE),
            ("/steps/1/path", json!("A/b"), "PATH_COLLISION"),
            ("/create/0", json!("/a"), "UNSAFE_PATH"),
            ("/remove/0", json!(".."), "UNSAFE_PATH"),
            ("/lock", json!("x"), CODE),
            ("/version", json!(2), CODE),
            ("/steps", json!({}), CODE),
        ] {
            let mut journal = sample();
            *journal.pointer_mut(pointer).unwrap() = value.clone();
            assert_eq!(parse(&journal).unwrap_err().code, code, "{pointer} {value}");
        }
        assert_eq!(Journal::parse(b"{").unwrap_err().code, CODE);
    }

    #[test]
    fn temporary_files_sit_next_to_their_target() {
        assert_eq!(temporary("a/b/c.md", 3), "a/b/.adk-skills-3.tmp");
        assert_eq!(temporary("c.md", 0), ".adk-skills-0.tmp");
    }
}
