//! `agentic-discipline`: the installation and the deterministic gates.

use adk_gates::command::{self as gates, Answer};
use adk_gates::risk::Level;
use adk_gates::{GateError, Validate};
use adk_project::json::{Json, render};
use adk_project::{Error, adapters, bootstrap, doctor, migration, readiness, repair, validation};
use clap::ArgMatches;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The two crates tell the same failures apart with types of their own.
fn gate_error(error: Error) -> GateError {
    let text = error.to_string();
    match error {
        Error::Agentic(_) | Error::Control(_) => GateError::Agentic(text),
        _ => GateError::Other(text),
    }
}

fn validate(document: &Value, schema: &str) -> adk_gates::Result<Vec<String>> {
    validation::validate_schema(&Json::from(document), schema).map_err(gate_error)
}

struct Args<'a>(&'a ArgMatches);

impl Args<'_> {
    fn maybe(&self, name: &str) -> Option<&str> {
        self.0.get_one::<String>(name).map(String::as_str)
    }

    fn text(&self, name: &str) -> &str {
        self.maybe(name).unwrap_or_default()
    }

    fn path(&self, name: &str) -> PathBuf {
        self.text(name).into()
    }

    fn flag(&self, name: &str) -> bool {
        self.0.get_flag(name)
    }

    fn all(&self, name: &str) -> Vec<String> {
        let values = self.0.get_many::<String>(name);
        values.into_iter().flatten().cloned().collect()
    }

    fn float(&self, name: &str) -> f64 {
        self.0.get_one(name).copied().unwrap_or_default()
    }

    fn number(&self, name: &str) -> i64 {
        self.0.get_one(name).copied().unwrap_or_default()
    }
}

/// What a report prints: itself with `--json`, or `text` for a person.
fn shown(args: &Args, report: &Value, text: String, code: i32) -> Answer {
    let json = args.flag("json");
    Answer {
        code,
        stdout: if json { render(report) + "\n" } else { text },
        stderr: String::new(),
    }
}

fn printed(report: &Value) -> Answer {
    Answer {
        code: 0,
        stdout: render(report) + "\n",
        stderr: String::new(),
    }
}

fn setup(name: &str, args: &Args) -> adk_project::Result<Answer> {
    let here = || std::env::current_dir().map_err(|error| Error::Os(error.to_string()));
    Ok(match name {
        "doctor" => {
            let options = doctor::Options {
                config: args.maybe("config").map(PathBuf::from),
                check_tools: args.flag("check_tools"),
                fast: args.flag("fast"),
            };
            let report = doctor::doctor(&here()?, &options)?;
            let text = readiness::render(&report["readiness"]);
            shown(args, &report, text, repair::exit_code(&report))
        }
        "repair" => {
            let root = doctor::doctor_root(&here()?)?;
            let report = repair::apply(&root, args.flag("dry_run"), !args.flag("fast"))?;
            let text = repair::render(&report);
            shown(args, &report, text, repair::exit_code(&report))
        }
        "init" => {
            let adapters = args.all("adapter");
            let options = bootstrap::Options {
                profiles: args.all("profile"),
                profile_files: args.all("profile_file").iter().map(Into::into).collect(),
                force: args.flag("force"),
                max_depth: args.number("max_depth"),
                adapters: (!adapters.is_empty()).then_some(adapters),
                dry_run: args.flag("dry_run"),
                adopt: match (args.flag("no_adopt"), args.flag("adopt")) {
                    (true, _) => Some(false),
                    (false, true) => Some(true),
                    (false, false) => None,
                },
                rules_only: args.flag("rules_only"),
            };
            let report = bootstrap::initialize_project(&args.path("target"), &options)?;
            let text = if args.flag("json") {
                String::new()
            } else {
                bootstrap::render(&report)?
            };
            shown(args, &report, text, bootstrap::exit_code(&report))
        }
        "migrate" => printed(&migration::migrate(
            &args.path("project_root"),
            args.text("to"),
            args.flag("force"),
            args.flag("prune"),
        )?),
        "sync" => {
            let root = args.path("project_root");
            let report = adapters::sync(&root, &args.all("adapter"), args.flag("dry_run"))?;
            let text = adapters::render(&report, &root)?;
            shown(args, &report, text, 0)
        }
        _ => printed(&adapters::list(&args.path("project_root"))?),
    })
}

fn quality(args: &Args) -> Answer {
    let path = args.text("config");
    match validation::load_quality_config(Path::new(path)) {
        Ok(config) => gates::quality(&config.to_value(), path, args.maybe("artifacts")),
        Err(error) => gates::failed(&gate_error(error)),
    }
}

fn verifier(args: &ArgMatches, valid: Validate<'_>) -> Answer {
    let (action, args) = args.subcommand().expect("a subcommand is required");
    let args = Args(args);
    let root = args.text("project_root");
    match action {
        "list" => gates::verifier_list(root, valid),
        "inspect" => gates::verifier_inspect(root, args.text("verifier_id"), valid),
        "validate" => {
            gates::verifier_validate(root, args.maybe("verifier_id"), args.maybe("path"), valid)
        }
        "register" => gates::verifier_register(root, args.text("path"), valid),
        _ => gates::verifier_protect(root, args.text("verifier_id"), valid),
    }
}

/// The answer to a command line that was already understood.
pub fn answer(matches: &ArgMatches) -> Answer {
    let (name, matches) = matches.subcommand().expect("a subcommand is required");
    let args = Args(matches);
    let valid: Validate<'_> = &validate;
    match name {
        "crap" => gates::crap(
            args.float("complexity"),
            args.float("coverage"),
            args.float("max"),
        ),
        "compile-acceptance" => {
            gates::compile_acceptance(args.text("input"), args.text("output"), valid)
        }
        "graph-check" => gates::graph_check(
            args.text("graph"),
            args.flag("check_paths"),
            args.flag("complete"),
            valid,
        ),
        "risk" => gates::risk(
            args.text("base_ref"),
            args.maybe("weights"),
            args.maybe("fail_at").and_then(Level::parse),
        ),
        "integrity" => gates::integrity(args.text("base_ref"), valid),
        "protected" => gates::protected(args.text("base_ref")),
        "quality" => quality(&args),
        "evidence" => gates::evidence(
            args.text("ledger"),
            args.text("artifact"),
            args.text("tool"),
            args.text("executed_command"),
            args.number("exit_code"),
        ),
        "evidence-verify" => {
            gates::evidence_verify(args.text("ledger"), args.flag("check_artifacts"))
        }
        "verify" => gates::verify(args.text("project_root"), args.maybe("verifier_id"), valid),
        "verifier" => verifier(matches, valid),
        "hygiene" => gates::hygiene(args.text("project_root"), args.maybe("base_ref"), valid),
        _ => {
            let (name, args) = match matches.subcommand() {
                Some((action, nested)) => (action, Args(nested)),
                None => (name, args),
            };
            setup(name, &args).unwrap_or_else(|error| gates::failed(&gate_error(error)))
        }
    }
}

/// Runs what was asked for and returns the exit code.
pub fn run(matches: &ArgMatches) -> u8 {
    let answer = answer(matches);
    eprint!("{}", answer.stderr);
    if let Err(error) = std::io::stdout().write_all(answer.stdout.as_bytes())
        // Who reads the output may stop early, as `head` does.
        && error.kind() != std::io::ErrorKind::BrokenPipe
    {
        eprintln!("agentic-discipline: the answer could not be written: {error}");
        return 2;
    }
    u8::try_from(answer.code).unwrap_or(2)
}
