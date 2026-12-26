//! What this crate asks of the control plane: whether it can be opened, adopting a project
//! (`plane.adopt`) and bringing its index up to date. Every call goes through the public
//! functions of `adk-assurance-plane`.

use crate::error::Result;
use crate::files::resolve;
use adk_assurance::json::object;
use adk_assurance_plane::record::list;
use adk_assurance_plane::{Plane, Record, discovery};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Where the control state of a project is, as the messages name it.
pub const CONTROL_DIRECTORY: &str = ".agentic/control";

pub fn directory(root: &Path) -> PathBuf {
    root.join(".agentic").join("control")
}

pub fn database(root: &Path) -> PathBuf {
    directory(root).join("state.db")
}

/// `adopt(root)`. A project that is already adopted only gets its state checked.
pub fn adopt(root: &Path) -> Result<()> {
    adk_assurance_plane::adopt::adopt(root, false)?;
    Ok(())
}

/// `Plane(root).reconcile()`: how many paths had changed.
pub fn reconcile(root: &Path) -> Result<usize> {
    let mut plane = Plane::open(root)?;
    let answer = discovery::reconcile(&plane.env, &mut plane.store)?;
    Ok(list(&answer, "changed_paths")?.len())
}

/// One event in the audit chain.
pub fn event(root: &Path, action: &str, data: &Record) -> Result<()> {
    let mut plane = Plane::open(root)?;
    let store = &mut plane.store;
    Ok(store.transaction(|store| store.event("local-owner", action, data))?)
}

/// `Path(text).resolve()` of a path that the state recorded.
pub fn recorded(text: &str) -> Result<PathBuf> {
    resolve(Path::new(text))
}

/// `{"status": ..., "detail": ..., "repair": ...}`.
pub fn outcome(status: &str, detail: impl Into<String>, repair: Option<&str>) -> Value {
    object([
        ("status", status.into()),
        ("detail", detail.into().into()),
        ("repair", repair.into()),
    ])
}
