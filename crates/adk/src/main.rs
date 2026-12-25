mod claude;
mod codex;
mod context;
mod copy;
mod event;
mod knowledge;
mod project;
mod questions;
mod report;
mod scan;
mod skills;
mod store;
mod web;

use std::env;
use std::error::Error;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::json;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Override the per-user location for the Observer database.
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create an Observer store or check an existing one.
    Setup,
    /// Print a local event count.
    Status,
    /// Import an explicit file of typed events as one transaction.
    Observe {
        #[arg(long)]
        input: PathBuf,
    },
    /// Observe Codex 0.151.0 to 0.173.x rollouts, read only and experimental.
    ObserveCodex {
        /// Read one explicitly selected rollout.
        #[arg(
            long,
            required_unless_present = "sessions_dir",
            conflicts_with = "sessions_dir"
        )]
        rollout: Option<PathBuf>,
        /// Read every rollout under a Codex sessions directory; without a value,
        /// $CODEX_HOME/sessions or ~/.codex/sessions.
        #[arg(long, value_name = "DIR", num_args = 0..=1)]
        sessions_dir: Option<Option<PathBuf>>,
        /// Keep polling for appended records and, with --sessions-dir, for new sessions.
        #[arg(long)]
        follow: bool,
    },
    /// Observe Claude Code 2.1.209 to 2.1.x session transcripts, read only and experimental.
    ObserveClaude {
        /// The Claude Code projects directory; by default $CLAUDE_CONFIG_DIR/projects or
        /// ~/.claude/projects.
        #[arg(long, value_name = "DIR")]
        projects_dir: Option<PathBuf>,
        /// Keep polling for appended records and new sessions.
        #[arg(long)]
        follow: bool,
    },
    /// Export events in ingestion order as JSON Lines.
    Export {
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=1000))]
        limit: Option<u16>,
        /// Stream all retained events.
        #[arg(long, conflicts_with = "limit")]
        all: bool,
    },
    /// Open the local Observer dashboard.
    Ui {
        /// Use an isolated store with synthetic sessions.
        #[arg(long)]
        demo: bool,
        /// Select a loopback port. Zero selects an available port.
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// Print the address without launching a browser.
        #[arg(long)]
        no_open: bool,
        /// Import Codex sessions while the dashboard runs, including new ones; without a
        /// value, $CODEX_HOME/sessions or ~/.codex/sessions.
        #[arg(long, value_name = "DIR", num_args = 0..=1, conflicts_with = "demo")]
        watch_codex: Option<Option<PathBuf>>,
        /// Import Claude Code sessions while the dashboard runs, including new ones; without a
        /// value, $CLAUDE_CONFIG_DIR/projects or ~/.claude/projects.
        #[arg(long, value_name = "DIR", num_args = 0..=1, conflicts_with = "demo")]
        watch_claude: Option<Option<PathBuf>>,
    },
    /// Find, install and remove skills: optional guidance texts for coding agents.
    Skills(skills::Skills),
    /// Bring knowledge from outside into the project's control plane.
    Knowledge(knowledge::Knowledge),
    /// Print the context a task needs, chosen by relevance under a budget. Read only.
    Context(context::Context),
    /// List what is unsettled in the project or around a task. Read only.
    Questions(questions::Questions),
    /// Answer a question as the project owner: plan it; with --apply, confirm it.
    Answer(questions::Answer),
}

// The skill engine makes JSON objects keep the order in which they are written. The
// Observer's output has always been in alphabetical order, so its objects are written so.
fn run(cli: Cli) -> Result<ExitCode> {
    let database = || -> Result<PathBuf> {
        let directory = match &cli.data_dir {
            Some(path) => path.clone(),
            None => user_data_dir()?,
        };
        Ok(directory.join("observer.sqlite3"))
    };
    match cli.command {
        Command::Setup => {
            store::setup(&database()?)?;
            println!("{}", json!({"mode": "observer", "schema_version": 1}));
        }
        Command::Status => {
            let count = store::event_count(&database()?)?;
            println!("{}", json!({"events": count, "mode": "observer"}));
        }
        Command::Observe { input } => {
            let source = BufReader::new(File::open(input)?);
            let (inserted, duplicates) = store::import(&database()?, source)?;
            println!(
                "{}",
                json!({"duplicates": duplicates, "inserted": inserted})
            );
        }
        Command::ObserveCodex {
            rollout,
            sessions_dir,
            follow,
        } => {
            let database = database()?;
            store::setup(&database)?;
            match (rollout, sessions_dir) {
                (Some(rollout), _) => codex::observe(&database, &rollout, follow)?,
                (None, Some(directory)) => {
                    let directory = directory.map_or_else(codex::default_sessions, Ok)?;
                    codex::observe_directory(&database, &directory, follow, true)?;
                }
                (None, None) => return Err("supply --rollout or --sessions-dir".into()),
            }
        }
        Command::ObserveClaude {
            projects_dir,
            follow,
        } => {
            let database = database()?;
            store::setup(&database)?;
            let directory = projects_dir.map_or_else(claude::default_projects, Ok)?;
            claude::observe_directory(&database, &directory, follow, true)?;
        }
        Command::Export { limit, all } => store::export(
            &database()?,
            if all {
                -1
            } else {
                i64::from(limit.unwrap_or(100))
            },
            io::stdout().lock(),
        )?,
        Command::Ui {
            demo,
            port,
            no_open,
            watch_codex,
            watch_claude,
        } => {
            let temporary = demo.then(tempfile::tempdir).transpose()?;
            let database = match &temporary {
                Some(directory) => directory.path().join("observer.sqlite3"),
                None => database()?,
            };
            store::setup(&database)?;
            if demo {
                store::import(&database, &include_bytes!("../dashboard/demo.jsonl")[..])?;
            }
            if let Some(directory) = watch_codex {
                let directory = directory.map_or_else(codex::default_sessions, Ok)?;
                let watched = database.clone();
                std::thread::spawn(move || {
                    if let Err(error) = codex::observe_directory(&watched, &directory, true, false)
                    {
                        eprintln!("adk: Codex import stopped: {error}");
                    }
                });
            }
            if let Some(directory) = watch_claude {
                let directory = directory.map_or_else(claude::default_projects, Ok)?;
                let watched = database.clone();
                std::thread::spawn(move || {
                    if let Err(error) = claude::observe_directory(&watched, &directory, true, false)
                    {
                        eprintln!("adk: Claude Code import stopped: {error}");
                    }
                });
            }
            web::serve(database, port, demo, no_open)?;
        }
        Command::Skills(skills) => return Ok(skills::run(&skills)),
        Command::Knowledge(knowledge) => return Ok(knowledge::run(&knowledge)),
        Command::Context(context) => return Ok(context::run(&context)),
        Command::Questions(questions) => return Ok(questions::list(&questions)),
        Command::Answer(answer) => return Ok(questions::answer(&answer)),
    }
    Ok(ExitCode::SUCCESS)
}

fn user_data_dir() -> Result<PathBuf> {
    let home = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or("the user data directory is unavailable; supply --data-dir")
    };
    #[cfg(windows)]
    let directory = home("LOCALAPPDATA")?.join("AgenticDiscipline/Observer");
    #[cfg(target_os = "macos")]
    let directory = home("HOME")?.join("Library/Application Support/AgenticDiscipline/Observer");
    #[cfg(all(unix, not(target_os = "macos")))]
    let directory = match env::var_os("XDG_DATA_HOME").map(PathBuf::from) {
        Some(path) if path.is_absolute() => path.join("adk"),
        _ => home("HOME")?.join(".local/share/adk"),
    };
    Ok(directory)
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("adk: {error}");
            ExitCode::FAILURE
        }
    }
}
