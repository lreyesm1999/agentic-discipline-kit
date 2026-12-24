//! `adk questions` and `adk answer`: what is unsettled in the control plane, and the
//! owner's word on it.
//!
//! Anybody can propose an answer over MCP, and only `adk answer` confirms one. The texts of
//! the records and of the proposals are printed as quotations, next to who stands behind
//! them, so that none passes for something ADK says.

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;

use adk_assurance_plane::questions::{ANSWER, DEFAULT_OPEN, MAX_OPEN};
use adk_assurance_plane::{Plane, Record, Store, StoreError, api};
use clap::Args;
use serde_json::{Value, json};

use crate::copy::Copy;
use crate::report::{Common, Failure, Report, entries, joined, plain};

/// The records of a kind of effect that are printed. With --json they all are.
const SHOWN: usize = 20;
/// What a confirmation can change in a record that was already there.
const FIELDS: [&str; 6] = [
    "lifecycle",
    "stale",
    "blockers",
    "authority",
    "disposition",
    "state",
];

#[derive(Args)]
#[command(after_help = "\
Texts between quotation marks come from the records, not from ADK. An answer that is listed \
as proposed has no effect until the owner confirms it with `adk answer`.

Exit codes: 0 done; 1 error; 2 wrong arguments.")]
pub struct Questions {
    #[command(flatten)]
    common: Common,
    /// Only what this task needs or has to obey.
    #[arg(value_name = "TASK")]
    task: Option<String>,
    /// The most questions to list.
    #[arg(long, value_name = "N", default_value_t = DEFAULT_OPEN)]
    limit: i64,
}

#[derive(Args)]
#[command(after_help = "\
Confirming is the act of the project owner, and it is recorded as theirs. ADK cannot tell the \
owner from an agent that runs local commands as them: do not let an agent run this with \
--apply unless the decision is already yours.

Exit codes: 0 done, or an answer that can be applied; 1 error, also when the question changed \
meanwhile; 2 wrong arguments.")]
pub struct Answer {
    #[command(flatten)]
    common: Common,
    /// The id of the question, from `adk questions`.
    #[arg(value_name = "QUESTION")]
    question: String,
    /// The fingerprint of the question as you read it. If what it is about has changed, the
    /// answer is refused.
    #[arg(long, value_name = "FINGERPRINT")]
    fingerprint: String,
    /// The option you choose.
    #[arg(long, value_name = "OPTION", required_unless_present = "proposal")]
    option: Option<String>,
    /// The words of the answer, for an option that takes a text.
    #[arg(long, value_name = "TEXT", conflicts_with = "proposal")]
    text: Option<String>,
    /// Accept this answer, which somebody proposed, instead of choosing an option.
    #[arg(long, value_name = "ANSWER", conflicts_with = "option")]
    proposal: Option<String>,
    /// Why you decide so. It is kept with the decision.
    #[arg(long, value_name = "REASON")]
    reason: String,
    /// The task you listed the questions of, if you did.
    #[arg(long, value_name = "TASK")]
    task: Option<String>,
    /// Confirm the answer and do what it says. Without this, nothing is written.
    #[arg(long)]
    apply: bool,
}

/// An operation of the plane as the local owner calls it.
fn call(plane: &mut Plane, name: &str, arguments: Value) -> Result<Value, StoreError> {
    let mut arguments: Record = arguments.as_object().cloned().unwrap_or_default();
    arguments.retain(|_, value| !value.is_null());
    let mut answer = api::call(plane, name, &arguments, true)?;
    Ok(answer.remove("data").unwrap_or_default())
}

pub fn list(questions: &Questions) -> ExitCode {
    questions.common.answer("questions", |report, project| {
        let mut plane = Plane::open(project)?;
        let arguments = json!({"task_id": questions.task, "limit": questions.limit});
        let open = call(&mut plane, "open_questions", arguments)?;
        describe_open(report, &open);
        report.value["project"] = json!(project.display().to_string());
        for (key, value) in open.as_object().into_iter().flatten() {
            report.value[key] = value.clone();
        }
        Ok::<_, StoreError>(())
    })
}

fn describe_open(report: &mut Report, open: &Value) {
    let listed = entries(&open["questions"]);
    report.line(format!("Open questions: {}", open["total"]));
    if let Some(why) = open["unexamined"].as_str() {
        report.line(format!("Contradictions were not looked for: {why}"));
    }
    if listed.is_empty() {
        return;
    }
    report.line(plain(&open["reading"]));
    for question in listed {
        report.line("");
        describe(report, question);
    }
    report.line("");
    if open["truncated"] == true {
        report.line(format!(
            "Only the first {} are here. Name a task or a larger --limit, up to {MAX_OPEN}.",
            listed.len()
        ));
    }
    report.line(
        "The owner answers with `adk answer QUESTION --fingerprint FINGERPRINT --option OPTION \
         --reason REASON`.",
    );
}

fn describe(report: &mut Report, question: &Value) {
    report.line(format!(
        "{}: {}",
        plain(&question["id"]),
        plain(&question["question"])
    ));
    report.line(format!(
        "  Fingerprint: {}",
        plain(&question["fingerprint"])
    ));
    if !entries(&question["reasons"]).is_empty() {
        report.line(format!("  Reasons: {}", joined(&question["reasons"])));
    }
    let concerns = entries(&question["concerns"]);
    for record in concerns {
        report.line(format!(
            "  About {} {}: {}",
            plain(&record["type"]),
            plain(&record["id"]),
            record["title"]
        ));
        if record["statement"] != "" {
            report.line(format!("    It says: {}", record["statement"]));
        }
        report.line(format!("    {}", standing(record)));
    }
    more(report, concerns.len(), &question["concerns_total"]);
    let options = entries(&question["options"]);
    for option in options {
        let text = if option["takes_text"] == true {
            " (needs --text)"
        } else {
            ""
        };
        report.line(format!(
            "  Option {}{text}: {}",
            plain(&option["option"]),
            plain(&option["consequence"])
        ));
    }
    more(report, options.len(), &question["options_total"]);
    let answers = entries(&question["answers"]);
    for answer in answers {
        report.line(format!(
            "  Proposed, not confirmed: {}",
            plain(&answer["id"])
        ));
        describe_answer(report, answer);
    }
    more(report, answers.len(), &question["answers_total"]);
}

fn more(report: &mut Report, shown: usize, total: &Value) {
    let total = total.as_u64().unwrap_or(0);
    let left = total.saturating_sub(shown as u64);
    if left > 0 {
        report.line(format!("  and {left} more like these that are not shown"));
    }
}

/// Who stands behind a record, and where its text was written.
fn standing(record: &Value) -> String {
    let origin = &record["origin"];
    let origin = match origin["repo"].as_str() {
        Some(repo) => format!(
            "written outside ADK, in {repo} as {} at {}",
            plain(&origin["node_id"]),
            plain(&origin["commit"])
        ),
        None => format!("origin {}", plain(origin)),
    };
    format!(
        "Authority {}, observation {}, {origin}",
        plain(&record["authority"]),
        plain(&record["observation"])
    )
}

fn describe_answer(report: &mut Report, answer: &Value) {
    report.line(format!(
        "    Option {}, by {}, because {}",
        plain(&answer["option"]),
        plain(&answer["proposed_by"]),
        answer["reason"]
    ));
    if !answer["text"].is_null() {
        report.line(format!("    Text: {}", answer["text"]));
    }
}

pub fn answer(answer: &Answer) -> ExitCode {
    answer
        .common
        .answer("answer", |report, project| decide(report, project, answer))
}

fn decide(report: &mut Report, project: &Path, given: &Answer) -> Result<(), Failure> {
    let mut plane = Plane::open(project)?;
    let arguments = json!({"task_id": given.task, "limit": MAX_OPEN});
    let open = call(&mut plane, "open_questions", arguments)?;
    let mut listed = entries(&open["questions"]).iter();
    let question = listed.find(|question| question["id"] == given.question.as_str());

    // Done first in a copy, also when it is to be applied: a refusal leaves nothing behind.
    let mut copy = Copy::of(&plane)?;
    // The questions of a task depend on files of the project too, which are only read.
    copy.plane.env = plane.env.clone();
    let rehearsed = given.confirm(&mut copy.plane)?;
    let records = differences(&plane.store, &copy.plane.store)?;
    let affected: Vec<Value> = entries(&rehearsed["affected"])
        .iter()
        .map(|id| Ok(named(&plane.store.get(&plain(id), None)?)))
        .collect::<Result<_, StoreError>>()?;
    drop(copy);

    let mut answer = rehearsed["answer"].clone();
    if given.apply {
        answer = given.confirm(&mut plane)?["answer"].clone();
    } else {
        // These exist only in the copy.
        answer["outcome"] = Value::Null;
        answer["id"] = json!(given.proposal);
    }

    report.line(format!("Project: {}", project.display()));
    match question {
        Some(question) => describe(report, question),
        None => report.line(format!(
            "{} is not among the first {MAX_OPEN} questions, so it is not shown here",
            given.question
        )),
    }
    report.line("");
    report.line("The answer to confirm:");
    describe_answer(report, &answer);
    if given.proposal.is_some() {
        report.line(format!("    Your reason: {}", json!(given.reason)));
    }
    report.line("What it does in ADK:");
    for record in records.iter().take(SHOWN) {
        describe_difference(report, record);
    }
    more(report, records.len().min(SHOWN), &json!(records.len()));
    if !affected.is_empty() {
        report.line("These need, directly or not, what is retired:");
    }
    for record in affected.iter().take(SHOWN) {
        let (kind, id) = (plain(&record["type"]), plain(&record["id"]));
        report.line(format!("  {kind} {id}: {}", record["title"]));
    }
    more(report, affected.len().min(SHOWN), &json!(affected.len()));
    report.line(if given.apply {
        format!(
            "Done. {} is confirmed as the owner's answer; outcome {}.",
            plain(&answer["id"]),
            plain(&answer["outcome"])
        )
    } else {
        "Nothing was written. If you are the owner and this is your decision, repeat the \
         command with --apply."
            .into()
    });

    report.value["project"] = json!(project.display().to_string());
    report.value["applied"] = json!(given.apply);
    report.value["question"] = json!(question);
    report.value["answer"] = answer;
    report.value["records"] = json!(records);
    report.value["affected"] = json!(affected);
    Ok(())
}

impl Answer {
    /// Stores the answer, unless it is one that was proposed, and confirms it.
    fn confirm(&self, plane: &mut Plane) -> Result<Value, Failure> {
        let id = match &self.proposal {
            Some(id) => self.check(&plane.store.get(id, Some(ANSWER))?, id)?,
            None => {
                let arguments = json!({
                    "question_id": self.question, "fingerprint": self.fingerprint,
                    "option": self.option, "text": self.text, "reason": self.reason,
                    "task_id": self.task,
                });
                plain(&call(plane, "propose_answer", arguments)?["id"])
            }
        };
        let arguments = json!({"identifier": id, "reason": self.reason});
        call(plane, "confirm_answer", arguments).map_err(|error| {
            let mut failure = Failure::from(error);
            if self.proposal.is_none() {
                failure.message += "; your answer was not confirmed and changed nothing";
            }
            failure
        })
    }

    /// The proposal has to be about the question the owner read, as they read it.
    fn check(&self, proposal: &Record, id: &str) -> Result<String, Failure> {
        let refusal = if proposal["question_id"] != self.question.as_str() {
            ("INVALID_ANSWER", "The proposal answers another question")
        } else if proposal["fingerprint"] != self.fingerprint.as_str() {
            (
                "STALE_ANSWER",
                "The proposal was made for the question as it was at another time",
            )
        } else {
            return Ok(id.into());
        };
        Err(Failure {
            code: refusal.0,
            message: refusal.1.into(),
        })
    }
}

type Stored = HashMap<String, (String, i64, Record)>;

fn stored(store: &Store) -> Result<Stored, StoreError> {
    let query = "SELECT id,kind,version,payload FROM records";
    let mut statement = store.connection().prepare(query)?;
    let mut rows = statement.query([])?;
    let mut found = Stored::new();
    while let Some(row) = rows.next()? {
        let payload: String = row.get(3)?;
        let record = serde_json::from_str(&payload)?;
        found.insert(row.get(0)?, (row.get(1)?, row.get(2)?, record));
    }
    Ok(found)
}

/// The records that are new or have another version in `after`.
fn differences(before: &Store, after: &Store) -> Result<Vec<Value>, StoreError> {
    let (before, after) = (stored(before)?, stored(after)?);
    let mut found = Vec::new();
    for (id, (kind, version, record)) in &after {
        let old = before.get(id);
        if old.is_some_and(|(_, old, _)| old == version) {
            continue;
        }
        let mut changes = Record::new();
        for field in FIELDS {
            let was = old.and_then(|(_, _, old)| old.get(field));
            let is = record.get(field);
            if old.is_some() && was != is {
                changes.insert(field.into(), json!({"before": was, "after": is}));
            }
        }
        found.push(json!({
            "action": if old.is_some() { "change" } else { "add" }, "kind": kind,
            // The id of a new record is only known once it is written.
            "id": old.map(|_| id), "title": record.get("name"), "changes": changes,
        }));
    }
    found.sort_by_key(|record| {
        let part = |key: &str| plain(&record[key]);
        (record["id"].is_null(), part("kind"), part("id"))
    });
    Ok(found)
}

fn named(record: &Record) -> Value {
    let field = |key: &str| record.get(key).cloned().unwrap_or_default();
    json!({"id": field("id"), "type": field("type"), "title": field("name")})
}

fn describe_difference(report: &mut Report, record: &Value) {
    let kind = plain(&record["kind"]);
    if record["id"].is_null() {
        return report.line(format!("  add     {kind}"));
    }
    report.line(format!("  change  {kind} {}", plain(&record["id"])));
    for (field, change) in record["changes"].as_object().into_iter().flatten() {
        report.line(format!(
            "    {field}: {} -> {}",
            change["before"], change["after"]
        ));
    }
}
