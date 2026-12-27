//! `work.py` from a request in someone's own words to a governed, claimed task.
//!
//! The contract is derived only from what is already recorded: the request, the project's
//! requirements, its index, its quality gates and its risk rules. A decision that is missing
//! stops the work and is named; none is invented.

use crate::assurance::compiler::Phase;
use crate::assurance::service;
use crate::host::{self, Host};
use crate::knowledge::{self, Query};
use crate::plane::{LEASE_SECONDS, Plane, policy};
use crate::points;
use crate::record::{field, flag, list, malformed, record, text, texts, with};
use crate::work::{REQUEST_NOTE, protected_among, room};
use crate::{Record, Result, StoreError};
use adk_assurance::dumps::dumps_sorted;
use adk_assurance::error::require;
use adk_assurance::json::{object, py_isspace, py_str, py_strip, sha256_hex, truthy};
use adk_assurance::paths::suffix;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// `contracts.ACCEPTANCE_NOTE`.
const ACCEPTANCE_NOTE: &str = "acceptance from ";

/// `KINDS`: part of the name of a gate, and the capability that a gate named so proves.
pub(crate) const KINDS: [(&str, &str); 11] = [
    ("mutation", "test_strength"),
    ("integration", "integration"),
    ("acceptance", "acceptance"),
    ("property", "property"),
    ("coverage", "coverage"),
    ("security", "security"),
    ("architecture", "architecture"),
    ("migration", "migration_safety"),
    ("regression", "regression"),
    ("test", "unit"),
    ("spec", "unit"),
];
const DEFAULT_KIND: &str = "static_analysis";

/// Kinds that speak for a criterion about behaviour.
const BEHAVIOURAL: [&str; 6] = [
    "unit",
    "integration",
    "acceptance",
    "property",
    "regression",
    "migration_safety",
];

/// Words that say nothing when a request is matched against the project's records.
const STOPWORDS: [&str; 42] = [
    "the",
    "a",
    "an",
    "and",
    "or",
    "of",
    "to",
    "for",
    "in",
    "on",
    "with",
    "that",
    "this",
    "add",
    "make",
    "create",
    "implement",
    "build",
    "fix",
    "update",
    "change",
    "please",
    "un",
    "una",
    "el",
    "la",
    "los",
    "las",
    "de",
    "del",
    "para",
    "con",
    "que",
    "implementa",
    "crea",
    "agrega",
    "arregla",
    "cambia",
    "haz",
    "por",
    "y",
    "o",
];
const DOCUMENTS: [&str; 4] = [".md", ".rst", ".txt", ".adoc"];

/// The matches of `TERM`: a letter or `_`, and at least two of letters, digits and `_.-/`.
fn words(request: &str) -> Vec<&str> {
    let bytes = request.as_bytes();
    let first = |byte: u8| byte.is_ascii_alphabetic() || byte == b'_';
    let more = |byte: u8| byte.is_ascii_alphanumeric() || b"_.-/".contains(&byte);
    let (mut found, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        let tail = bytes[at + 1..].iter().take_while(|byte| more(**byte));
        let end = at + 1 + tail.count();
        if first(bytes[at]) && end >= at + 3 {
            found.push(&request[at..end]);
            at = end;
        } else {
            at += 1;
        }
    }
    found
}

/// `terms`: the words worth looking for, in lower case and in the order they were written.
pub fn terms(request: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for word in words(request) {
        let word = word.to_ascii_lowercase();
        let word = word.trim_matches(['.', '-', '/']);
        if !word.is_empty() && !STOPWORDS.contains(&word) && !seen.iter().any(|s| s == word) {
            seen.push(word.to_owned());
        }
    }
    seen
}

/// `digest`: the identity of a request, whatever its case and spacing.
pub fn digest(request: &str) -> String {
    let lowered = request.to_lowercase();
    let words: Vec<&str> = lowered
        .split(py_isspace)
        .filter(|word| !word.is_empty())
        .collect();
    let mut hash = sha256_hex(words.join(" ").as_bytes());
    hash.truncate(16);
    hash
}

/// `_paths_in`: the paths that the request names itself.
fn paths_in(request: &str, known: &BTreeSet<String>) -> Vec<String> {
    let named: BTreeSet<&str> = words(request)
        .into_iter()
        .map(|word| word.trim_matches(['.', ',', ';', ':']))
        .filter(|word| known.contains(*word))
        .collect();
    named.into_iter().map(str::to_owned).collect()
}

pub(crate) fn is_document(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or_default();
    DOCUMENTS.contains(&suffix(name).to_lowercase().as_str())
}

/// `_from_knowledge`: what the index associates with the request, without the kit's own files.
fn from_knowledge(
    plane: &Plane,
    host: &dyn Host,
    request: &str,
    known: &BTreeSet<String>,
) -> Result<Vec<String>> {
    let own: HashSet<&String> = known.iter().filter(|p| !host.is_installed(p)).collect();
    let mut found: Vec<String> = Vec::new();
    for term in terms(request).into_iter().take(6) {
        let query = Query {
            text: term,
            graph: Some("code".into()),
            ..Query::default()
        };
        // Filtered before it is cut, so that what is left out takes no place.
        let mut hits: BTreeMap<String, usize> = BTreeMap::new();
        for entity in knowledge::every(&plane.store, &query)? {
            // A file has its path; what is defined in it says where it is.
            let path = entity.get("path").or_else(|| entity.get("source_ref"));
            let path = path.and_then(Value::as_str);
            if let Some(path) = path.map(str::to_owned).filter(|path| own.contains(path)) {
                *hits.entry(path).or_default() += 1;
            }
        }
        // The files that say it most come first, and then by name: the same request on the
        // same project always gives the same scope, and so the same risk.
        let mut paths: Vec<(String, usize)> = hits.into_iter().collect();
        paths.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
        for (path, _) in paths.into_iter().take(8) {
            if !found.contains(&path) {
                found.push(path);
            }
        }
    }
    found.truncate(12);
    Ok(found)
}

/// `_requirements`: the active ones that share words with the request, closest first.
fn requirements(plane: &Plane, request: &str) -> Result<Vec<Record>> {
    let wanted = terms(request);
    let mut matched = Vec::new();
    for entity in plane.store.list("entity")? {
        let is = |key: &str, value: &str| entity.get(key).is_some_and(|found| found == value);
        if !is("graph", "requirement") || !is("lifecycle", "ACTIVE") || flag(&entity, "stale") {
            continue;
        }
        let said: Vec<String> = ["name", "statement", "excerpt"]
            .iter()
            .filter_map(|key| entity.get(*key).map(py_str))
            .collect();
        let said = terms(&said.join(" "));
        let overlap = wanted.iter().filter(|word| said.contains(word)).count();
        if overlap > 0 {
            matched.push((overlap, entity));
        }
    }
    matched.sort_by_key(|(overlap, _)| std::cmp::Reverse(*overlap));
    Ok(matched.into_iter().map(|(_, entity)| entity).collect())
}

/// `str(item) for item in value`, for a field that nothing says has to be a list.
fn each(value: &Value) -> Result<Vec<String>> {
    Ok(match value {
        Value::Array(items) => items.iter().map(py_str).collect(),
        Value::String(text) => text.chars().map(String::from).collect(),
        Value::Object(map) => map.keys().cloned().collect(),
        _ => return Err(malformed("acceptance")),
    })
}

/// `_acceptance`: the criteria of the requirements, or the request itself.
fn acceptance(request: &str, requirements: &[Record]) -> Result<(Vec<String>, &'static str)> {
    let mut criteria = Vec::new();
    for requirement in requirements {
        if let Some(stated) = requirement.get("acceptance") {
            criteria.extend(each(stated)?);
        }
    }
    criteria.retain(|criterion| !py_strip(criterion).is_empty());
    Ok(if criteria.is_empty() {
        (
            vec![py_strip(request).to_owned()],
            "the request, recorded verbatim because nothing else states it",
        )
    } else {
        (
            criteria,
            "the acceptance criteria recorded on the matched requirements",
        )
    })
}

fn kind(name: &str) -> &'static str {
    let name = name.to_lowercase();
    let known = KINDS.iter().find(|(token, _)| name.contains(token));
    known.map_or(DEFAULT_KIND, |(_, kind)| kind)
}

/// The verifiers of a task, the kinds of evidence they give, and where they come from.
type Verifiers = (Vec<Value>, Vec<&'static str>, String);

/// `_verifiers`: the required gates of the project, and nothing else to run.
fn verifiers(plane: &Plane, host: &dyn Host, criteria: usize) -> Result<Verifiers> {
    let none = |why: String| Ok((Vec::new(), Vec::new(), why));
    let named = ["agentic.config.json", "agentic.config.example.json"]
        .into_iter()
        .find(|name| plane.env.root.join(name).is_file());
    let Some(name) = named else {
        return none("no quality configuration to take verifiers from".into());
    };
    let config = match host.quality_config(&plane.env.root.join(name)) {
        Ok(config) => config,
        Err(StoreError::Control(refusal)) => {
            return none(format!(
                "the quality configuration cannot be read: {}",
                refusal.message
            ));
        }
        Err(error) => return Err(error),
    };
    let (mut verifiers, mut kinds) = (Vec::new(), Vec::new());
    let mut proves = false;
    for gate in list(&config, "gates")? {
        let gate = gate.as_object().ok_or_else(|| malformed("gates"))?;
        if !gate.get("required").is_none_or(truthy) {
            continue;
        }
        let command: Value = match field(gate, "command")? {
            Value::String(line) => line
                .split(py_isspace)
                .filter(|word| !word.is_empty())
                .collect(),
            command => command.clone(),
        };
        let kind = kind(text(gate, "name")?);
        let behavioural = BEHAVIOURAL.contains(&kind);
        proves = proves || (behavioural && criteria > 0);
        let cited: Vec<usize> = (0..if behavioural { criteria } else { 0 }).collect();
        verifiers.push(object([
            ("kind", kind.into()),
            ("command", command),
            ("acceptance", cited.into()),
        ]));
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    if !proves {
        kinds.sort_unstable();
        let found = if kinds.is_empty() {
            "no gates at all".to_owned()
        } else {
            kinds.join(", ")
        };
        return none(format!(
            "none of the required gates in {name} proves behaviour: {found}"
        ));
    }
    let source = format!("the {} required gates in {name}", verifiers.len());
    Ok((verifiers, kinds, source))
}

/// The tasks that are neither completed nor cancelled.
fn open_tasks(plane: &Plane) -> Result<Vec<Record>> {
    let mut tasks = plane.store.list("task")?;
    tasks.retain(|task| !matches!(task["state"].as_str(), Some("COMPLETED" | "CANCELLED")));
    Ok(tasks)
}

/// `_dependencies`: open tasks that already own part of this scope.
fn dependencies(plane: &Plane, scope: &[String]) -> Result<Vec<String>> {
    let mut found = Vec::new();
    for task in open_tasks(plane)? {
        if texts(&task, "scope")?
            .iter()
            .any(|path| scope.contains(path))
        {
            found.push(text(&task, "id")?.to_owned());
        }
    }
    found.sort();
    Ok(found)
}

fn decision(name: &str, question: String, why: String) -> Value {
    object([
        ("decision", name.into()),
        ("question", question.into()),
        ("why", why.into()),
    ])
}

/// `derive`: a task contract for this request, or the decisions that have to be made first.
pub fn derive(plane: &Plane, request: &str) -> Result<Record> {
    let host = host::of(plane)?;
    let host = host.as_ref();
    let stated = py_strip(request);
    require(
        !stated.is_empty(),
        "INVALID_REQUEST",
        "Describe the work in your own words",
    )?;
    let mut known = BTreeSet::new();
    for entity in plane.store.list("entity")? {
        let path = entity.get("path").filter(|path| truthy(path));
        if let Some(path) = path
            .filter(|_| entity.get("graph").is_some_and(|g| g == "code") && !flag(&entity, "stale"))
        {
            known.insert(py_str(path));
        }
    }
    let named = paths_in(request, &known);
    // Documents alone may say what to do instead of being what changes, so what the index
    // finds is added to them; `widen` covers what it does not find.
    let mut scope = named.clone();
    if named.iter().all(|path| is_document(path)) {
        let found = from_knowledge(plane, host, request, &known)?;
        scope.extend(found.into_iter().filter(|path| !named.contains(path)));
    }
    let requirements = requirements(plane, request)?;
    let (acceptance, acceptance_source) = acceptance(request, &requirements)?;
    let (verifiers, kinds, verifier_source) = verifiers(plane, host, acceptance.len())?;
    let risk = host.assess_risk(&scope, &[])?;
    let protected = protected_among(&plane.store, &scope)?;

    let mut decisions = Vec::new();
    if scope.is_empty() {
        decisions.push(decision(
            "scope",
            "Which files or directories may this work change?".into(),
            "nothing in the request names a path, and the project's index does not associate \
             its words with any file, so there is no bounded scope to authorise"
                .into(),
        ));
    }
    if !protected.is_empty() {
        decisions.push(decision(
            "protected_contracts",
            format!("Do you authorise changing {}?", protected.join(", ")),
            "these are protected contracts, and only a contract-authorised role may change them"
                .into(),
        ));
    }
    if risk.level == "CRITICAL" {
        let signals = if risk.signals.is_empty() {
            "critical paths".to_owned()
        } else {
            risk.signals.join(", ")
        };
        decisions.push(decision(
            "critical_risk",
            "Do you accept this as CRITICAL work, and who signs it off?".into(),
            format!(
                "the project's own risk rules classify this scope as CRITICAL, which requires \
                 explicit human acceptance: {signals}"
            ),
        ));
    }
    if verifiers.is_empty() {
        decisions.push(decision(
            "conflicting_requirements",
            "Which command proves this work?".into(),
            verifier_source.clone(),
        ));
    }

    let mut sources = Vec::new();
    if !named.is_empty() {
        sources.push("paths named in the request");
    }
    if scope != named || named.is_empty() {
        sources.push("the project's knowledge index");
    }
    let ids: Value = requirements.iter().map(|one| py_str(&one["id"])).collect();
    let identity = digest(request);
    let files: usize = scope
        .iter()
        .map(|path| room(&plane.env.root, path, 2))
        .sum();
    let contract = object([
        ("objective", stated.into()),
        ("scope", scope.clone().into()),
        (
            "out_of_scope",
            vec!["anything outside the recorded scope", "protected contracts"].into(),
        ),
        ("requirements", ids.clone()),
        ("acceptance", acceptance.into()),
        ("dependencies", dependencies(plane, &scope)?.into()),
        ("boundaries", Vec::<Value>::new().into()),
        (
            "context",
            vec![
                format!("{REQUEST_NOTE}{identity}"),
                format!("{ACCEPTANCE_NOTE}{acceptance_source}"),
            ]
            .into(),
        ),
        ("verification", verifiers.into()),
        ("required_evidence", kinds.into()),
        (
            "rollback",
            "revert the changes this task made to its scope; nothing outside it was authorised, \
             and no deployment or migration is part of this task"
                .into(),
        ),
        (
            "definition_of_done",
            "every acceptance criterion has current passing evidence and a checkpoint records \
             the work"
                .into(),
        ),
        ("risk", risk.level.into()),
        (
            "budget",
            object([
                ("max_runtime", 1800.into()),
                ("max_retries", 3.into()),
                ("max_files", files.max(4).into()),
                ("max_lines", 2000.into()),
                ("max_external_calls", 0.into()),
                ("max_cost", 0.into()),
            ]),
        ),
    ]);
    let provenance = object([
        ("request", stated.into()),
        ("digest", identity.into()),
        ("scope_from", sources.join(" and ").into()),
        ("acceptance_from", acceptance_source.into()),
        ("verifiers_from", verifier_source.into()),
        ("requirements_matched", ids),
        ("risk_signals", risk.signals.into()),
    ]);
    let mut derived = record([
        ("contract", contract),
        ("decisions", decisions.into()),
        ("provenance", provenance),
    ]);
    let points = points::read(&plane.env.root, &named);
    if !points.is_empty() {
        derived.insert("points".into(), points.into());
    }
    Ok(derived)
}

/// `_existing`: the open task that already is this work, and how it was recognised.
fn existing(plane: &Plane, request: &str, scope: &[String]) -> Result<Option<(Record, String)>> {
    let wanted = format!("{REQUEST_NOTE}{}", digest(request));
    let tasks = open_tasks(plane)?;
    for task in &tasks {
        let notes = task.get("context").and_then(Value::as_array);
        if notes.into_iter().flatten().any(|note| *note == wanted) {
            let how = "the same request was made before".to_owned();
            return Ok(Some((task.clone(), how)));
        }
    }
    if scope.is_empty() {
        return Ok(None);
    }
    for task in &tasks {
        let covered = texts(task, "scope")?;
        if scope.iter().all(|path| covered.contains(path)) {
            let objective = text(task, "objective")?;
            let how = format!("an open task already covers this scope: {objective}");
            return Ok(Some((task.clone(), how)));
        }
    }
    Ok(None)
}

/// `_approve_gates`: exactly the commands that the project's own configuration declares.
fn approve_gates(plane: &mut Plane, verifiers: &[Value]) -> Result<Vec<Value>> {
    let mut approved = list(&policy(&plane.store)?, "allowed_commands")?.to_vec();
    let mut added = Vec::new();
    for verifier in verifiers {
        let command = &verifier["command"];
        if !approved.contains(command) {
            let words = command.as_array().into_iter().flatten().map(|word| {
                let word = word.as_str().ok_or_else(|| malformed("command"))?;
                Ok(word.to_owned())
            });
            plane.approve_command(&words.collect::<Result<Vec<_>>>()?)?;
            approved.push(command.clone());
            added.push(command.clone());
        }
    }
    Ok(added)
}

/// How the task of a request is taken up.
pub struct Options<'a> {
    pub agent: &'a str,
    /// `code` when there are none.
    pub capabilities: &'a [String],
    /// Whether to claim the task as well.
    pub claim: bool,
    /// A preflight that the caller has already run, so that it is not paid for twice.
    pub flight: Option<Record>,
}

impl Default for Options<'_> {
    fn default() -> Self {
        Options {
            agent: "local-agent",
            capabilities: &[],
            claim: true,
            flight: None,
        }
    }
}

/// `start`: links the request to its task or derives one, and makes it ready and claimed.
pub fn start(plane: &mut Plane, request: &str, options: Options) -> Result<Record> {
    let host = host::of(plane)?;
    let flight = match &options.flight {
        Some(flight) => flight.clone(),
        None => host.preflight(&plane.env.root, true, true)?,
    };
    host.requires(&flight)?;

    plane.expire()?;
    let derived = derive(plane, request)?;
    let contract = derived["contract"].as_object().cloned().unwrap_or_default();
    let provenance = derived["provenance"].clone();
    if let Some((task, how)) = existing(plane, request, &texts(&contract, "scope")?)? {
        return report(plane, flight, provenance, task, how, Vec::new(), &options);
    }
    if !list(&derived, "decisions")?.is_empty() {
        return Ok(record([
            ("status", "BLOCKED".into()),
            ("state", "BLOCKED".into()),
            ("request", provenance["request"].clone()),
            ("preflight", flight.into()),
            ("task", Value::Null),
            ("decisions", derived["decisions"].clone()),
            ("provenance", provenance),
            (
                "reason",
                "this work needs a decision that is not the system's to make".into(),
            ),
        ]));
    }
    let approved = approve_gates(plane, list(&contract, "verification")?)?;
    let task = plane.create_task(&contract)?;
    let id = text(&task, "id")?;
    // Without its obligations, completion would have nothing to enforce.
    if service::enabled(&plane.store) {
        service::compile_plan(&plane.env, &mut plane.store, id, Phase::Initial)?;
    }
    plane.store.transaction(|store| {
        let mut request = record([
            ("task_id", id.into()),
            ("request", provenance["request"].clone()),
            ("digest", provenance["digest"].clone()),
            ("provenance", provenance.clone()),
            ("created_at", store.now().into()),
        ]);
        if let Some(points) = derived.get("points") {
            request.insert("points".into(), points.clone());
        }
        store.put("work_request", &request, None, "local")?;
        let mut event = record([("task", id.into())]);
        event.extend(provenance.as_object().cloned().unwrap_or_default());
        store.event("local-owner", "work.derive", &event)
    })?;
    let how = "derived from this request".to_owned();
    report(plane, flight, provenance, task, how, approved, &options)
}

/// `_readiness`: `READY`, `WAITING` for unfinished work, or `BLOCKED`, with the reasons.
fn readiness(plane: &Plane, task: &Record) -> Result<Record> {
    let report = plane.readiness(text(task, "id")?)?;
    let reasons = list(&report, "reasons")?;
    let mut waiting = Vec::new();
    for id in texts(task, "dependencies")? {
        let dependency = plane.store.get(&id, None)?;
        if text(&dependency, "state")? != "COMPLETED" {
            waiting.push(id);
        }
    }
    let only_dependencies = reasons.iter().all(|reason| reason["type"] == "dependency");
    let (state, reasons, waiting) = if report["status"] == "READY" {
        ("READY", &[][..], Vec::new())
    } else if !waiting.is_empty() && only_dependencies {
        ("WAITING", reasons, waiting)
    } else {
        ("BLOCKED", reasons, waiting)
    };
    Ok(record([
        ("state", state.into()),
        ("reasons", reasons.into()),
        ("waiting_for", waiting.into()),
    ]))
}

/// `_held_elsewhere`: the other task that is claimed in this working tree. Two claims at
/// once need isolated workspaces, and nobody asked for one.
fn held_elsewhere(plane: &Plane, task_id: &str) -> Result<Option<String>> {
    for lease in plane.store.list("lease")? {
        let other = text(&lease, "task_id")?;
        if text(&lease, "state")? == "ACTIVE"
            && other != task_id
            && !flag(&plane.store.get(other, None)?, "workspace_id")
        {
            return Ok(Some(other.to_owned()));
        }
    }
    Ok(None)
}

/// `_report`: takes the task as far as it can go now, and says how far that is.
fn report(
    plane: &mut Plane,
    flight: Record,
    provenance: Value,
    mut task: Record,
    matched_by: String,
    approved: Vec<Value>,
    options: &Options,
) -> Result<Record> {
    let id = text(&task, "id")?.to_owned();
    let mut found = readiness(plane, &task)?;
    let ready = found["state"] == "READY";
    if ready && task["state"] == "PLANNED" {
        plane.ready(&id)?;
        task = plane.store.get(&id, None)?;
    }
    let held = held_elsewhere(plane, &id)?;
    let (mut session, mut lease) = (Value::Null, Value::Null);
    if options.claim && ready && task["state"] == "READY" && held.is_none() {
        let default = ["code".to_owned()];
        let capabilities = match options.capabilities {
            [] => &default[..],
            stated => stated,
        };
        let joined = plane.join(options.agent, capabilities)?;
        session = joined["session"].clone();
        lease = plane
            .claim(&id, text(&joined, "session")?, LEASE_SECONDS)?
            .into();
        task = plane.store.get(&id, None)?;
    }
    if let Some(held) = held.as_ref().filter(|_| ready) {
        let reason = object([
            ("type", "working_tree_claimed".into()),
            ("task_id", held.as_str().into()),
        ]);
        found = with(
            &found,
            [
                ("state", "WAITING".into()),
                ("waiting_for", vec![held.as_str()].into()),
                ("reasons", vec![reason].into()),
            ],
        );
    }
    let state = text(&found, "state")?.to_owned();
    let reason = match (state.as_str(), held) {
        ("READY", _) if task["state"] == "READY" => {
            "the task is ready, and nobody has claimed it".to_owned()
        }
        ("READY", _) if lease.is_null() => {
            "the task is claimed already: go on with the session of that claim".to_owned()
        }
        ("READY", _) => "the task is claimed and the work may proceed".to_owned(),
        ("WAITING", Some(held)) => {
            format!("the task is recorded and waits for {held}, which holds this working tree")
        }
        ("WAITING", None) => "the task is recorded and waits for the work it depends on".into(),
        _ => "the task is recorded and cannot start yet".into(),
    };
    let status = if state == "READY" { "PASS" } else { "BLOCKED" };
    let points = points::of(&plane.store, &id)?;
    let mut answer = record([
        ("status", status.into()),
        ("state", state.into()),
        ("request", provenance["request"].clone()),
        ("preflight", flight.into()),
        ("task", task.into()),
        ("matched_by", matched_by.into()),
        ("readiness", found.into()),
        ("approved_commands", approved.into()),
        ("session", session),
        ("lease", lease),
        ("decisions", Vec::<Value>::new().into()),
        ("provenance", provenance),
        ("reason", reason.into()),
    ]);
    if !points.is_empty() {
        answer.insert("points".into(), points.into());
    }
    Ok(answer)
}

/// `render`: what the person who asked for the work sees of how it was set up.
pub fn render(result: &Record) -> Result<String> {
    let mut lines = vec![
        format!("Work state: {}", py_str(field(result, "state")?)),
        String::new(),
    ];
    if let Some(Value::Object(task)) = result.get("task").filter(|task| truthy(task)) {
        let (id, state) = (text(task, "id")?, text(task, "state")?);
        lines.push(format!("  Task       {id} ({state})"));
        lines.push(format!("  Objective  {}", text(task, "objective")?));
        lines.push(format!("  Scope      {}", texts(task, "scope")?.join(", ")));
        lines.push(format!("  Risk       {}", text(task, "risk")?));
        let evidence = texts(task, "required_evidence")?;
        lines.push(format!("  Evidence   {}", evidence.join(", ")));
        lines.push(format!("  Matched    {}", text(result, "matched_by")?));
        if flag(result, "session") {
            lines.push("  Claimed    yes, with a lease".into());
        }
    }
    if let Some(Value::Object(from)) = result.get("provenance").filter(|from| truthy(from)) {
        lines.extend([String::new(), "Derived from:".into()]);
        lines.push(format!("  scope       {}", text(from, "scope_from")?));
        lines.push(format!("  acceptance  {}", text(from, "acceptance_from")?));
        lines.push(format!("  verifiers   {}", text(from, "verifiers_from")?));
    }
    let decisions = list(result, "decisions")?;
    if !decisions.is_empty() {
        lines.push(String::new());
        lines.push("Waiting on a decision that is yours to make:".into());
        for decision in decisions {
            lines.push(format!("  - {}", py_str(&decision["question"])));
            lines.push(format!("    Why: {}", py_str(&decision["why"])));
        }
    }
    let reasons = result
        .get("readiness")
        .and_then(|found| found["reasons"].as_array());
    if let Some(reasons) = reasons.filter(|reasons| !reasons.is_empty()) {
        lines.extend([String::new(), "Not ready because:".into()]);
        lines.extend(reasons.iter().map(|r| format!("  - {}", dumps_sorted(r))));
    }
    if result.contains_key("points") {
        lines.push(String::new());
        lines.push(
            "Points of the request, each one to be shown before the work is complete:".into(),
        );
        for point in list(result, "points")? {
            lines.push(format!(
                "  {}. {}",
                py_str(&point["point"]),
                py_str(&point["text"])
            ));
        }
    }
    lines.push(String::new());
    lines.push(format!("Reason: {}", text(result, "reason")?));
    Ok(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_the_matches_of_the_expression() {
        assert_eq!(
            words("a1_b 1abc ab 9x _.-/ ñandú, src/a.py."),
            ["a1_b", "abc", "_.-/", "and", "src/a.py."]
        );
        assert_eq!(
            terms("Añade THE Filter a src/a.py. filter ..x-- a--"),
            ["ade", "filter", "src/a.py", "x"]
        );
    }

    #[test]
    fn a_request_is_the_same_whatever_its_case_and_spacing() {
        assert_eq!(
            digest(" Añade\u{1f}el  FILTRO\n"),
            digest("añade el filtro")
        );
        assert_ne!(digest("añade el filtro"), digest("añade un filtro"));
    }
}
