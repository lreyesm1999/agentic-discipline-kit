//! `repair.py`: puts right what needs no decision, and records what was done.

use crate::adapters::{detect_adapters, sync_adapters};
use crate::bootstrap::{Options, initialize_project};
use crate::control;
use crate::error::{Error, Result};
use crate::files::{resolve, show};
use crate::readiness::{self, finding, inspect};
use crate::report::{flag, list, text, texts, usable};
use adk_assurance_plane::record::record;
use serde_json::{Value, json};
use std::path::Path;

/// `Repair`: one safe action, and what it writes.
#[derive(Debug, PartialEq, Eq)]
pub struct Repair {
    action: &'static str,
    writes: &'static [&'static str],
    run: Action,
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    Reinstall,
    Synchronize,
    Adopt,
    Reconcile,
}

static REINSTALL: Repair = Repair {
    action: "reinstall the payload",
    writes: &[".agentic/"],
    run: Action::Reinstall,
};
static SYNCHRONIZE: Repair = Repair {
    action: "recompile the agent surfaces",
    writes: &["AGENTS.md", ".agentic/skills/"],
    run: Action::Synchronize,
};
#[cfg(not(windows))]
static ADOPT: Repair = Repair {
    action: "initialise the control plane",
    writes: &[".agentic/control"],
    run: Action::Adopt,
};
#[cfg(windows)]
static ADOPT: Repair = Repair {
    action: "initialise the control plane",
    writes: &[".agentic\\control"],
    run: Action::Adopt,
};
#[cfg(not(windows))]
static RECONCILE: Repair = Repair {
    action: "reindex the project",
    writes: &[".agentic/control/state.db"],
    run: Action::Reconcile,
};
#[cfg(windows)]
static RECONCILE: Repair = Repair {
    action: "reindex the project",
    writes: &[".agentic\\control\\state.db"],
    run: Action::Reconcile,
};

/// The checks that have a repair, each after the ones it depends on.
static ORDER: [(&str, &Repair); 6] = [
    ("installation", &REINSTALL),
    ("disciplines", &REINSTALL),
    ("quality_gates", &REINSTALL),
    ("agent_adapter", &SYNCHRONIZE),
    ("control_plane", &ADOPT),
    ("knowledge", &RECONCILE),
];

impl Repair {
    fn report(&self, outcome: &str, check: &str) -> Value {
        json!({
            "action": self.action,
            "writes": self.writes,
            "outcome": outcome,
            "check": check,
        })
    }

    fn run(&self, root: &Path) -> Result<String> {
        let changed = |result: &Value| {
            let actions = texts(result, "actions");
            let written = actions.iter().filter(|action| !action.starts_with("SKIP"));
            written.count()
        };
        Ok(match self.run {
            Action::Reinstall => {
                let options = Options {
                    adopt: Some(false),
                    ..Options::default()
                };
                let written = changed(&initialize_project(root, &options)?);
                format!("reinstalled the missing payload files ({written} written)")
            }
            Action::Synchronize => {
                let result = sync_adapters(root, Some(&detect_adapters(root)?), false)?;
                let rewritten = changed(&result);
                format!("recompiled the agent surfaces ({rewritten} file(s) rewritten)")
            }
            Action::Adopt => {
                control::adopt(root)?;
                "adopted the repository and indexed the project".into()
            }
            Action::Reconcile => {
                let changed = control::reconcile(root)?;
                format!("reindexed the project ({changed} changed path(s))")
            }
        })
    }
}

/// `plan`: the repairs that a readiness report calls for, each one once.
pub fn plan(report: &Value) -> Vec<(&'static str, &'static Repair)> {
    let mut chosen: Vec<(&str, &Repair)> = Vec::new();
    for (name, repair) in ORDER {
        // What only fails because of something else is put right with its cause.
        let outstanding = list(report, "checks").iter().any(|check| {
            text(check, "name") == name
                && readiness::repairable(text(check, "status"))
                && check["caused_by"].is_null()
        });
        if outstanding && !chosen.iter().any(|(_, already)| *already == repair) {
            chosen.push((name, repair));
        }
    }
    chosen
}

/// `apply`: repairs once what can be repaired, and then measures what is left.
pub fn apply(root: &Path, dry_run: bool, deep: bool) -> Result<Value> {
    let root = resolve(root)?;
    let before = inspect(&root, deep, None)?;
    let chosen = plan(&before);
    let state = before["execution_readiness"].clone();
    if dry_run {
        let planned = chosen.iter();
        let planned = planned.map(|(name, repair)| repair.report("would run", name));
        return Ok(json!({
            "root": show(&root),
            "dry_run": true,
            "before": state,
            "repaired": [],
            "planned": planned.collect::<Vec<_>>(),
            "failed": [],
            "readiness": before,
            "status": "PASS",
        }));
    }
    let (mut repaired, mut failed) = (Vec::new(), Vec::new());
    for (name, repair) in chosen {
        match repair.run(&root) {
            Ok(outcome) => repaired.push(repair.report(&outcome, name)),
            Err(error @ Error::Value(_)) => return Err(error),
            Err(error) => failed.push(repair.report(&format!("failed: {error}"), name)),
        }
    }
    let after = inspect(&root, deep, None)?;
    note(&root, &repaired, &failed, &before, &after);
    let passed = failed.is_empty() && usable(&after);
    Ok(json!({
        "root": show(&root),
        "dry_run": false,
        "before": state,
        "repaired": repaired,
        "planned": [],
        "failed": failed,
        "readiness": after,
        "status": if passed { "PASS" } else { "FAIL" },
    }))
}

/// `_record`: the repair goes into the audit chain, when there is one.
fn note(root: &Path, repaired: &[Value], failed: &[Value], before: &Value, after: &Value) {
    if repaired.is_empty() && failed.is_empty() || !control::database(root).is_file() {
        return;
    }
    let actions = |entries: &[Value]| -> Value {
        entries
            .iter()
            .map(|entry| entry["action"].clone())
            .collect()
    };
    let data = record([
        ("from", before["execution_readiness"].clone()),
        ("to", after["execution_readiness"].clone()),
        ("repaired", actions(repaired)),
        ("failed", actions(failed)),
    ]);
    // The repair happened; a record that cannot be written does not undo the report of it.
    let _ = control::event(root, "readiness.repair", &data);
}

/// The exit code of `repair` and of every other report with a `status`.
pub fn exit_code(result: &Value) -> i32 {
    i32::from(text(result, "status") != "PASS")
}

/// `_render_repair`: what a person reads after `repair`.
pub fn render(result: &Value) -> String {
    let report = &result["readiness"];
    let [planned, repaired, failed] =
        ["planned", "repaired", "failed"].map(|key| list(result, key));
    let mut out = String::new();
    if flag(result, "dry_run") {
        out += "DRY RUN - nothing was written.\n";
    }
    let (before, now) = (text(result, "before"), text(report, "execution_readiness"));
    out += &format!("Execution readiness  {before} -> {now}\n\n");
    let done = if planned.is_empty() {
        repaired
    } else {
        planned
    };
    for (mark, entries) in [('-', done), ('!', failed)] {
        for entry in entries {
            let (action, outcome) = (text(entry, "action"), text(entry, "outcome"));
            out += &format!("  {mark} {action}: {outcome}\n");
        }
    }
    if planned.is_empty() && repaired.is_empty() && failed.is_empty() {
        out += "  Nothing to repair.\n";
    }
    let entries = [planned, repaired, failed].concat();
    let covered: Vec<&Value> = entries.iter().map(|entry| &entry["check"]).collect();
    let mut remaining: Vec<&Value> = list(report, "checks").iter().collect();
    remaining.retain(|check| {
        text(check, "status") != "PASS"
            && !flag(check, "advisory")
            && !covered.contains(&&check["name"])
            && !covered.contains(&&check["caused_by"])
    });
    // A consequence of something named here is not a second decision.
    let named: Vec<&Value> = remaining.iter().map(|check| &check["name"]).collect();
    remaining.retain(|check| !named.contains(&&check["caused_by"]));
    if !remaining.is_empty() {
        out += "\nLeft for a person to decide:\n";
        for check in remaining {
            out += &format!("  - {}\n", finding(check));
        }
    }
    out
}
