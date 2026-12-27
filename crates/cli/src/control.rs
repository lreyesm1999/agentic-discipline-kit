//! `agentic`: the local control plane.

use adk_assurance::json::encode;
use adk_assurance_plane::commands::{
    Agent, Assurance, Command, Shell, Task, Work, exit_code, refusal,
};
use adk_assurance_plane::host::Host;
use adk_assurance_plane::{Plane, StoreError, console, server};
use clap::ArgMatches;
use serde_json::Value;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

fn text(args: &ArgMatches, name: &str) -> String {
    maybe(args, name).unwrap_or_default()
}

fn maybe(args: &ArgMatches, name: &str) -> Option<String> {
    args.get_one::<String>(name).cloned()
}

fn path(args: &ArgMatches, name: &str) -> Option<PathBuf> {
    args.get_one::<PathBuf>(name).cloned()
}

fn needed(args: &ArgMatches, name: &str) -> PathBuf {
    path(args, name).unwrap_or_default()
}

fn all(args: &ArgMatches, name: &str) -> Vec<String> {
    args.get_many::<String>(name)
        .map(|values| values.cloned().collect())
        .unwrap_or_default()
}

fn number(args: &ArgMatches, name: &str) -> i64 {
    args.get_one::<i64>(name).copied().unwrap_or_default()
}

/// What was asked for; `None` for the two commands that go on until they are stopped.
pub fn command(group: &str, args: &ArgMatches) -> Option<Command> {
    Some(match group {
        "adopt" => Command::Adopt {
            path: needed(args, "path"),
            dry_run: args.get_flag("dry_run"),
        },
        "status" => Command::Status,
        "doctor" => Command::Doctor,
        "reconcile" => Command::Reconcile,
        "preflight" => Command::Preflight {
            repair: !args.get_flag("no_repair"),
            deep: !args.get_flag("fast"),
        },
        "work" => Command::Work(Work {
            action: text(args, "action"),
            request: text(args, "request"),
            task: maybe(args, "task"),
            session_file: path(args, "session_file"),
            reason: text(args, "reason"),
            summary: all(args, "summary"),
            next_action: maybe(args, "next_action"),
            paths: all(args, "paths"),
            why: text(args, "why"),
            points: all(args, "points"),
            untested: all(args, "untested"),
            agent: text(args, "agent"),
            capabilities: all(args, "capabilities"),
            no_claim: args.get_flag("no_claim"),
            session_out: path(args, "session_out"),
        }),
        "api" => Command::Api {
            operation: text(args, "operation"),
            input: path(args, "input"),
            session_file: path(args, "session_file"),
        },
        "task" => Command::Task(Task {
            action: text(args, "action"),
            identifier: maybe(args, "identifier"),
            input: path(args, "input"),
            session_file: path(args, "session_file"),
            reason: maybe(args, "reason"),
            budget: number(args, "budget"),
        }),
        "agent" => Command::Agent(Agent {
            action: text(args, "action"),
            name: text(args, "name"),
            capabilities: text(args, "capabilities"),
            session_file: path(args, "session_file"),
            task: maybe(args, "task"),
        }),
        "knowledge" => Command::Knowledge {
            action: text(args, "action"),
            value: text(args, "value"),
            graph: maybe(args, "graph"),
            historical: args.get_flag("historical"),
        },
        "discovery" => Command::Discovery,
        "evidence" => Command::Evidence,
        "evolution" => Command::Evolution,
        "plan" => Command::PlanAudit {
            input: needed(args, "input"),
        },
        "assurance" => Command::Assurance(Assurance {
            action: text(args, "action"),
            identifier: maybe(args, "identifier"),
            session_file: path(args, "session_file"),
            reason: maybe(args, "reason"),
            authorization: maybe(args, "authorization"),
            decision: maybe(args, "decision"),
            rejected: args.get_flag("rejected"),
            compile: args.get_flag("compile"),
            dry_run: args.get_flag("dry_run"),
        }),
        "readiness" => Command::Readiness {
            identifier: text(args, "identifier"),
        },
        "context" => Command::ContextAudit {
            identifier: text(args, "identifier"),
            budget: number(args, "budget"),
        },
        "migrate" => Command::Migrate {
            input: needed(args, "input"),
            dry_run: args.get_flag("dry_run"),
        },
        "backup" => Command::Backup {
            path: needed(args, "path"),
        },
        "rollback" => Command::Rollback {
            identifier: text(args, "identifier"),
            reason: text(args, "reason"),
        },
        _ => return None,
    })
}

/// Runs what was asked for and returns the exit code.
pub fn run(matches: &ArgMatches, host: Arc<dyn Host>) -> u8 {
    let root = needed(matches, "root");
    let (group, args) = matches.subcommand().expect("a subcommand is required");
    let outcome = match command(group, args) {
        None => endless(group, args, root, host).map(|()| (None, 0)),
        Some(asked) => {
            let shell = Shell::new(root, host);
            shell.run(&asked).and_then(|answer| {
                let shown = shell.render(&asked, &answer, args.get_flag("json"))?;
                Ok((Some(shown), exit_code(&answer)))
            })
        }
    };
    let (shown, code) =
        outcome.unwrap_or_else(|error| (Some(encode(&Value::Object(refusal(&error)))), 2));
    if let Some(shown) = shown
        && let Err(error) = writeln!(std::io::stdout(), "{shown}")
        // Who reads the output may stop early, as `head` does.
        && error.kind() != std::io::ErrorKind::BrokenPipe
    {
        eprintln!("agentic: the answer could not be written: {error}");
        return 2;
    }
    code
}

fn endless(
    group: &str,
    args: &ArgMatches,
    root: PathBuf,
    host: Arc<dyn Host>,
) -> Result<(), StoreError> {
    let mut plane = Plane::open(&root)?;
    plane.host = Some(host);
    if group == "mcp" {
        server::serve(
            &mut plane,
            std::io::stdin().lock(),
            std::io::stdout().lock(),
        )?;
        return Ok(());
    }
    let port = u16::try_from(number(args, "port"))
        .map_err(|_| std::io::Error::other("the port must be from 0 to 65535"))?;
    let listener = console::bind(port)?;
    let address = listener.local_addr()?;
    eprintln!("Project console: http://{address}");
    console::serve(&listener, &plane.env.root)?;
    Ok(())
}
