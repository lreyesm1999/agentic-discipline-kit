//! `control/preflight.py`: whether a project is able to do the work, before it starts.

use crate::error::Result;
use crate::files::{resolve, show};
use crate::report::{flag, list, text};
use crate::{readiness, repair};
use adk_assurance::ControlError;
use adk_assurance::error::require;
use serde_json::{Value, json};
use std::path::Path;

/// What an execution stands on, and the readiness checks that answer each part.
const REQUIREMENTS: [(&str, &[&str]); 8] = [
    ("installation", &["installation"]),
    ("version", &["version"]),
    ("control_plane", &["control_plane"]),
    ("adoption", &["project_adoption"]),
    ("knowledge", &["knowledge"]),
    ("git", &["git_integration"]),
    (
        "quality_configuration",
        &["quality_gates", "disciplines", "agent_adapter"],
    ),
    ("task_orchestration", &["task_orchestration"]),
];

/// What a project without a control plane cannot do.
const ORCHESTRATION: [&str; 5] = [
    "task contracts and their readiness",
    "leases, so two agents cannot claim the same work",
    "checkpoints and resumable state",
    "recorded evidence and proof obligations",
    "the completion invariant",
];

/// What needs git whatever else is true.
const NEEDS_GIT: [&str; 3] = [
    "workspace isolation",
    "change integrity checks",
    "rollback to a checkpoint",
];

/// The statuses of a check, from the worst to the best.
const SEVERITY: [&str; 5] = ["FAIL", "MISSING", "STALE", "OFF", "PASS"];

fn requirements(report: &Value) -> Vec<Value> {
    let answered_by = |cause: &Value| {
        let cause = cause.as_str()?;
        let found = REQUIREMENTS
            .iter()
            .find(|(_, checks)| checks.contains(&cause));
        found.map(|(name, _)| *name)
    };
    let requirement = |(name, sources): &(&str, &[&str])| {
        let checks = list(report, "checks");
        let severity = |check: &&Value| {
            let status = text(check, "status");
            SEVERITY.iter().position(|known| *known == status)
        };
        let named = |source: &&str| checks.iter().find(|check| text(check, "name") == *source);
        // `min_by_key` keeps the first of the worst, as Python does.
        let worst = sources.iter().filter_map(named).min_by_key(severity)?;
        Some(json!({
            "requirement": name,
            "status": worst["status"],
            "detail": worst["detail"],
            "repair": worst["repair"],
            "advisory": worst["advisory"],
            "caused_by": answered_by(&worst["caused_by"]),
        }))
    };
    REQUIREMENTS.iter().filter_map(requirement).collect()
}

fn git_requirement(requirements: &[Value]) -> &Value {
    let found = requirements
        .iter()
        .find(|item| text(item, "requirement") == "git");
    found.unwrap_or(&Value::Null)
}

/// `run`: checks, repairs what is safe, and says in which mode the work may proceed.
pub fn run(root: &Path, repair_first: bool, deep: bool) -> Result<Value> {
    let root = resolve(root)?;
    let none = || Value::Array(Vec::new());
    let (report, repaired, failed) = if repair_first {
        let mut attempt = repair::apply(&root, false, deep)?;
        let [report, repaired, failed] =
            ["readiness", "repaired", "failed"].map(|key| attempt[key].take());
        (report, repaired, failed)
    } else {
        (readiness::inspect(&root, deep, None)?, none(), none())
    };
    let requirements = requirements(&report);
    let mut unavailable: Vec<&str> = Vec::new();
    let (mode, reason) = match text(&report, "execution_readiness") {
        "READY" => (
            "FULL",
            "every requirement is met; the full workflow is available",
        ),
        "DEGRADED" => {
            unavailable.extend(ORCHESTRATION);
            ("DEGRADED", text(&report, "reason"))
        }
        // What a repair could not close is no longer a gap: the workflow is not there.
        _ => ("BLOCKED", text(&report, "reason")),
    };
    if mode != "BLOCKED" && text(git_requirement(&requirements), "status") != "PASS" {
        unavailable.extend(NEEDS_GIT);
    }
    Ok(json!({
        "root": show(&root),
        "mode": mode,
        "reason": reason,
        "requirements": requirements,
        "repaired": repaired,
        "failed": failed,
        "unavailable": unavailable,
        "safe_to_proceed": mode != "BLOCKED",
        "readiness": report,
        "status": if mode == "FULL" { "PASS" } else { "FAIL" },
    }))
}

/// `requires`: refuses work that the mode cannot support.
pub fn requires(
    result: &Value,
    orchestration: bool,
    git: bool,
) -> std::result::Result<(), ControlError> {
    let (mode, reason) = (text(result, "mode"), text(result, "reason"));
    let blocked = format!("Execution is blocked: {reason}");
    require(mode != "BLOCKED", "NOT_READY", &blocked)?;
    if orchestration {
        let degraded = format!("This needs the full workflow, which is unavailable: {reason}");
        require(mode == "FULL", "DEGRADED_MODE", &degraded)?;
    }
    if git {
        let state = git_requirement(list(result, "requirements"));
        let missing = format!("This needs a git working tree: {}", text(state, "detail"));
        require(text(state, "status") == "PASS", "NOT_READY", &missing)?;
    }
    Ok(())
}

/// `render`: the report that a person reads.
pub fn render(result: &Value) -> String {
    let requirements = list(result, "requirements");
    let names = requirements.iter().map(|item| text(item, "requirement"));
    let width = names.map(str::len).max().unwrap_or_default();
    let mut out = format!("Execution mode: {}\n\n", text(result, "mode"));
    for item in requirements {
        let (name, status) = (text(item, "requirement"), text(item, "status"));
        out += &format!("  {name:<width$}  {status}\n");
    }
    out += &format!("\nReason: {}\n", text(result, "reason"));
    for (key, title, mark) in [
        ("repaired", "Repaired automatically:", '-'),
        ("failed", "Could not repair:", '!'),
    ] {
        let entries = list(result, key);
        if !entries.is_empty() {
            out += &format!("\n{title}\n");
        }
        for entry in entries {
            let (action, outcome) = (text(entry, "action"), text(entry, "outcome"));
            out += &format!("  {mark} {action}: {outcome}\n");
        }
    }
    let unavailable = crate::report::texts(result, "unavailable");
    if !unavailable.is_empty() {
        out += "\nUnavailable:\n";
        for item in unavailable {
            out += &format!("  - {item}\n");
        }
    }
    // A requirement that is only unmet because of another one was explained by that one.
    let explained = |cause: &Value| {
        let cause = cause.as_str();
        requirements
            .iter()
            .any(|item| Some(text(item, "requirement")) == cause && text(item, "status") != "PASS")
    };
    let mut outstanding = requirements
        .iter()
        .filter(|item| {
            !matches!(text(item, "status"), "PASS" | "OFF")
                && !flag(item, "advisory")
                && !explained(&item["caused_by"])
        })
        .peekable();
    if outstanding.peek().is_some() {
        out += "\nOutstanding:\n";
    }
    for item in outstanding {
        let (name, status) = (text(item, "requirement"), text(item, "status"));
        out += &format!("  - {name} ({status}): {}\n", text(item, "detail"));
        if let Some(repair) = item["repair"].as_str() {
            out += &format!("    Repair: {repair}\n");
        }
    }
    out + if flag(result, "safe_to_proceed") {
        "\nProceeding is safe for the work this mode supports.\n"
    } else {
        "\nDo not proceed: the workflow this project claims is not available.\n"
    }
}
