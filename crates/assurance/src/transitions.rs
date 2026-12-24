//! Task lifecycle (`contracts.TRANSITIONS`, `Plane.transition`, `Plane.ready`).

use crate::error::{ControlError, require};
use crate::json::py_blank;

/// The v2 task states, in the order the v2 table lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TaskState {
    Planned,
    Ready,
    Claimed,
    Running,
    Blocked,
    Verifying,
    Failed,
    Completed,
    NeedsRevalidation,
    Cancelled,
    Superseded,
}

use TaskState::*;

impl TaskState {
    pub const ALL: [TaskState; 11] = [
        Planned,
        Ready,
        Claimed,
        Running,
        Blocked,
        Verifying,
        Failed,
        Completed,
        NeedsRevalidation,
        Cancelled,
        Superseded,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Planned => "PLANNED",
            Ready => "READY",
            Claimed => "CLAIMED",
            Running => "RUNNING",
            Blocked => "BLOCKED",
            Verifying => "VERIFYING",
            Failed => "FAILED",
            Completed => "COMPLETED",
            NeedsRevalidation => "NEEDS_REVALIDATION",
            Cancelled => "CANCELLED",
            Superseded => "SUPERSEDED",
        }
    }

    pub fn parse(name: &str) -> Option<TaskState> {
        Self::ALL.into_iter().find(|state| state.as_str() == name)
    }

    /// `TRANSITIONS[state]`, in table order.
    pub fn successors(self) -> &'static [TaskState] {
        match self {
            Planned => &[Ready, Blocked, Cancelled, Superseded],
            Ready => &[Claimed, Blocked, Cancelled, Superseded],
            Claimed => &[Running, Ready, Blocked, Cancelled, Superseded],
            Running => &[Verifying, Ready, Blocked, Failed, Cancelled, Superseded],
            Blocked => &[Ready, Cancelled, Superseded],
            Verifying => &[Completed, Failed, Ready, Blocked, Cancelled, Superseded],
            Failed => &[Ready, Cancelled, Superseded],
            Completed => &[NeedsRevalidation, Superseded],
            NeedsRevalidation => &[Ready, Blocked, Cancelled, Superseded],
            Cancelled | Superseded => &[],
        }
    }

    pub fn allows(self, next: TaskState) -> bool {
        self.successors().contains(&next)
    }

    pub fn is_terminal(self) -> bool {
        self.successors().is_empty()
    }
}

/// States `Plane.ready` re-admits from. This is deliberately not the table: v2 accepts
/// READY -> READY, which `TRANSITIONS` does not list (ADK3-003 finding 3).
pub const READY_SOURCES: [TaskState; 5] = [Planned, Blocked, Failed, NeedsRevalidation, Ready];

/// The owner's disposition, `Plane.transition(task, state, reason)`.
///
/// `to` is the raw requested name, because v2 refuses an unknown name with the same
/// code as a disallowed one. `active_run` is the truthiness of the task's `active_run`.
pub fn dispose(
    from: TaskState,
    to: &str,
    reason: &str,
    active_run: bool,
) -> Result<TaskState, ControlError> {
    require(
        matches!(to, "CANCELLED" | "SUPERSEDED") && !py_blank(reason),
        "INVALID_TRANSITION",
        "Cancellation or supersession needs a reason",
    )?;
    let next = TaskState::parse(to).unwrap_or(Cancelled);
    require(
        from.allows(next) && !active_run,
        "INVALID_TRANSITION",
        "Task cannot transition while a verifier is active or after terminal disposition",
    )?;
    Ok(next)
}

/// `Plane.ready`: re-admission, refused while readiness is BLOCKED.
pub fn ready(from: TaskState, readiness_blocked: bool) -> Result<TaskState, ControlError> {
    require(
        READY_SOURCES.contains(&from),
        "INVALID_TRANSITION",
        "Task cannot become ready",
    )?;
    require(!readiness_blocked, "NOT_READY", "Readiness blockers remain")?;
    Ok(Ready)
}

/// The 23-stage workflow chain that `AGENTS.md` documents. v2 does not enforce it in
/// code (ADK3-003 finding 2); it is kept here as data so a later slice can.
pub const DOCUMENTED_WORKFLOW: [&str; 23] = [
    "IDEA",
    "INTAKE_CAPTURED",
    "SPECIFIED",
    "ACCEPTANCE_DEFINED",
    "ACCEPTANCE_COMPILED",
    "PLANNED",
    "RISK_CLASSIFIED",
    "RED",
    "IMPLEMENTING",
    "GREEN",
    "PROPERTY_VERIFIED",
    "REFACTORED",
    "CRAP_VERIFIED",
    "QUALITY_VERIFIED",
    "MUTATION_VERIFIED",
    "ARCHITECTURE_VERIFIED",
    "SECURITY_VERIFIED",
    "INTEGRITY_VERIFIED",
    "INDEPENDENTLY_REVIEWED",
    "QA_VERIFIED",
    "EVIDENCE_FINALIZED",
    "RELEASE_READY",
    "RETROSPECTIVE_RECORDED",
];
