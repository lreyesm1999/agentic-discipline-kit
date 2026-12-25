//! `api.py`: the operations every interface reaches, their schemas, who may call them, and
//! the MCP tools they become.
//!
//! `catalogue.json` is v2's `SCHEMAS`, `READ_ONLY` and `LOCAL_ONLY`; a test compares it with
//! v2 itself. `additions.json` is what ADK 3 adds, kept apart so that the comparison stays
//! exact. Differences in what is accepted: a whole float such as `5.0` counts as the
//! integer it is, and integers beyond 64 bits are clamped.

use crate::assurance::compiler::Phase;
use crate::assurance::registry::Registry;
use crate::assurance::{migration, service};
use crate::knowledge::{self, Query};
use crate::plane::{Plane, audit_plan, parallel_safety};
use crate::record::record;
use crate::{Record, Result, StoreError, compiled_context, discovery, questions, work, workspaces};
use adk_assurance::ControlError;
use adk_assurance::error::require;
use adk_assurance::json::py_repr;
use adk_assurance::mcp::{Tool, ToolBackend, ToolError};
use adk_knowledge::view::Level;
use serde_json::Value;
use std::sync::LazyLock;

/// `control.API_VERSION`.
pub const API_VERSION: &str = "2";

/// Operations v2 has and this runtime refuses: they manage the Python installation or need
/// its quality configuration. They are not offered as MCP tools.
pub const NOT_PORTED: [&str; 4] = ["doctor", "work_start", "work_derive", "preflight"];

/// Operations of ADK 3 that v2 does not have, described in `additions.json`.
pub const ADDED: [&str; 4] = [
    "compile_context",
    "open_questions",
    "propose_answer",
    "confirm_answer",
];

/// Every operation of v2, in its order, and then the added ones.
pub static CATALOGUE: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    let read = |text: &str| -> Vec<Value> { serde_json::from_str(text).expect("it is JSON") };
    let mut entries = read(include_str!("catalogue.json"));
    entries.extend(read(include_str!("additions.json")));
    let tool = |entry: &Value| Tool {
        name: entry["name"].as_str().expect("a name").to_owned(),
        input_schema: entry["schema"].clone(),
        read_only: entry["read_only"] == true,
        local_only: entry["local_only"] == true,
    };
    entries.iter().map(tool).collect()
});

/// The keywords the catalogue uses, with the messages of Python's `jsonschema`. An unknown
/// keyword is a mistake in the catalogue, not something to let through.
fn violations(schema: &Value, value: &Value, found: &mut Vec<String>) {
    let shown = || py_repr(value);
    for (keyword, rule) in schema.as_object().expect("a schema") {
        match (keyword.as_str(), value) {
            ("type", _) => {
                let kind = rule.as_str().expect("one type");
                let holds = match kind {
                    "object" => value.is_object(),
                    "array" => value.is_array(),
                    "string" => value.is_string(),
                    "boolean" => value.is_boolean(),
                    "integer" => value.as_f64().is_some_and(|n| n.fract() == 0.0),
                    other => panic!("unknown type {other}"),
                };
                if !holds {
                    found.push(format!("{} is not of type '{kind}'", shown()));
                }
            }
            ("properties", Value::Object(map)) => {
                for (name, schema) in rule.as_object().expect("properties") {
                    if let Some(value) = map.get(name) {
                        violations(schema, value, found);
                    }
                }
            }
            ("required", Value::Object(map)) => {
                for name in rule.as_array().expect("names") {
                    if !map.contains_key(name.as_str().expect("a name")) {
                        found.push(format!("{} is a required property", py_repr(name)));
                    }
                }
            }
            ("additionalProperties", Value::Object(map)) => {
                let known = &schema["properties"];
                let mut extra: Vec<&String> =
                    map.keys().filter(|key| known.get(key).is_none()).collect();
                extra.sort();
                if !extra.is_empty() {
                    let names: Vec<String> =
                        extra.iter().map(|k| py_repr(&k.as_str().into())).collect();
                    let verb = if extra.len() == 1 { "was" } else { "were" };
                    found.push(format!(
                        "Additional properties are not allowed ({} {verb} unexpected)",
                        names.join(", ")
                    ));
                }
            }
            ("items", Value::Array(items)) => {
                items.iter().for_each(|item| violations(rule, item, found));
            }
            // Every minimum length in the catalogue is one.
            ("minItems", Value::Array(items)) if items.is_empty() => {
                found.push("[] should be non-empty".into());
            }
            ("minLength", Value::String(text)) if text.is_empty() => {
                found.push("'' should be non-empty".into());
            }
            ("minimum", Value::Number(number)) => {
                if number.as_f64() < rule.as_f64() {
                    found.push(format!(
                        "{} is less than the minimum of {rule}",
                        py_repr(value)
                    ));
                }
            }
            ("enum", _) => {
                if !rule.as_array().expect("values").contains(value) {
                    found.push(format!("{} is not one of {}", shown(), py_repr(rule)));
                }
            }
            (
                "properties"
                | "required"
                | "additionalProperties"
                | "items"
                | "minItems"
                | "minLength"
                | "minimum",
                _,
            ) => {}
            (other, _) => panic!("unknown keyword {other}"),
        }
    }
}

/// Arguments the schema has already accepted.
struct Arguments<'a>(&'a Record);

impl Arguments<'_> {
    fn maybe(&self, key: &str) -> Option<&str> {
        self.0.get(key).and_then(Value::as_str)
    }

    fn text(&self, key: &str) -> &str {
        self.maybe(key).unwrap_or_default()
    }

    fn integer(&self, key: &str) -> Option<i64> {
        let value = self.0.get(key)?;
        // The conversion saturates, and so do the few integers beyond 64 bits.
        value
            .as_i64()
            .or_else(|| value.as_f64().map(|number| number as i64))
    }

    fn flag(&self, key: &str, default: bool) -> bool {
        self.0.get(key).and_then(Value::as_bool).unwrap_or(default)
    }

    fn texts(&self, key: &str) -> Vec<String> {
        let items = self.0.get(key).and_then(Value::as_array);
        let texts = items.into_iter().flatten().filter_map(Value::as_str);
        texts.map(str::to_owned).collect()
    }

    fn object(&self, key: &str) -> Record {
        let object = self.0.get(key).and_then(Value::as_object);
        object.cloned().unwrap_or_default()
    }
}

fn unknown(name: &str) -> ControlError {
    ControlError::new("UNKNOWN_OPERATION", format!("Unknown operation: {name}"))
}

fn values(records: Vec<Record>) -> Value {
    records.into_iter().map(Value::Object).collect()
}

/// `api.call`. `local` is the project owner at this machine; without it only what a worker
/// may do is allowed.
pub fn call(plane: &mut Plane, name: &str, arguments: &Record, local: bool) -> Result<Record> {
    let tool = CATALOGUE.iter().find(|tool| tool.name == name);
    let tool = tool.ok_or_else(|| unknown(name))?;
    require(
        local || !tool.local_only,
        "PERMISSION_DENIED",
        "Operation requires the local project owner",
    )?;
    let mut found = Vec::new();
    violations(&tool.input_schema, &arguments.clone().into(), &mut found);
    require(found.is_empty(), "INVALID_INPUT", &found.join("; "))?;
    require(
        !NOT_PORTED.contains(&name),
        "NOT_PORTED",
        "Run this operation with the Python command line",
    )?;
    Ok(record([
        ("api_version", API_VERSION.into()),
        ("operation", name.into()),
        ("data", dispatch(plane, name, &Arguments(arguments), local)?),
    ]))
}

fn dispatch(plane: &mut Plane, name: &str, args: &Arguments, local: bool) -> Result<Value> {
    let (task, session) = (args.text("task_id"), args.text("session"));
    let (id, reason) = (args.text("identifier"), args.text("reason"));
    let obligation = args.text("obligation_id");
    let seconds = args.integer("seconds").unwrap_or(300);
    let budget = args.integer("budget").unwrap_or(16_000);
    let answer: Record = match name {
        "status" | "knowledge_health" => plane.status()?,
        "discover_project" | "reconcile" => discovery::reconcile(&plane.env, &mut plane.store)?,
        "work_checkpoint" => work::checkpoint(
            plane,
            task,
            session,
            reason,
            &args.texts("summary"),
            args.maybe("next_action"),
        )?,
        "work_verify" => work::verify(plane, task, session)?,
        "work_finish" => work::finish(plane, task, session, &args.texts("summary"))?,
        "work_widen" => work::widen(plane, task, session, &args.texts("paths"), reason)?,
        "work_next" => return Ok(work::next_ready(plane)?.map_or(Value::Null, Value::Object)),
        "query_knowledge" => {
            let query = Query {
                text: args.text("text").into(),
                graph: args.maybe("graph").map(str::to_owned),
                historical: args.flag("historical", false),
                limit: args.integer("limit").unwrap_or(50),
                at_version: args.integer("at_version"),
            };
            return Ok(values(knowledge::query(&plane.store, &query)?));
        }
        "knowledge_show" => plane.store.get(id, Some("entity"))?,
        "knowledge_history" => return Ok(values(plane.store.history(id)?)),
        "impact_analysis" => return Ok(values(knowledge::impact(&plane.store, id, "in", 4)?)),
        "get_context" => plane.context(task, budget)?,
        "compile_context" => compiled_context::compile(
            plane,
            &compiled_context::Request {
                task_id: task,
                role: args.text("role"),
                contract: args.maybe("contract"),
                budget: args.integer("budget"),
                level: args
                    .maybe("level")
                    .and_then(Level::parse)
                    .unwrap_or(Level::L2),
            },
        )?,
        "open_questions" => {
            let query = questions::Query {
                task_id: args.maybe("task_id"),
                question_id: args.maybe("question_id"),
                limit: args.integer("limit"),
                offset: args.integer("offset"),
            };
            questions::open(plane, &query, local)?
        }
        "propose_answer" => {
            let given = questions::Proposal {
                question_id: args.text("question_id"),
                fingerprint: args.text("fingerprint"),
                option: args.text("option"),
                text: args.maybe("text"),
                reason,
                task_id: args.maybe("task_id"),
            };
            questions::propose(plane, &given, local)?
        }
        "confirm_answer" => questions::confirm(plane, id, reason)?,
        "get_ready_tasks" => return Ok(values(plane.ready_tasks()?)),
        "task_list" => return Ok(plane.status()?["tasks"].clone()),
        "agent_join" => plane.join(args.text("name"), &args.texts("capabilities"))?,
        "claim_task" => plane.claim(task, session, seconds)?,
        "heartbeat" => plane.heartbeat(task, session, seconds)?,
        "checkpoint_task" => plane.checkpoint(task, session, &args.object("data"))?,
        "release_task" => plane.release(task, session, args.maybe("blocker"))?,
        "resume_task" => plane.resume(task, session, budget)?,
        "record_evidence" => plane.verify(task, session, None)?,
        "complete_task" => plane.complete(task, session)?,
        "integration_gate" => {
            workspaces::integration_gate(&plane.env, &mut plane.store, task, session)?
        }
        "timeline" => {
            let limit = args.integer("limit").unwrap_or(100);
            let events = plane.store.timeline(args.maybe("identifier"), limit)?;
            return Ok(values(events));
        }
        "readiness" => plane.readiness(task)?,
        "plan_audit" => audit_plan(&args.object("plan")),
        "task_create" => plane.create_task(&args.object("contract"))?,
        "task_ready" => plane.ready(task)?,
        "resolve_blocker" => plane.resolve_blocker(task, args.text("decision"))?,
        "task_transition" => plane.transition(task, args.text("state"), reason)?,
        "resolve_claim" => knowledge::resolve_claim(&mut plane.store, id, reason)?,
        "knowledge_apply" => {
            let changes = args.0.get("changes").and_then(Value::as_array);
            let changes: Vec<Record> = changes
                .into_iter()
                .flatten()
                .filter_map(|change| change.as_object().cloned())
                .collect();
            let base = args.integer("base_version").unwrap_or_default();
            knowledge::apply(&mut plane.store, &changes, base, reason, "local")?
        }
        "knowledge_link" => knowledge::link(
            &mut plane.store,
            args.text("source"),
            args.text("target"),
            args.text("relation"),
        )?,
        "record_discovery" => {
            let data = args.object("data");
            let is = |key: &str, value: &str| data.get(key).is_some_and(|found| found == value);
            require(
                local || (is("authority", "inference") && is("observation", "INFERRED")),
                "PERMISSION_DENIED",
                "Workers submit inferred claims; promotion requires owner review",
            )?;
            plane.record_claim(&data)?
        }
        "lifecycle" => knowledge::lifecycle(&mut plane.store, id, args.text("state"), reason)?,
        "approve_command" => plane.approve_command(&args.texts("command"))?,
        "workspace_refresh" => workspaces::refresh(&plane.env, &mut plane.store, task)?,
        "workspace_merge" => workspaces::merge(&plane.env, &mut plane.store, task, session)?,
        "workspace_create" => workspaces::create(&plane.env, &mut plane.store, task)?,
        "workspace_cleanup" => workspaces::cleanup(&plane.env, &mut plane.store, task)?,
        "parallel_safety" => {
            let side = |key: &str| plane.store.get(args.text(key), Some("task"));
            parallel_safety(&side("left")?, &side("right")?)?
        }
        "assurance_status" => service::status(&plane.env, &plane.store, args.maybe("task_id"))?,
        "assurance_plan" => service::plan_view(&plane.store, task)?,
        "assurance_explain" => service::explain(&plane.env, &plane.store, obligation)?,
        "assurance_debt" => service::debt_report(&plane.env, &plane.store, args.maybe("task_id"))?,
        "assurance_registry" => Registry::of(&plane.store)?.view()?,
        "assurance_integrity" => service::integrity(&plane.env, &plane.store)?,
        "assurance_verify" => plane.assure(task, session, 2)?,
        "assurance_compile" => {
            let phase = match args.maybe("phase") {
                Some("INITIAL") => Phase::Initial,
                _ => Phase::Reconciled,
            };
            service::compile_plan(&plane.env, &mut plane.store, task, phase)?
        }
        "assurance_waive" => service::waive(
            &plane.env,
            &mut plane.store,
            obligation,
            reason,
            args.text("authorization"),
        )?,
        "assurance_resolve_human" => service::resolve_human(
            &plane.env,
            &mut plane.store,
            obligation,
            args.text("decision"),
            args.flag("accepted", true),
        )?,
        "assurance_register_verifier" => {
            service::register_verifier(&mut plane.store, &args.object("descriptor"))?
        }
        "assurance_migrate" if args.flag("dry_run", false) => migration::plan(&plane.store)?,
        "assurance_migrate" => migration::migrate(&plane.env, &mut plane.store)?,
        "assurance_rollback" => migration::rollback(&mut plane.store, id, reason)?,
        _ => return Err(unknown(name).into()),
    };
    Ok(answer.into())
}

/// The plane as an MCP server sees it: a worker, never the owner.
impl ToolBackend for Plane {
    fn tools(&self) -> Vec<Tool> {
        let offered = |tool: &&Tool| !NOT_PORTED.contains(&tool.name.as_str());
        CATALOGUE.iter().filter(offered).cloned().collect()
    }

    fn call(&mut self, name: &str, arguments: &Record) -> std::result::Result<Value, ToolError> {
        call(self, name, arguments, false)
            .map(Value::Object)
            .map_err(|error| match error {
                StoreError::Control(refusal) => ToolError {
                    code: refusal.code.into(),
                    message: refusal.message,
                },
                other => ToolError {
                    code: "OPERATION_FAILED".into(),
                    message: other.to_string(),
                },
            })
    }
}
