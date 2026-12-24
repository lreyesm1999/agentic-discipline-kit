//! `adk context`: what the `compile_context` operation answers, on the command line.

use std::path::Path;
use std::process::ExitCode;

use adk_assurance_plane::{Plane, Record, StoreError, api};
use adk_knowledge::contract::ContextContract;
use clap::Args;
use serde_json::Value;

use crate::report::{Common, Report};

#[derive(Args)]
#[command(
    after_help = "Exit codes: 0 done; 1 error, also when the budget is too small; \
2 wrong arguments."
)]
pub struct Context {
    #[command(flatten)]
    common: Common,
    /// The id of the task.
    #[arg(value_name = "TASK")]
    task: String,
    /// Who the context is for. It decides about optional items only.
    #[arg(long, value_name = "ROLE", value_parser = ContextContract::role_names())]
    role: String,
    /// The most bytes the items may take; by default, the budget of the role. What is
    /// mandatory is never cut to fit.
    #[arg(long, value_name = "BYTES")]
    budget: Option<i64>,
    /// How much of each optional item to show [default: L2].
    #[arg(long, value_name = "LEVEL", value_parser = ["L0", "L1", "L2", "L3"])]
    level: Option<String>,
    /// An imported contract that narrows the one of the role.
    #[arg(long, value_name = "NAME")]
    contract: Option<String>,
}

pub fn run(context: &Context) -> ExitCode {
    context.common.answer("context", |report, project| {
        compile(report, project, context)
    })
}

fn compile(report: &mut Report, project: &Path, context: &Context) -> Result<(), StoreError> {
    let mut arguments = Record::new();
    arguments.insert("task_id".into(), context.task.as_str().into());
    arguments.insert("role".into(), context.role.as_str().into());
    if let Some(budget) = context.budget {
        arguments.insert("budget".into(), budget.into());
    }
    for (name, value) in [("level", &context.level), ("contract", &context.contract)] {
        if let Some(value) = value {
            arguments.insert(name.into(), value.as_str().into());
        }
    }
    let mut plane = Plane::open(project)?;
    let mut answer = api::call(&mut plane, "compile_context", &arguments, false)?;
    let context = answer.remove("data").unwrap_or_default();
    describe(report, &context);
    report.value["project"] = project.display().to_string().into();
    report.value["context"] = context;
    Ok(())
}

/// Text as it is, and anything else as JSON.
fn plain(value: &Value) -> String {
    value.as_str().map_or(value.to_string(), String::from)
}

fn entries(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn joined(value: &Value) -> String {
    let words: Vec<String> = entries(value).iter().map(plain).collect();
    words.join(", ")
}

fn describe(report: &mut Report, context: &Value) {
    let audit = &context["audit"];
    report.line(format!(
        "Context {} of {} for {}, contract {}, level {}",
        plain(&context["context_id"]),
        plain(&context["task_id"]),
        plain(&context["role"]),
        plain(&context["contract"]),
        plain(&context["level"]),
    ));
    report.line(format!(
        "{} bytes of {}, {} of them mandatory",
        audit["bytes"], audit["budget_bytes"], audit["mandatory_bytes"],
    ));
    report.line(plain(&context["reading"]));
    for item in entries(&context["items"]) {
        report.line("");
        report.line(format!("[{}] {}", plain(&item["type"]), plain(&item["id"])));
        for (key, value) in item.as_object().into_iter().flatten() {
            match key.as_str() {
                "id" | "type" => {}
                "mandatory" | "blocked" => report.line(format!("  {key}: {}", joined(value))),
                _ => report.line(format!("  {key}: {}", plain(value))),
            }
        }
    }
    report.line("");
    for (title, key) in [("Conflict", "conflicts"), ("Notice", "notices")] {
        for entry in entries(&context[key]) {
            report.line(format!("{title}: {entry}"));
        }
    }
    for unmet in entries(&context["unmet_types"]["listed"]) {
        report.line(format!("Nothing of type {}", plain(&unmet["type"])));
    }
    let excluded = &context["excluded"];
    let reasons = excluded["by_reason"].as_object().into_iter().flatten();
    let reasons: Vec<String> = reasons.map(|(why, n)| format!("{why} {n}")).collect();
    report.line(format!("Left out: {}", excluded["total"]));
    report.list("  By reason", &reasons);
}
