//! What this crate needs from the parts of the kit that live in other crates: the project's
//! quality configuration, its risk rules, its adapters and its installation.

use crate::{Plane, Record, Result};
use adk_assurance::ControlError;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;

/// `risk.RiskAssessment`, as far as a task contract uses it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Risk {
    /// `LOW`, `STANDARD`, `HIGH` or `CRITICAL`.
    pub level: String,
    /// The names of the factors that are present, in the order of `risk.PATTERNS`.
    pub signals: Vec<String>,
}

/// The connection to the other crates. A program sets it in [`Plane::host`], and gives it to
/// [`crate::commands::Shell`], which needs it before there is a plane to open.
///
/// A `StoreError::Control` is an answer that Python gives with an `AgenticError`, and its
/// message is shown to the person; any other error is a failure of the machine.
pub trait Host: Send + Sync {
    /// `validation.load_quality_config(path)`: the configuration, already validated. An
    /// invalid one is a refusal whose message is the text of Python's `ValidationError`.
    fn quality_config(&self, path: &Path) -> Result<Record>;

    /// `risk.assess_risk("", files)`, with the signals that a change is already known to
    /// raise by what it says. v2 has none of those.
    fn assess_risk(&self, files: &[String], said: &[String]) -> Result<Risk>;

    /// `adapters.is_installed(path)`: whether the kit, and not the project, put it there.
    fn is_installed(&self, path: &str) -> bool;

    /// `preflight.run(root, repair_first=repair, deep=deep)`. No plane is open on the
    /// project when a command line asks; an operation asks with its own plane open, and
    /// never inside a transaction.
    fn preflight(&self, root: &Path, repair: bool, deep: bool) -> Result<Record>;

    /// `preflight.requires(flight)`: refuses with `NOT_READY` or `DEGRADED_MODE`.
    fn requires(&self, flight: &Record) -> Result<()>;

    /// `preflight.render(flight)`.
    fn render_preflight(&self, flight: &Record) -> Result<String>;

    /// `agentic-discipline doctor --json` in this folder: whether it ended with success, and
    /// its report.
    fn installation(&self, root: &Path) -> Result<(bool, Value)>;
}

/// The host of a plane, or the refusal of an operation that cannot do without it.
pub(crate) fn of(plane: &Plane) -> Result<Arc<dyn Host>> {
    plane.host.clone().ok_or_else(|| {
        ControlError::new(
            "HOST_REQUIRED",
            "This program does not offer the operations that need the project's installation",
        )
        .into()
    })
}
