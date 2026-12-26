//! `plane.py`: the services shared by the command line and MCP. Tasks, sessions, leases,
//! checkpoints and the context an agent resumes from.

use crate::assurance::service;
use crate::contract::task_contract;
use crate::gate::run_gate;
use crate::host::Host;
use crate::measure::{fingerprint, git, is_link, line_counts, link_fingerprint, resolve_loosely};
use crate::record::{field, flag, integer, list, malformed, record, text, texts, version, with};
use crate::verification::{self, Gate, artifact, invalidate, proof_current};
use crate::{intelligence, knowledge};
use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::evidence::Artifact;
use adk_assurance::json::{digest, encode, object, py_blank, py_number_cmp, sha256_hex, truthy};
use adk_assurance::paths::in_scope;
use adk_assurance::readiness::{ReadinessFacts, Requirement};
use adk_assurance::secrets::safe_data;
use adk_assurance::transitions::{self, TaskState};
use adk_assurance_store::{Clock, Ids, Record, Result, Store};
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How long a claim lasts for work that says nothing.
pub(crate) const LEASE_SECONDS: i64 = 300;

/// Where the project and its control state are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Env {
    pub root: PathBuf,
    /// `<root>/.agentic/control`.
    pub directory: PathBuf,
}

impl Env {
    /// `state_dir`: the control state is never reached through a link.
    pub fn new(root: &Path) -> Result<Env> {
        let root = resolve_loosely(root)?;
        let directory = root.join(".agentic").join("control");
        for path in [&root.join(".agentic"), &directory] {
            require(
                !is_link(path),
                "INVALID_PATH",
                "Control state cannot follow symlinks",
            )?;
        }
        Ok(Env { root, directory })
    }
}

/// `secrets.token_urlsafe(32)`.
pub type Tokens = Box<dyn FnMut() -> std::io::Result<String> + Send>;

fn token_urlsafe() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    Ok(base64_urlsafe(&bytes))
}

/// `base64.urlsafe_b64encode` without the padding.
fn base64_urlsafe(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut token = String::with_capacity(43);
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .chain([&0, &0])
            .take(3)
            .fold(0u32, |group, byte| (group << 8) | u32::from(*byte));
        for index in 0..=chunk.len() {
            let sextet = (group >> (18 - 6 * index)) & 63;
            token.push(char::from(ALPHABET[sextet as usize]));
        }
    }
    token
}

pub struct Plane {
    pub env: Env,
    pub store: Store,
    /// How verifiers are run; `gate::run_gate` unless a test replaces it.
    pub gate: Box<Gate>,
    /// The parts of the kit that other crates have; without them `api::HOSTED` is refused.
    pub host: Option<Arc<dyn Host>>,
    tokens: Tokens,
}

/// `Plane.policy`.
pub fn policy(store: &Store) -> Result<Record> {
    store
        .list("policy")?
        .into_iter()
        .next()
        .ok_or_else(|| malformed("policy"))
}

fn state(task: &Record) -> Result<TaskState> {
    TaskState::parse(text(task, "state")?).ok_or_else(|| malformed("task state"))
}

/// `Plane.workspace_root`: the tree a task works in.
pub fn workspace_root(env: &Env, store: &Store, task: &Record) -> Result<PathBuf> {
    let merged = task
        .get("integration")
        .and_then(Value::as_object)
        .is_some_and(|integration| flag(integration, "merge_performed"));
    if (text(task, "state")? == "COMPLETED" && merged) || !flag(task, "workspace_id") {
        return Ok(env.root.clone());
    }
    let workspace = store.get(text(task, "workspace_id")?, Some("workspace"))?;
    if text(&workspace, "status")? == "REMOVED" && merged {
        return Ok(env.root.clone());
    }
    let path = PathBuf::from(text(&workspace, "path")?);
    let parent = env.directory.join("worktrees");
    require(
        path.parent() == Some(parent.as_path())
            && path.is_dir()
            && !is_link(&path)
            && !is_link(&parent),
        "WORKSPACE_LOST",
        "Task workspace is missing; checkpoint retained",
    )?;
    Ok(path)
}

fn commands(value: &Value) -> Option<Vec<String>> {
    value
        .as_array()?
        .iter()
        .map(|word| word.as_str().map(str::to_owned))
        .collect()
}

/// `Plane.readiness`.
pub fn readiness(env: &Env, store: &Store, task_id: &str) -> Result<Record> {
    let task = store.get(task_id, Some("task"))?;
    let mut facts = ReadinessFacts::default();
    for id in texts(&task, "dependencies")? {
        let current = proof_current(env, store, &store.get(&id, Some("task"))?)?;
        facts.dependencies.push((id, current));
    }
    let requirements = texts(&task, "requirements")?;
    for id in &requirements {
        let entity = store.get(id, Some("entity"))?;
        facts.requirements.push(Requirement {
            id: id.clone(),
            lifecycle: text(&entity, "lifecycle")?.to_owned(),
            stale: flag(&entity, "stale"),
        });
    }
    facts.allowed_commands = list(&policy(store)?, "allowed_commands")?
        .iter()
        .filter_map(commands)
        .collect();
    for verifier in list(&task, "verification")? {
        let command = verifier.get("command").and_then(commands);
        facts
            .verifier_commands
            .push(command.ok_or_else(|| malformed("verifier command"))?);
    }
    for claim in store.list("claim")? {
        let about = field(&claim, "subject")?.as_str().unwrap_or_default();
        if requirements.iter().any(|id| id == about)
            && text(&claim, "disposition")? == "CONFLICTING"
        {
            facts
                .conflicting_claims
                .push(text(&claim, "id")?.to_owned());
        }
    }
    facts.blocker = task.get("blocker").cloned();
    let snapshot = intelligence::snapshot(&env.root, task_id);
    facts.normative_constraints = intelligence::normative(&snapshot);
    facts.intelligence_reasons = snapshot.reasons;
    facts.acceptance = texts(&task, "acceptance")?;
    facts.has_assumptions = flag(&task, "assumptions");
    let answer = adk_assurance::readiness::readiness(&facts);
    Ok(record([
        ("task_id", task_id.into()),
        ("status", answer.status.as_str().into()),
        ("reasons", answer.reasons.into()),
        (
            "assumptions",
            task.get("assumptions")
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new())),
        ),
    ]))
}

fn blocked(env: &Env, store: &Store, task_id: &str) -> Result<bool> {
    Ok(readiness(env, store, task_id)?["status"] == "BLOCKED")
}

/// `workspaces.parallel_safety`.
pub fn parallel_safety(left: &Record, right: &Record) -> Result<Record> {
    let mut overlap: Vec<Value> = Vec::new();
    for a in texts(left, "scope")? {
        for b in texts(right, "scope")? {
            let (one, other) = (std::slice::from_ref(&a), std::slice::from_ref(&b));
            if a == "." || in_scope(&a, other) || in_scope(&b, one) {
                overlap.push(vec![a.clone(), b].into());
            }
        }
    }
    let boundaries: BTreeSet<String> = texts(left, "boundaries")?.into_iter().collect();
    let others: BTreeSet<String> = texts(right, "boundaries")?.into_iter().collect();
    let shared: Vec<String> = boundaries.intersection(&others).cloned().collect();
    let mut review = false;
    for side in [left, right] {
        review = review || matches!(text(side, "risk")?, "HIGH" | "CRITICAL");
    }
    let status = if !overlap.is_empty() {
        "CONFLICTING"
    } else if !shared.is_empty() {
        "SERIALIZE"
    } else if review {
        "PARALLEL_WITH_REVIEW"
    } else {
        "SAFE_PARALLEL"
    };
    Ok(record([
        ("status", status.into()),
        ("path_overlap", overlap.into()),
        ("shared_boundaries", shared.into()),
    ]))
}

/// The time a stored `time.time()` holds.
fn moment(record: &Record, key: &str) -> Result<f64> {
    field(record, key)?.as_f64().ok_or_else(|| malformed(key))
}

/// `Plane._expire`: leases past their time are closed and their tasks offered again,
/// except while a verifier is still inside its own deadline.
fn expire(store: &mut Store) -> Result<()> {
    for lease in store.list("lease")? {
        if text(&lease, "state")? != "ACTIVE" || moment(&lease, "expires_at")? > store.now() {
            continue;
        }
        let task = store.get(text(&lease, "task_id")?, Some("task"))?;
        let deadline = task
            .get("active_run_deadline")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if flag(&task, "active_run") && deadline > store.now() {
            continue;
        }
        store.put(
            "lease",
            &with(&lease, [("state", "EXPIRED".into())]),
            Some(version(&lease)?),
            "local",
        )?;
        if matches!(
            text(&task, "state")?,
            "CLAIMED" | "RUNNING" | "VERIFYING" | "FAILED"
        ) {
            store.put(
                "task",
                &with(
                    &task,
                    [("state", "READY".into()), ("active_run", Value::Null)],
                ),
                Some(version(&task)?),
                "local",
            )?;
        }
    }
    Ok(())
}

/// `secrets.compare_digest`: equal time for equal lengths.
fn same_digest(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

/// `Plane.authenticate`.
pub fn authenticate(store: &Store, session: &str) -> Result<Record> {
    let hashed = sha256_hex(session.as_bytes());
    for agent in store.list("agent")? {
        if same_digest(text(&agent, "session_hash")?, &hashed) {
            return Ok(agent);
        }
    }
    Err(ControlError::new("UNAUTHORIZED", "Unknown agent session").into())
}

/// `Plane.owned`: the task and the one active lease this session holds on it.
pub fn owned(store: &mut Store, task_id: &str, session: &str) -> Result<(Record, Record)> {
    let agent = authenticate(store, session)?;
    let now = store.now();
    let mut held = Vec::new();
    for lease in store.list("lease")? {
        if text(&lease, "task_id")? == task_id
            && lease["agent_id"] == agent["id"]
            && text(&lease, "state")? == "ACTIVE"
            && moment(&lease, "expires_at")? > now
        {
            held.push(lease);
        }
    }
    require(
        held.len() == 1,
        "LEASE_LOST",
        "No active lease owned by this agent",
    )?;
    let lease = held.remove(0);
    Ok((store.get(task_id, Some("task"))?, lease))
}

fn lease_lifetime(store: &Store, seconds: i64) -> Result<()> {
    let limit = integer(&policy(store)?, "max_lease_seconds")?;
    require(
        0 < seconds && seconds <= limit,
        "INVALID_LEASE",
        "Invalid lease lifetime",
    )?;
    Ok(())
}

/// Python's `max(items, key=...)`: the first of the largest.
pub(crate) fn latest(records: Vec<Record>, key: impl Fn(&Record) -> Value) -> Option<Record> {
    records.into_iter().reduce(|best, item| {
        if py_number_cmp(&key(&item), &key(&best)) == Ordering::Greater {
            item
        } else {
            best
        }
    })
}

pub(crate) fn of_task(store: &Store, kind: &str, task_id: &str) -> Result<Vec<Record>> {
    let mut records = store.list(kind)?;
    records.retain(|item| item.get("task_id").and_then(Value::as_str) == Some(task_id));
    Ok(records)
}

/// The most bytes a context may be asked for.
pub const MAX_CONTEXT_BYTES: i64 = 1_000_000;

/// What a task record keeps for ADK's own comparisons, and no reader needs.
pub(crate) const MEASURED: [&str; 4] = [
    "initial_files",
    "initial_links",
    "initial_line_counts",
    "integration",
];

/// Whether a line of a task's context is one `work start` writes to say what it derived the
/// task from, and not a reference to knowledge that has to exist.
pub(crate) fn is_note(reference: &str) -> bool {
    ["request digest ", "acceptance from "]
        .iter()
        .any(|note| reference.starts_with(note))
}

const CAPABILITIES: [&str; 10] = [
    "code",
    "terminal",
    "frontend",
    "backend",
    "database",
    "security",
    "testing",
    "documentation",
    "browser",
    "code_editing",
];

const CHECKPOINT_FIELDS: [&str; 11] = [
    "completed_work",
    "modified_files",
    "commands_run",
    "tests_run",
    "test_results",
    "failures",
    "discoveries",
    "assumptions",
    "pending_issues",
    "current_hypothesis",
    "next_action",
];

/// `Plane.audit_plan`: what a plan covers, without storing it.
pub fn audit_plan(plan: &Record) -> Record {
    let dimensions: Record = [
        "objective",
        "scope",
        "out_of_scope",
        "acceptance",
        "dependencies",
        "boundaries",
        "context",
        "verification",
        "required_evidence",
        "rollback",
        "definition_of_done",
        "risk",
        "budget",
    ]
    .into_iter()
    .map(|key| {
        let may_be_empty = matches!(
            key,
            "out_of_scope" | "dependencies" | "boundaries" | "context"
        );
        let stated = may_be_empty && plan.get(key).is_some_and(Value::is_array);
        let covered = flag(plan, key) || stated;
        let answer = if covered { "COVERED" } else { "MISSING" };
        (key.to_owned(), answer.into())
    })
    .collect();
    let issue = task_contract(plan).err();
    let (status, next_action) = match issue {
        Some(_) => (
            "BLOCKED",
            "Resolve missing contract fields from project sources",
        ),
        None => ("READY", "Create task"),
    };
    let issues: Vec<Value> = issue
        .into_iter()
        .map(|issue| {
            object([
                ("code", issue.code.into()),
                ("message", issue.message.into()),
            ])
        })
        .collect();
    record([
        ("dimensions", dimensions.into()),
        ("issues", issues.into()),
        ("status", status.into()),
        (
            "ask_last",
            vec![
                "canonical knowledge",
                "source",
                "tests",
                "current docs",
                "history",
                "reversible convention",
                "experiment",
                "human decision",
            ]
            .into(),
        ),
        ("next_action", next_action.into()),
    ])
}

fn size(value: &Record) -> usize {
    encode(&Value::Object(value.clone())).len()
}

pub(crate) fn without(record: &Record, hidden: &[&str]) -> Record {
    record
        .iter()
        .filter(|(key, _)| !hidden.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

fn count(items: &[Record], test: impl Fn(&Record) -> bool) -> Value {
    items.iter().filter(|item| test(item)).count().into()
}

fn is(item: &Record, key: &str, value: &str) -> bool {
    item.get(key).and_then(Value::as_str) == Some(value)
}

impl Plane {
    /// `Plane(root)`: opens an adopted project.
    pub fn open(root: &Path) -> Result<Plane> {
        Self::open_with(root, None, None, None)
    }

    /// `Plane(root)` with an injected clock, identifier and session token source.
    pub fn open_with(
        root: &Path,
        clock: Option<Clock>,
        ids: Option<Ids>,
        tokens: Option<Tokens>,
    ) -> Result<Plane> {
        let env = Env::new(root)?;
        let store = Store::open_with(env.directory.join("state.db"), false, clock, ids)?;
        Ok(Plane {
            env,
            store,
            gate: Box::new(run_gate),
            host: None,
            tokens: tokens.unwrap_or_else(|| Box::new(token_urlsafe)),
        })
    }

    pub fn approve_command(&mut self, command: &[String]) -> Result<Record> {
        require(
            !command.is_empty() && command.iter().all(|word| !word.is_empty()),
            "INVALID_COMMAND",
            "Use argv",
        )?;
        let command = Value::from(command.to_vec());
        safe_data(&command)?;
        self.store.transaction(|store| {
            let policy = policy(store)?;
            let mut commands = list(&policy, "allowed_commands")?.to_vec();
            if !commands.contains(&command) {
                commands.push(command);
            }
            store.put(
                "policy",
                &with(&policy, [("allowed_commands", commands.into())]),
                Some(version(&policy)?),
                "local-human",
            )
        })
    }

    pub fn create_task(&mut self, contract: &Record) -> Result<Record> {
        task_contract(contract)?;
        for id in texts(contract, "requirements")? {
            let requirement = self.store.get(&id, Some("entity"))?;
            require(
                is(&requirement, "lifecycle", "ACTIVE") && !flag(&requirement, "stale"),
                "STALE_REQUIREMENT",
                "Task refers to inactive or stale knowledge",
            )?;
        }
        for id in texts(contract, "dependencies")? {
            self.store.get(&id, Some("task"))?;
        }
        self.store.transaction(|store| {
            let task = with(
                contract,
                [
                    ("state", "PLANNED".into()),
                    ("knowledge_version", store.knowledge_version()?.into()),
                    ("created_at", store.now().into()),
                    ("attempts", 0.into()),
                    ("blocker", Value::Null),
                    ("workspace_id", Value::Null),
                ],
            );
            store.put("task", &task, None, "local")
        })
    }

    pub fn readiness(&self, task_id: &str) -> Result<Record> {
        readiness(&self.env, &self.store, task_id)
    }

    pub fn ready(&mut self, task_id: &str) -> Result<Record> {
        let env = &self.env;
        self.store.transaction(|store| {
            let task = store.get(task_id, Some("task"))?;
            let from = state(&task)?;
            // The state is refused before readiness is measured, as in v2.
            transitions::ready(from, false)?;
            let next = transitions::ready(from, blocked(env, store, task_id)?)?;
            store.put(
                "task",
                &with(
                    &task,
                    [("state", next.as_str().into()), ("active_run", Value::Null)],
                ),
                Some(version(&task)?),
                "local",
            )
        })
    }

    pub fn resolve_blocker(&mut self, task_id: &str, decision: &str) -> Result<Record> {
        require(
            !py_blank(decision),
            "DECISION_REQUIRED",
            "Record the decision that resolves the blocker",
        )?;
        self.store.transaction(|store| {
            let task = store.get(task_id, Some("task"))?;
            require(
                is(&task, "state", "BLOCKED") && flag(&task, "blocker"),
                "NOT_BLOCKED",
                "Task has no human blocker",
            )?;
            store.put(
                "decision",
                &record([
                    ("task_id", task_id.into()),
                    ("question", task["blocker"].clone()),
                    ("decision", decision.into()),
                    ("state", "DECIDED".into()),
                    ("authority", "human".into()),
                ]),
                None,
                "local-owner",
            )?;
            store.put(
                "task",
                &with(&task, [("blocker", Value::Null)]),
                Some(version(&task)?),
                "local-owner",
            )
        })
    }

    pub fn transition(&mut self, task_id: &str, to: &str, reason: &str) -> Result<Record> {
        // Refused on its own terms before the task is read.
        transitions::dispose(TaskState::Planned, to, reason, false)?;
        self.store.transaction(|store| {
            let task = store.get(task_id, Some("task"))?;
            let next = transitions::dispose(state(&task)?, to, reason, flag(&task, "active_run"))?;
            for lease in of_task(store, "lease", task_id)? {
                if is(&lease, "state", "ACTIVE") {
                    store.put(
                        "lease",
                        &with(&lease, [("state", "REVOKED".into())]),
                        Some(version(&lease)?),
                        "local",
                    )?;
                }
            }
            store.put(
                "task",
                &with(
                    &task,
                    [
                        ("state", next.as_str().into()),
                        ("disposition_reason", reason.into()),
                    ],
                ),
                Some(version(&task)?),
                "local-owner",
            )
        })
    }

    /// `Plane.join`: the session token is returned once and only its hash is stored.
    pub fn join(&mut self, name: &str, capabilities: &[String]) -> Result<Record> {
        require(
            !py_blank(name)
                && !capabilities.is_empty()
                && capabilities
                    .iter()
                    .all(|one| CAPABILITIES.contains(&one.as_str())),
            "INVALID_AGENT",
            "Name and supported capabilities required",
        )?;
        let session = (self.tokens)()?;
        let agent = self.store.transaction(|store| {
            let agent = record([
                ("name", name.into()),
                ("capabilities", capabilities.to_vec().into()),
                ("session_hash", sha256_hex(session.as_bytes()).into()),
                ("joined_at", store.now().into()),
                ("heartbeat_at", store.now().into()),
                ("status", "ONLINE".into()),
            ]);
            store.put("agent", &agent, None, "local")
        })?;
        Ok(record([
            ("id", agent["id"].clone()),
            ("name", name.into()),
            ("session", session.into()),
        ]))
    }

    /// `Plane.claim`: one owner per task, and concurrent tasks only when isolated.
    pub fn claim(&mut self, task_id: &str, session: &str, seconds: i64) -> Result<Record> {
        let env = &self.env;
        let agent = authenticate(&self.store, session)?;
        lease_lifetime(&self.store, seconds)?;
        self.store.transaction(|store| {
            expire(store)?;
            let task = store.get(task_id, Some("task"))?;
            require(
                is(&task, "state", "READY") && !blocked(env, store, task_id)?,
                "NOT_READY",
                "Task is not available",
            )?;
            let offered = texts(&agent, "capabilities")?;
            let needed = match task.get("capabilities") {
                Some(_) => texts(&task, "capabilities")?,
                None => Vec::new(),
            };
            require(
                needed.iter().all(|one| offered.contains(one)),
                "CAPABILITY_MISMATCH",
                "Agent lacks task capabilities",
            )?;
            let mut active = store.list("lease")?;
            active.retain(|lease| is(lease, "state", "ACTIVE"));
            require(
                !active.iter().any(|lease| is(lease, "task_id", task_id)),
                "LEASE_CONFLICT",
                "Task already has an owner",
            )?;
            for lease in &active {
                let other = store.get(text(lease, "task_id")?, Some("task"))?;
                require(
                    flag(&task, "workspace_id")
                        && flag(&other, "workspace_id")
                        && parallel_safety(&task, &other)?["status"] == "SAFE_PARALLEL",
                    "PARALLEL_CONFLICT",
                    "Concurrent work requires isolated workspaces and disjoint contracts",
                )?;
            }
            let workspace = workspace_root(env, store, &task)?;
            // The baseline belongs to the first claim: a later one keeps it.
            let recorded = |key: &str| task.get(key).cloned();
            let complete = ["initial_files", "initial_links", "initial_line_counts"]
                .iter()
                .all(|key| task.contains_key(*key));
            let measured = if complete {
                Record::new()
            } else {
                fingerprint(&workspace, None)?
            };
            let links = match recorded("initial_links") {
                Some(links) => links,
                None => link_fingerprint(&workspace)?.into(),
            };
            let lines = match recorded("initial_line_counts") {
                Some(lines) => lines,
                None => line_counts(&workspace, measured.keys())?.into(),
            };
            let owner = text(&agent, "id")?;
            store.put(
                "task",
                &with(
                    &task,
                    [
                        ("state", "CLAIMED".into()),
                        (
                            "initial_files",
                            recorded("initial_files").unwrap_or_else(|| measured.into()),
                        ),
                        ("initial_links", links),
                        ("initial_line_counts", lines),
                    ],
                ),
                Some(version(&task)?),
                owner,
            )?;
            let lease = record([
                ("task_id", task_id.into()),
                ("agent_id", owner.into()),
                ("acquired_at", store.now().into()),
                ("heartbeat_at", store.now().into()),
                ("expires_at", (store.now() + seconds as f64).into()),
                ("state", "ACTIVE".into()),
            ]);
            store.put("lease", &lease, None, owner)
        })
    }

    pub fn heartbeat(&mut self, task_id: &str, session: &str, seconds: i64) -> Result<Record> {
        lease_lifetime(&self.store, seconds)?;
        self.store.transaction(|store| {
            let (_, lease) = owned(store, task_id, session)?;
            let agent = store.get(text(&lease, "agent_id")?, Some("agent"))?;
            let beat = with(&agent, [("heartbeat_at", store.now().into())]);
            store.put("agent", &beat, Some(version(&agent)?), "local")?;
            let extended = with(
                &lease,
                [
                    ("heartbeat_at", store.now().into()),
                    ("expires_at", (store.now() + seconds as f64).into()),
                ],
            );
            store.put("lease", &extended, Some(version(&lease)?), "local")
        })
    }

    /// The leases that ran out are closed, and their tasks can be claimed again.
    pub(crate) fn expire(&mut self) -> Result<()> {
        self.store.transaction(expire)
    }

    /// Work in progress keeps its claim. One that is about to run out is extended, and one
    /// that ran out goes back to the agent that had it, unless somebody else took the task
    /// since. What cannot be kept is left as it is, for the operation to refuse.
    pub(crate) fn keep(&mut self, task_id: &str, session: &str) -> Result<()> {
        let Ok(agent) = authenticate(&self.store, session) else {
            return Ok(());
        };
        self.expire()?;
        let last = latest(of_task(&self.store, "lease", task_id)?, |lease| {
            lease["acquired_at"].clone()
        });
        let Some(last) = last.filter(|lease| lease["agent_id"] == agent["id"]) else {
            return Ok(());
        };
        let left = moment(&last, "expires_at")? - self.store.now();
        let limit = integer(&policy(&self.store)?, "max_lease_seconds")?;
        let seconds = LEASE_SECONDS.min(limit);
        match text(&last, "state")? {
            "ACTIVE" if left < seconds as f64 / 2.0 => {
                self.heartbeat(task_id, session, seconds)?;
            }
            "EXPIRED" if self.store.get(task_id, None)?["state"] == "READY" => {
                self.claim(task_id, session, seconds)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub fn release(
        &mut self,
        task_id: &str,
        session: &str,
        blocker: Option<&str>,
    ) -> Result<Record> {
        self.store.transaction(|store| {
            let (task, lease) = owned(store, task_id, session)?;
            require(
                !flag(&task, "active_run"),
                "VERIFICATION_BUSY",
                "Wait for the active verifier before releasing ownership",
            )?;
            store.put(
                "lease",
                &with(&lease, [("state", "RELEASED".into())]),
                Some(version(&lease)?),
                "local",
            )?;
            let next = if blocker.is_some_and(|reason| !reason.is_empty()) {
                "BLOCKED"
            } else {
                "READY"
            };
            store.put(
                "task",
                &with(&task, [("state", next.into()), ("blocker", blocker.into())]),
                Some(version(&task)?),
                "local",
            )
        })
    }

    pub fn checkpoint(&mut self, task_id: &str, session: &str, data: &Record) -> Result<Record> {
        require(
            CHECKPOINT_FIELDS.iter().all(|key| data.contains_key(*key))
                && flag(data, "next_action"),
            "INVALID_CHECKPOINT",
            "Checkpoint lacks resumable context",
        )?;
        safe_data(&Value::Object(data.clone()))?;
        let env = &self.env;
        self.store.transaction(|store| {
            let (task, lease) = owned(store, task_id, session)?;
            let workspace = workspace_root(env, store, &task)?;
            let evidence: Vec<Value> = of_task(store, "evidence", task_id)?
                .iter()
                .map(|evidence| evidence["id"].clone())
                .collect();
            let payload = with(
                data,
                [
                    ("task_id", task_id.into()),
                    ("agent_id", lease["agent_id"].clone()),
                    ("objective", field(&task, "objective")?.clone()),
                    ("execution_phase", task["state"].clone()),
                    (
                        "branch",
                        git(&workspace, &["branch", "--show-current"])?.into(),
                    ),
                    ("workspace", workspace.to_string_lossy().into_owned().into()),
                    ("commit", git(&workspace, &["rev-parse", "HEAD"])?.into()),
                    ("knowledge_version", store.knowledge_version()?.into()),
                    (
                        "fingerprint",
                        digest(&fingerprint(&workspace, None)?.into()).into(),
                    ),
                    ("evidence_refs", evidence.into()),
                    ("timestamp", store.now().into()),
                ],
            );
            let payload = Value::Object(payload);
            let hash = digest(&payload);
            store.put(
                "checkpoint",
                &record([
                    ("task_id", task_id.into()),
                    ("payload", payload),
                    ("content_hash", hash.into()),
                ]),
                None,
                "local",
            )
        })
    }

    /// `Plane.context`: everything a task cannot be worked on without, whole or refused,
    /// then as much of its own source index as the budget allows.
    pub fn context(&self, task_id: &str, budget: i64) -> Result<Record> {
        let store = &self.store;
        let task = store.get(task_id, Some("task"))?;
        let checkpoint = self.last_checkpoint(task_id)?;
        let requirements = texts(&task, "requirements")?
            .iter()
            .map(|id| store.get(id, Some("entity")))
            .collect::<Result<Vec<_>>>()?;
        let current = |entity: &Record| is(entity, "lifecycle", "ACTIVE") && !flag(entity, "stale");
        let mut active = store.list("entity")?;
        active.retain(|entity| current(entity));
        let mut references: Vec<Value> = Vec::new();
        for reference in texts(&task, "context")? {
            let before = references.len();
            references.extend(
                active
                    .iter()
                    .filter(|e| is(e, "id", &reference) || is(e, "source_ref", &reference))
                    .cloned()
                    .map(Value::Object),
            );
            require(
                references.len() > before || is_note(&reference),
                "MISSING_CONTEXT",
                &format!("Required context is missing or stale: {reference}"),
            )?;
        }
        let protected: Vec<Record> = active
            .iter()
            .filter(|e| {
                (is(e, "graph", "decision") || is(e, "graph", "architecture"))
                    && (is(e, "authority", "human") || is(e, "authority", "contract"))
            })
            .cloned()
            .collect();
        let failures = self.current_failures(task_id)?;
        require(
            requirements.iter().all(current),
            "STALE_CONTEXT",
            "Required knowledge is not current",
        )?;
        let integration = match task.get("integration").filter(|value| truthy(value)) {
            Some(Value::Object(integration)) => without(integration, &["merged_files"]),
            _ => Record::new(),
        };
        let mut mandatory = record([
            ("task", without(&task, &MEASURED).into()),
            ("integration", integration.into()),
            ("requirements", requirements.into()),
            ("required_context", references.into()),
            ("protected_decisions", protected.into()),
            ("decisions", of_task(store, "decision", task_id)?.into()),
            ("checkpoint", checkpoint.map_or(Value::Null, Value::Object)),
            ("policy", policy(store)?.into()),
            ("current_failures", failures.into()),
        ]);
        let snapshot = intelligence::snapshot(&self.env.root, task_id);
        if snapshot.is_present() {
            mandatory.insert("intelligence".into(), snapshot.to_json());
        }
        let needed = size(&mandatory);
        let limit = usize::try_from(budget).unwrap_or(0);
        require(
            needed <= limit && budget <= MAX_CONTEXT_BYTES,
            "CONTEXT_BUDGET",
            &format!("Mandatory context needs {needed} bytes; never truncate it"),
        )?;
        let scope = texts(&task, "scope")?;
        let mut used = needed;
        let mut sources: Vec<Value> = Vec::new();
        for entity in active {
            if is(&entity, "graph", "code") && in_scope(text(&entity, "source_ref")?, &scope) {
                let more = size(&entity);
                if used + more <= limit {
                    used += more;
                    sources.push(entity.into());
                }
            }
        }
        Ok(record([
            ("mandatory", mandatory.into()),
            ("sources", sources.into()),
            (
                "audit",
                object([
                    ("bytes", used.into()),
                    ("budget_bytes", budget.into()),
                    ("estimated_tokens", used.div_ceil(4).into()),
                    ("mandatory_bytes", needed.into()),
                    ("estimate_only", true.into()),
                ]),
            ),
            ("source_confirmation_required", true.into()),
        ]))
    }

    /// The latest checkpoint of a task, refused when its content was changed.
    pub(crate) fn last_checkpoint(&self, task_id: &str) -> Result<Option<Record>> {
        let checkpoints = of_task(&self.store, "checkpoint", task_id)?;
        let checkpoint = latest(checkpoints, |checkpoint| {
            checkpoint["payload"]["timestamp"].clone()
        });
        if let Some(checkpoint) = &checkpoint {
            require(
                digest(field(checkpoint, "payload")?) == text(checkpoint, "content_hash")?,
                "CHECKPOINT_CORRUPT",
                "Checkpoint content does not match its hash",
            )?;
        }
        Ok(checkpoint)
    }

    /// The latest record of each verifier that did not pass, with its untampered output.
    pub(crate) fn current_failures(&self, task_id: &str) -> Result<Vec<Value>> {
        let mut history = of_task(&self.store, "evidence", task_id)?;
        history.sort_by(|a, b| {
            py_number_cmp(
                a.get("finished_at").unwrap_or(&Value::Null),
                b.get("finished_at").unwrap_or(&Value::Null),
            )
        });
        // A verifier keeps the place of its first record and the content of its last.
        let mut current = Record::new();
        for evidence in history {
            current.insert(text(&evidence, "verifier")?.to_owned(), evidence.into());
        }
        let mut failures = Vec::new();
        for (_, evidence) in current {
            if evidence["result"] == "PASS" {
                continue;
            }
            let id = evidence["id"].as_str().unwrap_or_default();
            let recorded = evidence["artifact_hash"].as_str();
            let output = match artifact(&self.env, id)? {
                Artifact::Present(bytes) if Some(sha256_hex(&bytes).as_str()) == recorded => bytes,
                _ => {
                    return Err(ControlError::new(
                        "EVIDENCE_CORRUPT",
                        "Failure output was changed or removed",
                    )
                    .into());
                }
            };
            let output: Value = serde_json::from_slice(&output)?;
            failures.push(object([("evidence", evidence), ("output", output)]));
        }
        Ok(failures)
    }

    pub fn resume(&mut self, task_id: &str, session: &str, budget: i64) -> Result<Record> {
        let (task, _) = owned(&mut self.store, task_id, session)?;
        let context = self.context(task_id, budget)?;
        let workspace = workspace_root(&self.env, &self.store, &task)?;
        let checkpoint = &context["mandatory"]["checkpoint"];
        let changed = !checkpoint.is_null()
            && checkpoint["payload"]["fingerprint"]
                != digest(&fingerprint(&workspace, None)?.into()).as_str();
        Ok(with(
            &context,
            [
                ("baseline_changed", changed.into()),
                ("workspace", workspace.to_string_lossy().into_owned().into()),
            ],
        ))
    }

    pub fn invalidate(&mut self) -> Result<Record> {
        invalidate(&self.env, &mut self.store)
    }

    pub fn completion_proof(&self, task_id: &str) -> Result<Vec<String>> {
        let task = self.store.get(task_id, Some("task"))?;
        verification::completion_proof(&self.env, &self.store, &task)
    }

    /// `verification.verify`: every declared verifier, or only the ones in `specs`.
    pub fn verify(
        &mut self,
        task_id: &str,
        session: &str,
        specs: Option<&BTreeSet<String>>,
    ) -> Result<Record> {
        let (store, gate) = (&mut self.store, self.gate.as_mut());
        verification::verify(&self.env, store, gate, task_id, session, specs)
    }

    /// `service.verify`: what the outstanding obligations need, going deeper if they do.
    pub fn assure(&mut self, task_id: &str, session: &str, rounds: i64) -> Result<Record> {
        let (store, gate) = (&mut self.store, self.gate.as_mut());
        service::verify(&self.env, store, gate, task_id, session, rounds)
    }

    pub fn complete(&mut self, task_id: &str, session: &str) -> Result<Record> {
        let host = self.host.as_deref();
        verification::complete(&self.env, &mut self.store, host, task_id, session)
    }

    pub fn record_claim(&mut self, data: &Record) -> Result<Record> {
        knowledge::claim(&self.env, &mut self.store, data)
    }

    /// The `get_ready_tasks` operation of `api.call`.
    pub fn ready_tasks(&mut self) -> Result<Vec<Record>> {
        self.invalidate()?;
        let mut available = Vec::new();
        for task in self.store.list("task")? {
            if is(&task, "state", "READY") && !blocked(&self.env, &self.store, text(&task, "id")?)?
            {
                available.push(task);
            }
        }
        Ok(available)
    }

    pub fn status(&mut self) -> Result<Record> {
        self.invalidate()?;
        self.store.transaction(expire)?;
        let store = &self.store;
        let tasks = store.list("task")?;
        let entities = store.list("entity")?;
        let evidence = store.list("evidence")?;
        let claims = store.list("claim")?;
        let active = |entity: &Record| is(entity, "lifecycle", "ACTIVE");
        let requirements: Vec<Record> = entities
            .iter()
            .filter(|entity| is(entity, "graph", "requirement") && active(entity))
            .cloned()
            .collect();
        let mut verified = BTreeSet::new();
        let mut counts: BTreeMap<String, u64> = BTreeMap::new();
        for task in &tasks {
            *counts.entry(text(task, "state")?.to_owned()).or_default() += 1;
            if is(task, "state", "COMPLETED") {
                verified.extend(texts(task, "requirements")?);
            }
        }
        let counts: Record = counts.into_iter().map(|(k, v)| (k, v.into())).collect();
        let agents: Vec<Record> = store
            .list("agent")?
            .iter()
            .map(|agent| without(agent, &["session_hash"]))
            .collect();
        let evolution: Vec<Record> = entities
            .iter()
            .filter(|entity| !active(entity) || is(entity, "graph", "evolution"))
            .cloned()
            .collect();
        let mut decisions: Vec<Record> = entities
            .iter()
            .filter(|entity| is(entity, "graph", "decision"))
            .cloned()
            .collect();
        decisions.extend(store.list("decision")?);
        let metrics = object([
            (
                "verification",
                object([
                    (
                        "verified",
                        count(&requirements, |e| {
                            e["id"].as_str().is_some_and(|id| verified.contains(id))
                        }),
                    ),
                    ("total", requirements.len().into()),
                ]),
            ),
            (
                "evidence_currency",
                object([
                    ("current", count(&evidence, |e| !flag(e, "stale"))),
                    ("total", evidence.len().into()),
                ]),
            ),
            (
                "decision_debt",
                object([
                    ("task_blockers", count(&tasks, |t| flag(t, "blocker"))),
                    (
                        "conflicting_claims",
                        count(&claims, |c| is(c, "disposition", "CONFLICTING")),
                    ),
                ]),
            ),
        ]);
        let knowledge = object([
            ("active", count(&entities, active)),
            ("stale", count(&entities, |e| flag(e, "stale"))),
            ("historical", count(&entities, |e| !active(e))),
        ]);
        let project = store.list("project")?.into_iter().next();
        Ok(record([
            ("project", project.ok_or_else(|| malformed("project"))?.into()),
            ("knowledge_version", store.knowledge_version()?.into()),
            ("task_counts", counts.into()),
            ("tasks", tasks.into()),
            ("agents", agents.into()),
            ("leases", store.list("lease")?.into()),
            ("evidence", evidence.into()),
            ("requirements", requirements.into()),
            ("evolution", evolution.into()),
            ("metrics", metrics),
            ("knowledge", knowledge),
            ("claims", claims.into()),
            ("decisions", decisions.into()),
            ("audit", store.audit()?.to_json()),
            (
                "freshness_note",
                "Proof is checked against current measured files and artifacts. Reconcile also refreshes discovery.".into(),
            ),
        ]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_have_the_shape_of_token_urlsafe() {
        let one = token_urlsafe().unwrap();
        assert_eq!(one.len(), 43);
        assert!(
            one.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        );
        assert_ne!(one, token_urlsafe().unwrap());
    }

    #[test]
    fn tokens_are_encoded_as_python_encodes_them() {
        let bytes: Vec<u8> = (0..32).map(|index| 255 - 7 * index).collect();
        assert_eq!(
            base64_urlsafe(&bytes),
            "__jx6uPc1c7HwLmyq6Sdlo-IgXpzbGVeV1BJQjs0LSY"
        );
    }

    #[test]
    fn digests_compare_by_content() {
        assert!(same_digest("ab", "ab"));
        assert!(!same_digest("ab", "ac"));
        assert!(!same_digest("ab", "abc"));
    }
}
