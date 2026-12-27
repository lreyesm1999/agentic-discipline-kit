//! `cli.py` without its argument parser: what each subcommand does, how its answer is shown
//! and which exit code it has. `mcp` and `console` go on until they are stopped and are in
//! `server` and `console`.
//!
//! The code of a refusal is v2's. The message of a failure that is not a refusal (a missing
//! file, text that is not JSON) is the one of this runtime and not the one of Python.

use crate::adopt::adopt;
use crate::api::{API_VERSION, call};
use crate::host::Host;
use crate::knowledge::{self, Query};
use crate::plane::Plane;
use crate::record::{field, flag, list, record, shown, text, texts, with};
use crate::session_file::{join, read_input, read_session, write_session};
use crate::{Record, Result, StoreError, legacy, points, start, work};
use adk_assurance::ControlError;
use adk_assurance::dumps::dumps_indented;
use adk_assurance::error::require;
use adk_assurance::json::{encode, py_blank, py_str, truthy};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A subcommand with its arguments. An identifier that was not given is `None` and is
/// refused by the schema of the operation, as in v2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Adopt {
        path: PathBuf,
        dry_run: bool,
    },
    Status,
    Doctor,
    Reconcile,
    /// `repair` is without `--no-repair`, and `deep` without `--fast`.
    Preflight {
        repair: bool,
        deep: bool,
    },
    Work(Work),
    Api {
        operation: String,
        input: Option<PathBuf>,
        session_file: Option<PathBuf>,
    },
    Task(Task),
    Agent(Agent),
    Knowledge {
        /// `query`, `show`, `history` or `impact`.
        action: String,
        value: String,
        graph: Option<String>,
        historical: bool,
    },
    Discovery,
    Evidence,
    Evolution,
    PlanAudit {
        input: PathBuf,
    },
    Assurance(Assurance),
    Readiness {
        identifier: String,
    },
    ContextAudit {
        identifier: String,
        budget: i64,
    },
    Migrate {
        input: PathBuf,
        dry_run: bool,
    },
    Backup {
        path: PathBuf,
    },
    Rollback {
        identifier: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    /// `start`, `derive`, `checkpoint`, `verify`, `widen`, `prove`, `finish` or `next`.
    pub action: String,
    pub request: String,
    pub task: Option<String>,
    pub session_file: Option<PathBuf>,
    pub reason: String,
    pub summary: Vec<String>,
    pub next_action: Option<String>,
    pub paths: Vec<String>,
    pub why: String,
    /// `3=tests/test_a.py::test_b`: a point of the request and the test that shows it.
    pub points: Vec<String>,
    /// The points that no test shows.
    pub untested: Vec<String>,
    pub agent: String,
    pub capabilities: Vec<String>,
    pub no_claim: bool,
    pub session_out: Option<PathBuf>,
}

impl Default for Work {
    fn default() -> Self {
        Work {
            action: String::new(),
            request: String::new(),
            task: None,
            session_file: None,
            reason: "slice_complete".into(),
            summary: Vec::new(),
            next_action: None,
            paths: Vec::new(),
            why: String::new(),
            points: Vec::new(),
            untested: Vec::new(),
            agent: "local-agent".into(),
            capabilities: Vec::new(),
            no_claim: false,
            session_out: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// `list`, `ready`, `create`, `claim`, `context`, `checkpoint`, `resume`, `release`,
    /// `block`, `verify`, `complete` or `heartbeat`.
    pub action: String,
    pub identifier: Option<String>,
    pub input: Option<PathBuf>,
    pub session_file: Option<PathBuf>,
    pub reason: Option<String>,
    pub budget: i64,
}

impl Default for Task {
    fn default() -> Self {
        Task {
            action: String::new(),
            identifier: None,
            input: None,
            session_file: None,
            reason: None,
            budget: 16_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// `join`, `status` or `heartbeat`.
    pub action: String,
    pub name: String,
    /// Separated by commas.
    pub capabilities: String,
    pub session_file: Option<PathBuf>,
    pub task: Option<String>,
}

impl Default for Agent {
    fn default() -> Self {
        Agent {
            action: String::new(),
            name: "worker".into(),
            capabilities: "code,terminal".into(),
            session_file: None,
            task: None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Assurance {
    /// `plan`, `verify`, `status`, `explain`, `debt`, `registry`, `integrity`, `waive`,
    /// `resolve`, `migrate` or `rollback`.
    pub action: String,
    pub identifier: Option<String>,
    pub session_file: Option<PathBuf>,
    pub reason: Option<String>,
    pub authorization: Option<String>,
    pub decision: Option<String>,
    pub rejected: bool,
    pub compile: bool,
    pub dry_run: bool,
}

/// How a project is opened, and how one is adopted.
type Open = Box<dyn Fn(&Path) -> Result<Plane>>;
type Adoption = Box<dyn Fn(&Path, bool) -> Result<Record>>;

/// Where the commands run.
pub struct Shell {
    pub root: PathBuf,
    pub host: Arc<dyn Host>,
    /// `Plane::open` and `adopt::adopt` unless a test replaces them.
    pub open: Open,
    pub adopt: Adoption,
}

/// `{"data": ...}`, as the subcommands answer that are not operations of the API.
fn plain(data: impl Into<Value>) -> Record {
    record([("data", data.into())])
}

fn versioned(data: impl Into<Value>) -> Record {
    record([("api_version", API_VERSION.into()), ("data", data.into())])
}

fn unknown(group: &str, action: &str) -> StoreError {
    ControlError::new("UNKNOWN_OPERATION", format!("{group} {action}")).into()
}

fn known_reason<'a>(reason: Option<&'a String>, code: &'static str, ask: &str) -> Result<&'a str> {
    require(reason.is_some(), code, ask)?;
    Ok(reason.map_or("", String::as_str))
}

impl Shell {
    pub fn new(root: PathBuf, host: Arc<dyn Host>) -> Shell {
        Shell {
            root,
            host,
            open: Box::new(Plane::open),
            adopt: Box::new(adopt),
        }
    }

    fn plane(&self) -> Result<Plane> {
        let mut plane = (self.open)(&self.root)?;
        plane.host = Some(self.host.clone());
        Ok(plane)
    }

    /// `run`: the answer of a command, before it is shown.
    pub fn run(&self, command: &Command) -> Result<Record> {
        match command {
            Command::Adopt { path, dry_run } => {
                return Ok(versioned((self.adopt)(path, *dry_run)?));
            }
            Command::Preflight { repair, deep } => {
                let flight = self.host.preflight(&self.root, *repair, *deep)?;
                return Ok(versioned(flight));
            }
            Command::Work(job) if matches!(job.action.as_str(), "start" | "derive") => {
                return self.request(job);
            }
            _ => {}
        }
        let plane = &mut self.plane()?;
        match command {
            Command::Adopt { .. } | Command::Preflight { .. } => unreachable!("answered above"),
            Command::Work(job) => work_command(plane, job),
            Command::Status => call(plane, "status", &Record::new(), true),
            Command::Doctor => call(plane, "doctor", &Record::new(), true),
            Command::Reconcile => call(plane, "reconcile", &Record::new(), true),
            Command::Api {
                operation,
                input,
                session_file,
            } => {
                let mut data = read_input(input.as_deref())?;
                if session_file.is_some() {
                    let session = read_session(session_file.as_deref())?;
                    data.insert("session".into(), session.into());
                }
                call(plane, operation, &data, true)
            }
            Command::Task(task) => task_command(plane, task),
            Command::Agent(agent) => agent_command(plane, agent),
            Command::Knowledge {
                action,
                value,
                graph,
                historical,
            } => {
                let operation = match action.as_str() {
                    "query" => {
                        let mut data = record([
                            ("text", value.as_str().into()),
                            ("historical", (*historical).into()),
                        ]);
                        if let Some(graph) = graph.as_ref().filter(|graph| !graph.is_empty()) {
                            data.insert("graph".into(), graph.as_str().into());
                        }
                        return call(plane, "query_knowledge", &data, true);
                    }
                    "show" => "knowledge_show",
                    "history" => "knowledge_history",
                    "impact" => "impact_analysis",
                    other => return Err(unknown("knowledge", other)),
                };
                let data = record([("identifier", value.as_str().into())]);
                call(plane, operation, &data, true)
            }
            Command::Discovery => {
                let status = plane.status()?;
                Ok(plain(status["project"]["coverage"].clone()))
            }
            Command::Evidence => Ok(plain(plane.status()?["evidence"].clone())),
            Command::Evolution => {
                plane.status()?;
                let everything = Query {
                    historical: true,
                    ..Query::default()
                };
                let found = knowledge::query(&plane.store, &everything)?;
                Ok(plain(
                    found.into_iter().map(Value::Object).collect::<Value>(),
                ))
            }
            Command::PlanAudit { input } => {
                let data = record([("plan", read_input(Some(input))?.into())]);
                call(plane, "plan_audit", &data, true)
            }
            Command::Assurance(asked) => assurance_command(plane, asked),
            Command::Readiness { identifier } => {
                let data = record([("task_id", identifier.as_str().into())]);
                call(plane, "readiness", &data, true)
            }
            Command::ContextAudit { identifier, budget } => {
                let data = record([
                    ("task_id", identifier.as_str().into()),
                    ("budget", (*budget).into()),
                ]);
                call(plane, "get_context", &data, true)
            }
            Command::Migrate { input, dry_run } => {
                Ok(plain(legacy::import_legacy(plane, input, *dry_run)?))
            }
            Command::Backup { path } => {
                plane.store.backup(path)?;
                Ok(plain(record([
                    ("backup", shown(path).into()),
                    ("audit", plane.store.audit()?.to_json()),
                ])))
            }
            Command::Rollback { identifier, reason } => {
                let undone = legacy::rollback_changeset(plane, identifier, reason)?;
                Ok(plain(undone))
            }
        }
    }

    /// `work start` and `work derive`: the preflight comes before there is a plane to open.
    fn request(&self, job: &Work) -> Result<Record> {
        require(
            !py_blank(&job.request),
            "INVALID_REQUEST",
            "Describe the work",
        )?;
        let flight = self.host.preflight(&self.root, true, true)?;
        if flight.get("mode").is_some_and(|mode| mode == "BLOCKED") {
            return Ok(versioned(with(&flight, [("status", "BLOCKED".into())])));
        }
        // A rules-only project is refused by name, and not told to adopt what it chose not
        // to have.
        self.host.requires(&flight)?;
        let plane = &mut self.plane()?;
        if job.action == "derive" {
            return Ok(versioned(start::derive(plane, &job.request)?));
        }
        let options = start::Options {
            agent: &job.agent,
            capabilities: &job.capabilities,
            claim: !job.no_claim,
            flight: Some(flight),
        };
        let result = start::start(plane, &job.request, options)?;
        if let (Some(path), true) = (&job.session_out, flag(&result, "session")) {
            write_session(path, text(&result, "session")?)?;
        }
        Ok(versioned(result))
    }

    /// `main`: the text to print for the answer of [`Shell::run`], without its last line end.
    pub fn render(&self, command: &Command, result: &Record, json: bool) -> Result<String> {
        if json {
            return Ok(encode(&Value::Object(result.clone())));
        }
        let data = || {
            let data = field(result, "data")?.as_object();
            data.ok_or_else(|| crate::record::malformed("data"))
        };
        match command {
            Command::Assurance(asked)
                if matches!(asked.action.as_str(), "status" | "debt" | "explain") =>
            {
                render_assurance(&asked.action, data()?)
            }
            Command::Work(job) if job.action == "start" => {
                let data = data()?;
                if data.contains_key("requirements") {
                    self.host.render_preflight(data)
                } else {
                    start::render(data)
                }
            }
            Command::Preflight { .. } => self.host.render_preflight(data()?),
            Command::Status => render_status(data()?),
            _ => Ok(dumps_indented(&Value::Object(result.clone()))),
        }
    }
}

/// The exit code that goes with an answer: 1 for `FAIL`, 2 for `BLOCKED` or `ERROR`.
pub fn exit_code(result: &Record) -> u8 {
    let data = result.get("data").and_then(Value::as_object);
    match data.and_then(|data| data.get("status")?.as_str()) {
        Some("FAIL") => 1,
        Some("BLOCKED" | "ERROR") => 2,
        _ => 0,
    }
}

/// What `main` prints for a refusal or a failure, always as JSON; the exit code is 2.
pub fn refusal(error: &StoreError) -> Record {
    let (code, message) = match error {
        StoreError::Control(refusal) => (refusal.code, refusal.message.clone()),
        other => ("OPERATION_FAILED", other.to_string()),
    };
    record([
        ("api_version", API_VERSION.into()),
        ("status", "ERROR".into()),
        ("code", code.into()),
        ("message", message.into()),
    ])
}

fn work_command(plane: &mut Plane, job: &Work) -> Result<Record> {
    let action = job.action.as_str();
    if action == "next" {
        return Ok(plain(work::next_ready(plane)?.map(Value::Object)));
    }
    if !matches!(
        action,
        "checkpoint" | "verify" | "finish" | "widen" | "prove"
    ) {
        return Err(unknown("work", action));
    }
    let task = job.task.as_deref().unwrap_or_default();
    require(
        !task.is_empty(),
        "TASK_REQUIRED",
        "Name the task with --task",
    )?;
    let session = read_session(job.session_file.as_deref())?;
    Ok(plain(match action {
        "verify" => work::verify(plane, task, &session)?,
        "widen" => work::widen(plane, task, &session, &job.paths, &job.why)?,
        "prove" => {
            let tests = points::pairs(&job.points)?;
            points::prove(plane, task, &session, &tests, &job.untested, &job.why)?
        }
        "finish" => work::finish(plane, task, &session, &job.summary)?,
        _ => {
            // An empty text is no action, and the measured one is taken.
            let next = job.next_action.as_deref().filter(|next| !next.is_empty());
            work::checkpoint(plane, task, &session, &job.reason, &job.summary, next)?
        }
    }))
}

fn task_command(plane: &mut Plane, task: &Task) -> Result<Record> {
    let (action, identifier) = (task.action.as_str(), task.identifier.as_deref());
    let operation = match (action, identifier) {
        ("list", _) => return call(plane, "task_list", &Record::new(), true),
        ("ready", None) => return call(plane, "get_ready_tasks", &Record::new(), true),
        ("create", _) => {
            let data = record([("contract", read_input(task.input.as_deref())?.into())]);
            return call(plane, "task_create", &data, true);
        }
        ("ready", _) => "task_ready",
        ("claim", _) => "claim_task",
        ("context", _) => "get_context",
        ("checkpoint", _) => "checkpoint_task",
        ("resume", _) => "resume_task",
        ("release" | "block", _) => "release_task",
        ("verify", _) => "record_evidence",
        ("complete", _) => "complete_task",
        ("heartbeat", _) => "heartbeat",
        (other, _) => return Err(unknown("task", other)),
    };
    let mut data = record([("task_id", identifier.into())]);
    if !matches!(action, "ready" | "context") {
        let session = read_session(task.session_file.as_deref())?;
        data.insert("session".into(), session.into());
    }
    match action {
        "checkpoint" => {
            data.insert("data".into(), read_input(task.input.as_deref())?.into());
        }
        "block" => {
            data.insert("blocker".into(), task.reason.clone().into());
        }
        "context" | "resume" => {
            data.insert("budget".into(), task.budget.into());
        }
        _ => {}
    }
    call(plane, operation, &data, true)
}

fn agent_command(plane: &mut Plane, agent: &Agent) -> Result<Record> {
    let session_file = agent.session_file.as_deref();
    match agent.action.as_str() {
        "status" => Ok(plain(plane.status()?["agents"].clone())),
        "heartbeat" => {
            let data = record([
                ("task_id", agent.task.clone().into()),
                ("session", read_session(session_file)?.into()),
            ]);
            call(plane, "heartbeat", &data, true)
        }
        "join" => {
            let capabilities: Vec<String> =
                agent.capabilities.split(',').map(str::to_owned).collect();
            Ok(plain(join(
                plane,
                &agent.name,
                &capabilities,
                session_file,
            )?))
        }
        other => Err(unknown("agent", other)),
    }
}

/// `assurance_command`.
pub fn assurance_command(plane: &mut Plane, asked: &Assurance) -> Result<Record> {
    let given = |key: &str| record([(key, asked.identifier.clone().into())]);
    let (name, data) = match asked.action.as_str() {
        "plan" if asked.compile => ("assurance_compile", given("task_id")),
        "plan" => ("assurance_plan", given("task_id")),
        "verify" => {
            let session = read_session(asked.session_file.as_deref())?;
            let data = with(&given("task_id"), [("session", session.into())]);
            ("assurance_verify", data)
        }
        action @ ("status" | "debt") => {
            let name = match action {
                "status" => "assurance_status",
                _ => "assurance_debt",
            };
            let named = asked.identifier.as_ref().is_some_and(|id| !id.is_empty());
            let data = if named {
                given("task_id")
            } else {
                Record::new()
            };
            (name, data)
        }
        "explain" => ("assurance_explain", given("obligation_id")),
        "registry" => ("assurance_registry", Record::new()),
        "integrity" => ("assurance_integrity", Record::new()),
        "waive" => {
            let ask = "A waiver needs --reason and --authorization";
            let reason = known_reason(asked.reason.as_ref(), "DECISION_REQUIRED", ask)?;
            let by = known_reason(asked.authorization.as_ref(), "DECISION_REQUIRED", ask)?;
            let data = with(
                &given("obligation_id"),
                [("reason", reason.into()), ("authorization", by.into())],
            );
            ("assurance_waive", data)
        }
        "resolve" => {
            let ask = "Record --decision";
            let decision = known_reason(asked.decision.as_ref(), "DECISION_REQUIRED", ask)?;
            let data = with(
                &given("obligation_id"),
                [
                    ("decision", decision.into()),
                    ("accepted", (!asked.rejected).into()),
                ],
            );
            ("assurance_resolve_human", data)
        }
        "migrate" => {
            let data = record([("dry_run", asked.dry_run.into())]);
            ("assurance_migrate", data)
        }
        "rollback" => {
            let ask = "Rollback requires --reason";
            let reason = known_reason(asked.reason.as_ref(), "REASON_REQUIRED", ask)?;
            let data = with(&given("identifier"), [("reason", reason.into())]);
            ("assurance_rollback", data)
        }
        other => return Err(unknown("assurance", other)),
    };
    // v2 asks for the reading operations as a worker, and none of them is the owner's.
    call(plane, name, &data, true)
}

fn counts(data: &Record, width: usize) -> Result<Vec<String>> {
    let counts = field(data, "counts")?.as_object().into_iter().flatten();
    let mut counts: Vec<(&String, &Value)> = counts.collect();
    counts.sort_by_key(|(state, _)| *state);
    let line = |(state, count): (&String, &Value)| format!("  {state:<width$} {}", py_str(count));
    Ok(counts.into_iter().map(line).collect())
}

/// `render_assurance`: the plain reading of `status`, `debt` and `explain`.
pub fn render_assurance(action: &str, data: &Record) -> Result<String> {
    let mut lines = Vec::new();
    if action == "explain" && data.contains_key("headline") {
        let required = py_str(field(data, "required")?);
        lines.push(text(data, "headline")?.to_owned());
        lines.push(format!("{required} mandatory proof obligations."));
        lines.extend(counts(data, 16)?);
        for item in list(data, "outstanding")? {
            let said = |key: &str| py_str(&item[key]);
            lines.push(String::new());
            lines.push(format!("{}:", said("status")));
            lines.push(format!("  {}", said("obligation_id")));
            lines.push(format!("  {}", said("claim")));
            lines.push(format!("  Reason: {}", said("reason")));
            for evidence in ["current_evidence", "stale_evidence"] {
                let known = item[evidence].as_array().into_iter().flatten();
                lines.extend(known.map(|id| format!("  Evidence: {}", py_str(id))));
            }
        }
        let next = list(data, "required_next_actions")?;
        if !next.is_empty() {
            lines.extend([String::new(), "Required next actions:".into()]);
            let numbered = next.iter().enumerate();
            lines.extend(numbered.map(|(at, action)| format!("  {}. {}", at + 1, py_str(action))));
        }
        return Ok(lines.join("\n"));
    }
    if action == "explain" {
        let obligation = field(data, "obligation")?;
        lines.push(py_str(&obligation["id"]));
        lines.push("Claim:".into());
        lines.push(format!("  {}", py_str(field(data, "claim")?)));
        lines.push("Origin:".into());
        lines.push(format!("  {}", py_str(field(data, "required_because")?)));
        lines.push("Affected by:".into());
        let mut paths = texts(data, "affected_paths")?;
        if paths.is_empty() {
            paths.push("(declared task scope)".into());
        }
        lines.extend(paths.iter().map(|path| format!("  {path}")));
        lines.push("Evidence:".into());
        let evidence = list(data, "evidence")?;
        for one in evidence {
            let said = |key: &str| py_str(&one[key]);
            lines.push(format!(
                "  {} {} {} ({}, {})",
                said("id"),
                said("result"),
                said("currency"),
                said("kind"),
                said("evidence_class")
            ));
        }
        if evidence.is_empty() {
            lines.push("  none recorded".into());
        }
        lines.push("Current state:".into());
        let (status, reason) = (field(data, "status")?, field(data, "reason")?);
        lines.push(format!("  {} - {}", py_str(status), py_str(reason)));
        let request = field(data, "human_request")?;
        if truthy(request) {
            lines.push("Human resolution:".into());
            lines.push(format!("  {}", py_str(&request["resolve_with"])));
        }
        return Ok(lines.join("\n"));
    }
    for report in list(data, "tasks")? {
        let report = report
            .as_object()
            .ok_or_else(|| crate::record::malformed("tasks"))?;
        let said = |key: &str| Ok::<_, StoreError>(py_str(field(report, key)?));
        lines.push(format!("{} ASSURANCE", said("task_id")?));
        lines.push(format!("  Required obligations {}", said("required")?));
        lines.extend(counts(report, 22)?);
        lines.push(format!("  Proof debt           {}", said("proof_debt")?));
        if action == "status" {
            let decision = &field(report, "decision")?["decision"];
            lines.push(format!("  Decision             {}", py_str(decision)));
        }
        let outstanding = report.get("outstanding").and_then(Value::as_array);
        for item in outstanding.into_iter().flatten() {
            let said = |key: &str| py_str(&item[key]);
            lines.push(format!(
                "  - {} {}: {}",
                said("obligation_id"),
                said("status"),
                said("claim")
            ));
        }
    }
    if lines.is_empty() {
        lines.push("No assurance plan has been compiled yet".into());
    }
    Ok(lines.join("\n"))
}

fn render_status(data: &Record) -> Result<String> {
    let said = |key: &str, inner: &str| Ok::<_, StoreError>(py_str(&field(data, key)?[inner]));
    let mut lines = vec![
        format!("Project: {}", said("project", "name")?),
        format!(
            "Knowledge revision: {}",
            py_str(field(data, "knowledge_version")?)
        ),
    ];
    let counts = field(data, "task_counts")?.as_object();
    let counts = counts.into_iter().flatten();
    lines.extend(counts.map(|(state, count)| format!("{state}: {}", py_str(count))));
    lines.push(format!("Stale knowledge: {}", said("knowledge", "stale")?));
    lines.push(format!("Audit: {}", said("audit", "status")?));
    Ok(lines.join("\n"))
}
