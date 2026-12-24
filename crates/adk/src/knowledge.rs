//! `adk knowledge import`: the owner's command to import an Agentic Intelligence export.
//!
//! It prints what would change, and writes only with `--apply`. An agent cannot reach it:
//! the MCP server has no such operation.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use adk_assurance::json::encode;
use adk_assurance_plane::knowledge_import::{
    self as import, DEFAULT_DIRECTORY, Export, Finding, ImportPlan, Source, apply, preview,
};
use adk_assurance_plane::plane::MAX_CONTEXT_BYTES;
use adk_assurance_plane::{Plane, Record, StoreError, api};
use adk_knowledge::contract::ContextContract;
use clap::{Args, Subcommand};
use serde_json::{Value, json};

use crate::report::{Common, Failure, Report};

/// The findings of a kind that are printed. With --json they all are.
const SHOWN: usize = 20;

#[derive(Args)]
pub struct Knowledge {
    #[command(flatten)]
    common: Common,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Plan the import of an Agentic Intelligence export; with --apply, do it.
    Import(Import),
}

#[derive(Args)]
#[command(
    after_help = "Exit codes: 0 done, or a plan that can be applied; 1 error; \
2 wrong arguments."
)]
struct Import {
    /// The folder of the export, relative to the project and inside it.
    #[arg(value_name = "DIR", default_value = DEFAULT_DIRECTORY)]
    directory: String,
    /// The repository the export was made in, such as owner/project. The export does not
    /// say, and records are recognised by this name: always use the same one.
    #[arg(long, value_name = "NAME")]
    repo: String,
    /// The full hash of the commit the export was made at.
    #[arg(long, value_name = "HASH")]
    commit: String,
    /// Carry out the plan. Without this, nothing is written.
    #[arg(long)]
    apply: bool,
}

pub fn run(knowledge: &Knowledge) -> ExitCode {
    let Command::Import(import) = &knowledge.command;
    knowledge
        .common
        .answer("import", |report, project| execute(report, project, import))
}

fn execute(report: &mut Report, project: &Path, wanted: &Import) -> Result<(), Failure> {
    let source = Source::new(&wanted.repo, &wanted.commit)?;
    let mut plane = Plane::open(project)?;
    let export = Export::read(&plane.env.root, &wanted.directory)?;
    let plan = import::plan(&source, &export)?;
    // Measured first: a plan that cannot be measured is not applied.
    let loads = Load::measure(&plane, &plan)?;
    let changes = if wanted.apply {
        apply(&mut plane.store, &plan)?
    } else {
        preview(&plane.store, &plan)?
    };

    report.value["project"] = json!(project.display().to_string());
    report.value["source"] = json!({
        "repo": wanted.repo, "commit": wanted.commit, "directory": wanted.directory,
    });
    report.value["applied"] = json!(wanted.apply);
    report.value["changes"] = changes.to_json();
    report.value["mandatory"] = loads.iter().map(Load::to_json).collect();

    report.line(format!("Project: {}", project.display()));
    report.line(format!(
        "Source: {} at {}, as you say; the export does not name it",
        wanted.repo, wanted.commit
    ));
    report.line(format!(
        "Read: {} nodes, {} relations, {} contracts",
        changes.nodes, changes.relations, changes.contracts
    ));
    report.line(format!(
        "Records: {} new, {} updated, {} unchanged; {} links in the graph",
        changes.created.len(),
        changes.updated.len(),
        changes.unchanged,
        changes.linked
    ));
    findings(report, "Refused", &changes.rejected);
    findings(report, "Lowered", &changes.downgraded);
    findings(report, "Kept as it is in ADK", &changes.kept);
    findings(report, "No longer in the export", &changes.absent);
    let unknowns = &changes.blocking_unknowns;
    let shown = &unknowns[..unknowns.len().min(SHOWN)];
    report.list(
        &format!("Unresolved in the source ({})", unknowns.len()),
        shown,
    );
    describe_loads(report, &loads);
    report.line(if !wanted.apply {
        "Nothing was written. Repeat the command with --apply to do this.".into()
    } else if let Some(batch) = &changes.batch {
        let changeset = changes.changeset.as_deref().unwrap_or("none");
        format!("Done. Import {batch}, changeset {changeset}. All of it is documentation.")
    } else {
        "This export was already imported. Nothing was written.".into()
    });
    Ok(())
}

fn findings(report: &mut Report, title: &str, found: &[Finding]) {
    if found.is_empty() {
        return;
    }
    report.line(format!("{title}: {}", found.len()));
    for finding in found.iter().take(SHOWN) {
        report.line(format!(
            "  {} {}: {}: {}",
            finding.subject.as_str(),
            finding.id,
            finding.code,
            finding.detail
        ));
    }
    if found.len() > SHOWN {
        report.line(format!(
            "  and {} more; --json has them all",
            found.len() - SHOWN
        ));
    }
}

/// What every task would have to carry for a role once the import is done.
struct Load {
    role: &'static str,
    budget: usize,
    /// The bytes of the rules, and of everything mandatory for a task that asks for
    /// nothing. Or why there can be no context at all.
    bytes: Result<(u64, u64), Failure>,
}

impl Load {
    /// Imports into a copy of the store and compiles there the context of a task that names
    /// nothing, so these are the bytes the engine itself counts. The copy is deleted.
    fn measure(plane: &Plane, plan: &ImportPlan) -> Result<Vec<Load>, Failure> {
        const TASK: &str = "TASK-MEASURE";
        let failed = |error: std::io::Error| Failure::from(StoreError::from(error));
        let copy = tempfile::Builder::new()
            .prefix("adk-import-")
            .tempdir()
            .map_err(failed)?;
        let control: PathBuf = copy.path().join(".agentic").join("control");
        fs::create_dir_all(&control).map_err(failed)?;
        let path = control.join("state.db");
        let connection = plane.store.connection();
        connection
            .execute("VACUUM INTO ?1", [path.to_string_lossy()])
            .map_err(StoreError::from)?;

        let mut plane = Plane::open(copy.path())?;
        apply(&mut plane.store, plan)?;
        let task = json!({
            "id": TASK, "objective": "", "state": "PLANNED", "scope": [], "requirements": [],
            "context": [], "acceptance": [],
        });
        let task = task.as_object().cloned().unwrap_or_default();
        plane
            .store
            .transaction(|store| store.put("task", &task, None, "local"))?;

        let mut loads = Vec::new();
        for role in ContextContract::role_names() {
            let contract = ContextContract::role(role).map_err(StoreError::from)?;
            let budget = contract.map_or(0, |contract| contract.budget_bytes());
            let request = json!({"task_id": TASK, "role": role, "budget": MAX_CONTEXT_BYTES});
            let request: Record = request.as_object().cloned().unwrap_or_default();
            let bytes = match api::call(&mut plane, "compile_context", &request, false) {
                Ok(answer) => Ok(rules(&answer["data"])),
                Err(error @ StoreError::Control(_)) => Err(error.into()),
                Err(error) => return Err(error.into()),
            };
            loads.push(Load {
                role,
                budget,
                bytes,
            });
        }
        Ok(loads)
    }

    fn fits(&self) -> bool {
        matches!(self.bytes, Ok((_, all)) if all <= self.budget as u64)
    }

    fn to_json(&self) -> Value {
        let (rules, all, error) = match &self.bytes {
            Ok((rules, all)) => (Some(rules), Some(all), None),
            Err(error) => (
                None,
                None,
                Some(json!({"code": error.code, "message": error.message})),
            ),
        };
        json!({
            "role": self.role, "budget_bytes": self.budget, "rule_bytes": rules,
            "mandatory_bytes": all, "fits": self.fits(), "error": error,
        })
    }
}

/// The bytes of what is mandatory in a context, without and with the task and the policy
/// that every context has.
fn rules(context: &Value) -> (u64, u64) {
    let all = context["audit"]["mandatory_bytes"].as_u64().unwrap_or(0);
    let items = context["items"].as_array().into_iter().flatten();
    let own = items.filter(|item| item["type"] == "task" || item["type"] == "policy");
    let own: usize = own.map(|item| encode(item).len()).sum();
    (all.saturating_sub(own as u64), all)
}

fn describe_loads(report: &mut Report, loads: &[Load]) {
    report.line("Rules that every task of the project has to carry after this import:");
    for load in loads {
        let bytes = match &load.bytes {
            Ok((rules, _)) => format!("{rules} bytes of a default budget of {}", load.budget),
            Err(error) => error.to_string(),
        };
        report.line(format!("  {:<22} {bytes}", load.role));
    }
    let tight: Vec<&str> = loads
        .iter()
        .filter(|load| !load.fits())
        .map(|load| load.role)
        .collect();
    let mut warnings = Vec::new();
    if !tight.is_empty() {
        warnings.push(format!(
            "with the task and the policy they do not fit the default budget of {}; \
             `adk context` will refuse until it gets a larger --budget or rules are retired",
            tight.join(", ")
        ));
    }
    for warning in &warnings {
        report.line(format!("Warning: {warning}"));
    }
    report.value["warnings"] = json!(warnings);
}
