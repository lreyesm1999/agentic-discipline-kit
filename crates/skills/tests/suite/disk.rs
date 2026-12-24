//! Temporary directories described by a JSON object of path to content.

use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A new directory, removed when dropped.
pub struct Tree(PathBuf);

impl Tree {
    pub fn new(files: &Value) -> Self {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("adk-skills-{}-{number}", process::id()));
        fs::create_dir_all(&root).unwrap();
        let tree = Self(root);
        for (path, content) in files.as_object().unwrap() {
            tree.put(path, &bytes(content));
        }
        tree
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn put(&self, path: &str, content: &[u8]) {
        let full = self.0.join(path);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, content).unwrap();
    }

    /// Every file with its bytes, and every directory with none.
    pub fn snapshot(&self) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
        let mut found = BTreeMap::new();
        let mut pending = vec![self.0.clone()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path.clone());
                    found.insert(path, None);
                } else {
                    // Windows does not let anyone read a locked file, not even an empty one.
                    let content = match path.metadata().unwrap().len() {
                        0 => Vec::new(),
                        _ => fs::read(&path).unwrap(),
                    };
                    found.insert(path, Some(content));
                }
            }
        }
        found
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

/// Content as the vectors write it: text, or `{"hex": "..."}` if it is not UTF-8.
pub fn bytes(content: &Value) -> Vec<u8> {
    if let Some(text) = content.as_str() {
        return text.as_bytes().to_vec();
    }
    let hex = content["hex"].as_str().unwrap();
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

/// A plain manifest; `extra` adds or replaces fields.
pub fn manifest(id: &str, extra: Value) -> Value {
    let mut fields: Map<String, Value> = serde_json::from_value(serde_json::json!({
        "id": id, "name": id, "version": "1.0.0", "description": "Synthetic.",
        "category": "quality", "entrypoint": "SKILL.md", "dependencies": [],
        "conflicts": [], "files": ["SKILL.md", "manifest.json"],
    }))
    .unwrap();
    fields.extend(extra.as_object().unwrap().clone());
    Value::Object(fields)
}
