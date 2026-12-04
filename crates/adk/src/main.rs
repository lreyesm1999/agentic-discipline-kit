mod event;
mod install;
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
    /// Export events in ingestion order as JSON Lines.
    Export {
        #[arg(long, default_value_t = 100, value_parser = clap::value_parser!(u16).range(1..=1000))]
        limit: u16,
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
    },
    /// Copy this binary into the per-user executable directory.
    Install {
        #[arg(long)]
        bin_dir: Option<PathBuf>,
    },
    /// Remove a matching copy installed from this package.
    Uninstall {
        #[arg(long)]
        bin_dir: Option<PathBuf>,
    },
}

fn run(cli: Cli) -> Result<()> {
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
            println!("{}", json!({"mode": "observer", "events": count}));
        }
        Command::Observe { input } => {
            let source = BufReader::new(File::open(input)?);
            let (inserted, duplicates) = store::import(&database()?, source)?;
            println!(
                "{}",
                json!({"inserted": inserted, "duplicates": duplicates})
            );
        }
        Command::Export { limit } => store::export(&database()?, limit, io::stdout().lock())?,
        Command::Ui {
            demo,
            port,
            no_open,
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
            web::serve(database, port, demo, no_open)?;
        }
        Command::Install { bin_dir } => install::manage(bin_dir, false)?,
        Command::Uninstall { bin_dir } => install::manage(bin_dir, true)?,
    }
    Ok(())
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
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("adk: {error}");
            ExitCode::FAILURE
        }
    }
}
