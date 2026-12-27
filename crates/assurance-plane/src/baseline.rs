//! What a file was when its task was claimed. The task only has its hash, so the content is
//! taken from git, and only when it is the one that was measured.

use crate::measure::git_bytes;
use crate::plane::{Env, workspace_root};
use adk_assurance::json::sha256_hex;
use adk_assurance_store::{Record, Result, Store};
use serde_json::Value;
use std::path::PathBuf;

/// How many commits of a file are looked at when the last one has another content: the work
/// may have been committed since.
const COMMITS: &str = "--max-count=20";

pub struct Baseline {
    root: PathBuf,
    measured: Option<Record>,
}

/// The first content of a file.
#[derive(Debug, PartialEq, Eq)]
pub enum Original {
    /// The file did not exist.
    Absent,
    Content(Vec<u8>),
    /// Git does not have what was there.
    Unknown,
}

impl Baseline {
    pub fn of(env: &Env, store: &Store, task: &Record) -> Result<Baseline> {
        Ok(Baseline {
            root: workspace_root(env, store, task)?,
            measured: task
                .get("initial_files")
                .and_then(Value::as_object)
                .cloned(),
        })
    }

    pub fn original(&self, path: &str) -> Result<Original> {
        let Some(measured) = &self.measured else {
            return Ok(Original::Unknown);
        };
        let Some(hash) = measured.get(path).and_then(Value::as_str) else {
            return Ok(Original::Absent);
        };
        if let Some(content) = self.at("HEAD", path, hash)? {
            return Ok(Original::Content(content));
        }
        let log = ["rev-list", COMMITS, "HEAD", "--", path];
        let commits = git_bytes(&self.root, &log)?.unwrap_or_default();
        for commit in String::from_utf8_lossy(&commits).split_whitespace() {
            if let Some(content) = self.at(commit, path, hash)? {
                return Ok(Original::Content(content));
            }
        }
        Ok(Original::Unknown)
    }

    /// With the filters of the checkout, so that the ends of the lines are those of the
    /// working tree.
    fn at(&self, commit: &str, path: &str, hash: &str) -> Result<Option<Vec<u8>>> {
        let object = format!("{commit}:./{path}");
        let content = git_bytes(&self.root, &["cat-file", "--filters", &object])?;
        Ok(content.filter(|content| sha256_hex(content) == hash))
    }
}
