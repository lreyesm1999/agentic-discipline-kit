//! `readiness.py`: whether a project can run the workflow, and what to do when it cannot.
//! Nothing here writes to the project.

use crate::adapters::{detect_adapters, sync_adapters};
use crate::bootstrap::PAYLOAD_SCHEMA;
use crate::error::{Error, Result};
use crate::files::{count_skills, exists, name, read_text, resolve, show, which};
use crate::json::{Json, loads};
use crate::migration::LEGACY_PATHS;
use crate::report::{list, text, texts};
use crate::validation::load_quality_config;
use crate::{VERSION, control};
use adk_assurance_plane::record::flag;
use adk_assurance_plane::{Store, StoreError, discovery, measure};
use serde_json::{Value, json};
use std::path::Path;

/// How many disciplines a complete installation has.
pub const EXPECTED_DISCIPLINES: usize = 12;

/// The checks that say whether the kit is installed; the others are about the project.
const INSTALLATION_CHECKS: [&str; 5] = [
    "installation",
    "version",
    "disciplines",
    "agent_adapter",
    "quality_gates",
];

/// `LABELS`.
fn label(name: &str) -> &'static str {
    match name {
        "installation" => "Installation",
        "version" => "Version",
        "disciplines" => "Disciplines",
        "agent_adapter" => "Agent adapter",
        "quality_gates" => "Quality gates",
        "control_plane" => "Control plane",
        "project_adoption" => "Project adoption",
        "knowledge" => "Knowledge",
        "task_orchestration" => "Task orchestration",
        _ => "Git integration",
    }
}

/// Whether a check with this status can be put right without a decision.
pub(crate) fn repairable(status: &str) -> bool {
    matches!(status, "MISSING" | "STALE")
}

/// `Check`: one observation.
#[derive(Debug, Clone)]
struct Check {
    name: &'static str,
    status: &'static str,
    detail: String,
    repair: Option<&'static str>,
    /// Drift, which catches up on its own as work starts, and not a gap.
    advisory: bool,
    /// The check that this one only fails because of.
    caused_by: Option<&'static str>,
}

impl Check {
    fn new(name: &'static str, status: &'static str, detail: impl Into<String>) -> Self {
        Check {
            name,
            status,
            detail: detail.into(),
            repair: None,
            advisory: false,
            caused_by: None,
        }
    }

    fn repair(mut self, command: &'static str) -> Self {
        self.repair = Some(command);
        self
    }

    fn advisory(mut self) -> Self {
        self.advisory = true;
        self
    }

    /// Nothing can be said about it without a control plane.
    fn without_plane(name: &'static str, detail: &str) -> Self {
        let mut check = Check::new(name, "MISSING", detail);
        check.caused_by = Some("control_plane");
        check
    }

    fn repairable(&self) -> bool {
        self.repair.is_some() && repairable(self.status)
    }

    fn reason(&self) -> String {
        format!("{}: {}", label(self.name), self.detail)
    }

    fn report(&self) -> Value {
        json!({
            "name": self.name,
            "label": label(self.name),
            "status": self.status,
            "detail": self.detail,
            "repair": self.repair,
            "repairable": self.repairable(),
            "advisory": self.advisory,
            "caused_by": self.caused_by,
        })
    }
}

/// Python ends with a traceback on a configuration that is JSON and not an object.
pub(crate) fn not_an_object(path: &Path) -> Error {
    Error::Value(format!("{} must be a JSON object", show(path)))
}

/// `.agentic/config.json`, or nothing when it cannot be read.
fn payload_config(root: &Path) -> Result<Option<Json>> {
    let path = root.join(".agentic").join("config.json");
    let Some(config) = read_text(&path).ok().and_then(|text| loads(&text).ok()) else {
        return Ok(None);
    };
    if config.as_object().is_none() {
        return Err(not_an_object(&path));
    }
    Ok(Some(config))
}

/// `control_mode`: `managed`, unless the project recorded that it wants the rules alone.
pub fn control_mode(root: &Path) -> Result<String> {
    let config = payload_config(root)?;
    let mode = config.as_ref().and_then(|config| config.get("control"));
    let mode = mode.and_then(|control| control.get("mode"));
    Ok(match mode.and_then(Json::as_str) {
        Some("rules-only") => "rules-only".into(),
        _ => "managed".into(),
    })
}

/// `shape`: the source tree of the kit is not a project that installed a copy of it.
pub fn shape(root: &Path) -> &'static str {
    if root.join("disciplines").is_dir()
        && root.join("AGENTS.md").is_file()
        && root.join("config").join("profiles").is_dir()
    {
        "checkout"
    } else if root.join(".agentic").is_dir() || root.join("agentic.config.json").is_file() {
        "project"
    } else {
        "absent"
    }
}

/// `skill_count`.
pub fn skill_count(root: &Path) -> usize {
    let places = [
        root.join(".agentic").join("skills"),
        root.join("disciplines"),
    ];
    let present = places.iter().find(|place| place.is_dir());
    present.map_or(0, |place| count_skills(place))
}

fn installation(root: &Path, shape: &str) -> Check {
    let name = "installation";
    if shape == "checkout" {
        return Check::new(name, "PASS", format!("kit checkout at version {VERSION}"));
    }
    if shape == "absent" {
        let detail = "Agentic Discipline is not installed in this directory";
        return Check::new(name, "MISSING", detail).repair("agentic-discipline init");
    }
    let payload = root.join(".agentic");
    let either = |found: fn(&Path) -> bool, item: &str| {
        found(&payload.join(item)) || found(&root.join(item))
    };
    let parts = [
        ("AGENTS.md", root.join("AGENTS.md").is_file()),
        (
            "MASTER_PROMPT.md",
            either(Path::is_file, "MASTER_PROMPT.md"),
        ),
        ("schemas", either(Path::is_dir, "schemas")),
    ];
    let missing = parts.iter().filter(|(_, present)| !present);
    let missing: Vec<&str> = missing.map(|(part, _)| *part).collect();
    if missing.is_empty() {
        return Check::new(name, "PASS", format!("version {VERSION}"));
    }
    let detail = format!("the installation is incomplete: {}", missing.join(", "));
    Check::new(name, "MISSING", detail).repair("agentic-discipline init --force")
}

/// `_version`: whether this kit can manage the payload of the project, in both directions.
fn version(root: &Path, shape: &str) -> Result<Check> {
    let name = "version";
    if shape != "project" {
        return Ok(Check::new(name, "PASS", format!("kit {VERSION}")));
    }
    let schema = payload_config(root)?
        .and_then(|config| config.get("schema_version").map(Json::text))
        .unwrap_or_default();
    let number = !schema.is_empty() && schema.bytes().all(|byte| byte.is_ascii_digit());
    let carried = if number {
        schema.parse().unwrap_or(u32::MAX)
    } else {
        PAYLOAD_SCHEMA
    };
    let both = format!("the payload is schema {schema} and this kit installs {PAYLOAD_SCHEMA}");
    if carried > PAYLOAD_SCHEMA {
        let detail = format!("{both}: upgrade the kit rather than downgrading the project");
        return Ok(Check::new(name, "FAIL", detail));
    }
    let legacy: Vec<&str> = LEGACY_PATHS
        .into_iter()
        .filter(|path| root.join(path).exists())
        .collect();
    if !legacy.is_empty() {
        let detail = format!(
            "an earlier layout is still in the repository root: {}. The payload under .agentic/ \
             is what is read; these are leftovers",
            legacy.join(", ")
        );
        let check = Check::new(name, "STALE", detail);
        return Ok(check
            .repair("agentic-discipline migrate --prune")
            .advisory());
    }
    if carried < PAYLOAD_SCHEMA {
        let detail =
            format!("{both}: run `agentic-discipline migrate`, which rewrites generated files");
        return Ok(Check::new(name, "FAIL", detail));
    }
    let current = PAYLOAD_SCHEMA.to_string();
    let schema = if schema.is_empty() { &current } else { &schema };
    let detail = format!("kit {VERSION}, payload schema {schema}");
    Ok(Check::new(name, "PASS", detail))
}

fn disciplines(root: &Path) -> Check {
    let name = "disciplines";
    match skill_count(root) {
        0 => {
            let check = Check::new(name, "MISSING", "no disciplines are installed");
            check.repair("agentic-discipline init")
        }
        count if count < EXPECTED_DISCIPLINES => {
            let detail = format!("{count} disciplines installed, {EXPECTED_DISCIPLINES} expected");
            Check::new(name, "STALE", detail).repair("agentic-discipline init --force")
        }
        count => Check::new(name, "PASS", format!("{count} installed")),
    }
}

/// `_agent_adapter`: the surfaces are compared with what would be written now.
fn agent_adapter(root: &Path, shape: &str) -> Result<Check> {
    let name = "agent_adapter";
    if shape == "checkout" {
        let detail = "the source tree holds the disciplines themselves";
        return Ok(Check::new(name, "PASS", detail));
    }
    let result = match sync_adapters(root, Some(&detect_adapters(root)?), true) {
        Err(error) if error.is_agentic() => {
            return Ok(Check::new(name, "FAIL", error.to_string()));
        }
        other => other?,
    };
    let actions = texts(&result, "actions");
    let pending = actions.iter().filter(|action| !action.starts_with("SKIP"));
    let pending = pending.count();
    if pending > 0 {
        let detail = format!("{pending} generated file(s) differ from the current disciplines");
        return Ok(Check::new(name, "STALE", detail).repair("agentic-discipline adapters sync"));
    }
    Ok(Check::new(
        name,
        "PASS",
        texts(&result, "labels").join(", "),
    ))
}

fn quality_gates(root: &Path, config: Option<&Path>) -> Result<Check> {
    let check = "quality_gates";
    let found = ["agentic.config.json", "agentic.config.example.json"]
        .map(|name| root.join(name))
        .into_iter()
        .find(|path| path.is_file());
    let Some(path) = config.map(Path::to_path_buf).or(found) else {
        let missing = Check::new(check, "MISSING", "no quality configuration");
        return Ok(missing.repair("agentic-discipline init"));
    };
    match load_quality_config(&path) {
        Err(error) if error.is_agentic() => Ok(Check::new(check, "FAIL", error.to_string())),
        Err(error) => Err(error),
        Ok(config) => {
            let gates = config.get("gates").and_then(Json::as_array);
            let count = gates.unwrap_or_default().len();
            let detail = format!("{count} gates in {}", name(&path));
            Ok(Check::new(check, "PASS", detail))
        }
    }
}

/// `_control_plane`: the open state, or which of the ways it can be absent this is.
fn control_plane(root: &Path, shape: &str, mode: &str) -> (Check, Option<Store>) {
    let name = "control_plane";
    let database = control::database(root);
    if !database.exists() {
        let check = if control::directory(root).exists() {
            let detail = format!(
                "{} exists without a state database; inspect it before adopting, since a second \
                 one would split the project's history",
                control::CONTROL_DIRECTORY
            );
            Check::new(name, "FAIL", detail)
        } else if shape == "checkout" {
            let detail = "this is the kit's own source tree, which carries no adopted state \
                          until someone adopts it on purpose";
            Check::new(name, "OFF", detail).repair("agentic adopt")
        } else if mode == "rules-only" {
            let detail = "this project is installed rules-only, so orchestration is unavailable \
                          on purpose";
            Check::new(name, "OFF", detail).repair("agentic-discipline init --adopt")
        } else {
            let detail = "the control plane has never been initialised here";
            Check::new(name, "MISSING", detail).repair("agentic adopt")
        };
        return (check, None);
    }
    let fail = |detail: String| (Check::new(name, "FAIL", detail), None);
    let store = match Store::open(&database, false) {
        Ok(store) => store,
        Err(error) => {
            let error = Error::from(error);
            return fail(format!("the state database cannot be opened: {error}"));
        }
    };
    match store.audit() {
        Ok(audit) if audit.status == "PASS" => {
            let detail = format!("schema {}, audit verified", store.schema_version());
            (Check::new(name, "PASS", detail), Some(store))
        }
        Ok(_) => fail("the audit chain holds no history".into()),
        Err(StoreError::Sqlite(error)) => {
            fail(format!("the state database is unreadable: {error}"))
        }
        Err(_) => fail("the audit chain does not verify; the history has been altered".into()),
    }
}

fn project_adoption(root: &Path, store: Option<&Store>) -> Result<Check> {
    let name = "project_adoption";
    let Some(store) = store else {
        let detail = "no project record, because there is no control plane";
        return Ok(Check::without_plane(name, detail));
    };
    let records = store.list("project")?;
    let Some(project) = records.first() else {
        let detail = "the control plane holds no project record";
        return Ok(Check::new(name, "MISSING", detail));
    };
    let given = |key: &str| project.get(key).and_then(Value::as_str).unwrap_or_default();
    let recorded = control::recorded(given("root"))?;
    let shown = show(&recorded);
    if recorded != root {
        let detail = format!("the control plane was adopted for {shown}, not for this checkout");
        return Ok(Check::new(name, "FAIL", detail));
    }
    let detail = format!("{} at {shown}", given("name"));
    Ok(Check::new(name, "PASS", detail))
}

fn knowledge(root: &Path, store: Option<&Store>, deep: bool) -> Result<Check> {
    let name = "knowledge";
    let Some(store) = store else {
        let detail = "no knowledge store, because there is no control plane";
        return Ok(Check::without_plane(name, detail));
    };
    let entities = store.list("entity")?;
    let files = entities
        .iter()
        .filter(|entity| entity.get("graph").is_some_and(|graph| graph == "code"))
        .filter(|entity| !flag(entity, "symbol_type"))
        .count();
    if files == 0 {
        let check = Check::new(name, "MISSING", "the project has never been indexed");
        return Ok(check.repair("agentic reconcile"));
    }
    let indexed = Check::new(name, "PASS", format!("{files} files indexed"));
    if !deep {
        return Ok(indexed);
    }
    let report = match discovery::scan(root).map_err(Error::from) {
        Ok(report) => report,
        Err(error) if error.is_agentic() || matches!(error, Error::Os(_)) => {
            let detail = format!("the working tree cannot be scanned: {error}");
            return Ok(Check::new(name, "FAIL", detail));
        }
        Err(error) => return Err(error),
    };
    let projects = store.list("project")?;
    let recorded = projects.first().and_then(|p| p.get("last_fingerprint"));
    let known = recorded.filter(|recorded| adk_assurance::json::truthy(recorded));
    if known.is_some_and(|known| report.get("fingerprint") != Some(known)) {
        let detail = "the tree has changed since it was last indexed";
        let check = Check::new(name, "STALE", detail);
        return Ok(check.repair("agentic reconcile").advisory());
    }
    Ok(indexed)
}

fn task_orchestration(store: Option<&Store>) -> Result<Check> {
    let name = "task_orchestration";
    let Some(store) = store else {
        let detail = "tasks, leases and checkpoints need the control plane";
        return Ok(Check::without_plane(name, detail));
    };
    if store.list("policy")?.is_empty() {
        let check = Check::new(name, "MISSING", "no execution policy is recorded");
        return Ok(check.repair("agentic adopt"));
    }
    let tasks = store.list("task")?;
    let state = |task: &adk_assurance_plane::Record| {
        let state = task.get("state").and_then(Value::as_str);
        !matches!(state, Some("COMPLETED" | "CANCELLED"))
    };
    let open = tasks.iter().filter(|task| state(task)).count();
    let detail = format!("{} tasks, {open} open", tasks.len());
    Ok(Check::new(name, "PASS", detail))
}

fn git_integration(root: &Path) -> Result<Check> {
    let name = "git_integration";
    if !which("git") {
        return Ok(Check::new(name, "FAIL", "git is not installed"));
    }
    if measure::git(root, &["rev-parse", "--is-inside-work-tree"])? != "true" {
        let detail = "this directory is not a git working tree, so no change can be bound to a \
                      commit";
        let check = Check::new(name, "MISSING", detail);
        return Ok(check.repair("git init").advisory());
    }
    Ok(Check::new(name, "PASS", "working tree"))
}

/// `inspect`: every check, and what they say together. `deep` also compares the files with
/// the index; `config` is the quality configuration to look at, instead of the project's.
pub fn inspect(root: &Path, deep: bool, config: Option<&Path>) -> Result<Value> {
    let root = resolve(root)?;
    // A folder that may not be read is a failure, and not an installation that is missing.
    exists(&root.join(".agentic").join("skills"))?;
    exists(&control::database(&root))?;
    let mode = control_mode(&root)?;
    let shape = shape(&root);
    let mut checks = vec![
        installation(&root, shape),
        version(&root, shape)?,
        disciplines(&root),
        agent_adapter(&root, shape)?,
        quality_gates(&root, config)?,
    ];
    let (control, store) = control_plane(&root, shape, &mode);
    checks.push(control);
    checks.push(project_adoption(&root, store.as_ref())?);
    checks.push(knowledge(&root, store.as_ref(), deep)?);
    checks.push(task_orchestration(store.as_ref())?);
    drop(store);
    checks.push(git_integration(&root)?);
    Ok(verdict(&root, shape, &mode, &checks))
}

/// `_verdict`.
fn verdict(root: &Path, shape: &str, mode: &str, checks: &[Check]) -> Value {
    let first = |wanted: &dyn Fn(&Check) -> bool| checks.iter().find(|check| wanted(check));
    let failed = first(&|check| check.status == "FAIL");
    let off = first(&|check| check.name == "control_plane" && check.status == "OFF");
    let gap = |check: &Check| repairable(check.status) && !check.advisory;
    let incomplete = first(&|check| gap(check) && check.repairable()).or(first(&gap));
    let drift = |check: &&Check| check.advisory && check.status != "PASS";
    let (state, reason) = if shape == "absent" {
        let reason = "Agentic Discipline is not installed in this directory";
        ("NOT_INITIALIZED", reason.into())
    } else if let Some(check) = failed {
        ("BROKEN", check.reason())
    } else if let Some(check) = off {
        ("DEGRADED", check.detail.clone())
    } else if let Some(check) = incomplete {
        ("PARTIAL", check.reason())
    } else if let Some(check) = checks.iter().find(drift) {
        let reason = check.reason();
        ("READY", format!("the full workflow is available; {reason}"))
    } else {
        let reason = "every check passes; the full workflow is available";
        ("READY", reason.into())
    };
    let repairs = checks.iter().filter(|check| gap(check));
    json!({
        "root": show(root),
        "shape": shape,
        "control_mode": mode,
        "installation": group(checks, true),
        "project": group(checks, false),
        "execution_readiness": state,
        "reason": reason,
        "repairs": repairs.filter_map(|check| check.repair).collect::<Vec<_>>(),
        "drift": checks.iter().filter(drift).map(|check| check.name).collect::<Vec<_>>(),
        "checks": checks.iter().map(Check::report).collect::<Vec<_>>(),
        "status": if state == "READY" { "PASS" } else { "FAIL" },
    })
}

/// `_group`.
fn group(checks: &[Check], installation: bool) -> &'static str {
    let mut answer = "PASS";
    for check in checks {
        if INSTALLATION_CHECKS.contains(&check.name) != installation || check.advisory {
            continue;
        }
        match check.status {
            "FAIL" => return "FAIL",
            "PASS" | "OFF" => {}
            _ => answer = "PARTIAL",
        }
    }
    answer
}

/// One finding as every text shows it: `Knowledge (STALE): the tree has changed ...`.
pub(crate) fn finding(check: &Value) -> String {
    let (label, status) = (text(check, "label"), text(check, "status"));
    format!("{label} ({status}): {}", text(check, "detail"))
}

/// `render`: the table that a person reads.
pub fn render(report: &Value) -> String {
    let checks = list(report, "checks");
    let summaries = [
        ("Installation health", "installation"),
        ("Project health", "project"),
        ("Execution readiness", "execution_readiness"),
    ];
    let labels = checks.iter().map(|check| text(check, "label"));
    let widths = labels.chain(summaries.map(|(summary, _)| summary));
    let width = widths.map(str::len).max().unwrap_or_default();
    let mut lines = vec!["Agentic Discipline status".to_owned(), String::new()];
    let row = |name: &str, value: &str| format!("{name:<width$}  {value}");
    for check in checks {
        lines.push(row(text(check, "label"), text(check, "status")));
    }
    lines.push(String::new());
    for (summary, key) in summaries {
        lines.push(row(summary, text(report, key)));
    }
    lines.push(String::new());
    lines.push(format!("Reason: {}", text(report, "reason")));
    let mut outstanding = checks
        .iter()
        .filter(|check| text(check, "status") != "PASS")
        .peekable();
    if outstanding.peek().is_some() {
        lines.push(String::new());
        lines.push("Outstanding:".into());
    }
    for check in outstanding {
        lines.push(format!("- {}", finding(check)));
        if let Some(repair) = check["repair"].as_str() {
            lines.push(format!("  Repair: {repair}"));
        }
    }
    lines.join("\n") + "\n"
}
