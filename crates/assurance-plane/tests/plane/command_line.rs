//! `commands::Shell` behind the words that v2's command line takes, for the `cli` steps.
//! The real parser is the program's; this one takes only what the scripts write.

use crate::common::{World, open_in};
use adk_assurance_plane::adopt::adopt_with;
use adk_assurance_plane::commands::{Agent, Assurance, Command, Shell, Task, Work};
use adk_assurance_plane::commands::{exit_code, refusal};
use adk_assurance_plane::host::Host;
use adk_assurance_plane::{Record, Result};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The words of a command: its positions, and its options with their values.
struct Words {
    plain: Vec<String>,
    options: Vec<(String, String)>,
}

const SWITCHES: [&str; 9] = [
    "--json",
    "--dry-run",
    "--no-repair",
    "--fast",
    "--no-claim",
    "--historical",
    "--rejected",
    "--compile",
    "--accepted",
];

impl Words {
    fn new(words: &[String]) -> Words {
        let (mut plain, mut options) = (Vec::new(), Vec::new());
        let mut words = words.iter();
        while let Some(word) = words.next() {
            if SWITCHES.contains(&word.as_str()) {
                options.push((word.clone(), String::new()));
            } else if word.starts_with("--") {
                options.push((word.clone(), words.next().expect("a value").clone()));
            } else {
                plain.push(word.clone());
            }
        }
        Words { plain, options }
    }

    fn at(&self, index: usize) -> Option<String> {
        self.plain.get(index).cloned()
    }

    fn word(&self, index: usize) -> String {
        self.at(index).unwrap_or_default()
    }

    fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(option, _)| option == name)
    }

    fn all(&self, name: &str) -> Vec<String> {
        let named = self.options.iter().filter(|(option, _)| option == name);
        named.map(|(_, value)| value.clone()).collect()
    }

    fn option(&self, name: &str) -> Option<String> {
        self.all(name).pop()
    }

    fn path(&self, name: &str) -> Option<PathBuf> {
        self.option(name).map(PathBuf::from)
    }

    fn budget(&self) -> i64 {
        let budget = self.option("--budget");
        budget.map_or(16_000, |budget| budget.parse().expect("a number"))
    }
}

fn command(words: &Words) -> Command {
    let or = |name: &str, default: &str| words.option(name).unwrap_or_else(|| default.into());
    match words.word(0).as_str() {
        "adopt" => Command::Adopt {
            path: words.word(1).into(),
            dry_run: words.has("--dry-run"),
        },
        "status" => Command::Status,
        "doctor" => Command::Doctor,
        "reconcile" => Command::Reconcile,
        "preflight" => Command::Preflight {
            repair: !words.has("--no-repair"),
            deep: !words.has("--fast"),
        },
        "work" => Command::Work(Work {
            action: words.word(1),
            request: words.word(2),
            task: words.option("--task"),
            session_file: words.path("--session-file"),
            reason: or("--reason", &Work::default().reason),
            summary: words.all("--summary"),
            next_action: words.option("--next-action"),
            paths: words.all("--path"),
            why: or("--why", ""),
            points: words.all("--point"),
            untested: words.all("--untested"),
            agent: or("--agent", &Work::default().agent),
            capabilities: words.all("--capability"),
            no_claim: words.has("--no-claim"),
            session_out: words.path("--session-out"),
        }),
        "api" => Command::Api {
            operation: words.word(1),
            input: words.path("--input"),
            session_file: words.path("--session-file"),
        },
        "task" => Command::Task(Task {
            action: words.word(1),
            identifier: words.at(2),
            input: words.path("--input"),
            session_file: words.path("--session-file"),
            reason: words.option("--reason"),
            budget: words.budget(),
        }),
        "agent" => Command::Agent(Agent {
            action: words.word(1),
            name: or("--name", &Agent::default().name),
            capabilities: or("--capabilities", &Agent::default().capabilities),
            session_file: words.path("--session-file"),
            task: words.option("--task"),
        }),
        "knowledge" => Command::Knowledge {
            action: words.word(1),
            value: words.word(2),
            graph: words.option("--graph"),
            historical: words.has("--historical"),
        },
        "discovery" => Command::Discovery,
        "evidence" => Command::Evidence,
        "evolution" => Command::Evolution,
        "plan" => Command::PlanAudit {
            input: words.path("--input").expect("an input"),
        },
        "assurance" => Command::Assurance(Assurance {
            action: words.word(1),
            identifier: words.at(2),
            session_file: words.path("--session-file"),
            reason: words.option("--reason"),
            authorization: words.option("--authorization"),
            decision: words.option("--decision"),
            rejected: words.has("--rejected"),
            compile: words.has("--compile"),
            dry_run: words.has("--dry-run"),
        }),
        "readiness" => Command::Readiness {
            identifier: words.word(1),
        },
        "context" => Command::ContextAudit {
            identifier: words.word(2),
            budget: words.budget(),
        },
        "migrate" => Command::Migrate {
            input: words.path("--input").expect("an input"),
            dry_run: words.has("--dry-run"),
        },
        "backup" => Command::Backup {
            path: words.word(1).into(),
        },
        "rollback" => Command::Rollback {
            identifier: words.word(1),
            reason: or("--reason", ""),
        },
        other => panic!("unknown command {other}"),
    }
}

fn shown(shell: &Shell, words: &Words) -> Result<(u8, String)> {
    let command = command(words);
    let result = shell.run(&command)?;
    let text = shell.render(&command, &result, words.has("--json"))?;
    Ok((exit_code(&result), text))
}

/// What a `cli` step answers: the exit code, the text and the same as JSON.
pub fn run(root: &Path, world: &Arc<World>, host: Arc<dyn Host>, words: &[String]) -> Value {
    let root_text = root.to_string_lossy();
    let place = |word: &String| {
        word.replace("{root}", &root_text)
            .replace("{side}", &format!("{root_text}.side"))
    };
    let words = Words::new(&words.iter().map(place).collect::<Vec<_>>());
    let mut shell = Shell::new(root.to_path_buf(), host);
    let opening = world.clone();
    shell.open = Box::new(move |root| open_in(root, &opening));
    let adopting = world.clone();
    shell.adopt = Box::new(move |root, dry_run| {
        let (clock, ids) = adopting.sources();
        adopt_with(root, dry_run, Some(clock), Some(ids))
    });
    let (exit, output) = shown(&shell, &words).unwrap_or_else(|error| {
        let refusal: Record = refusal(&error);
        (2, adk_assurance::json::encode(&refusal.into()))
    });
    // `print` ends the line.
    let mut output = format!("{output}\n");
    let mut data: Value = serde_json::from_str(&output).unwrap_or_default();
    if data["code"] == "OPERATION_FAILED" {
        data["message"] = Value::Null;
        output = String::new();
    }
    json!({"exit": exit, "output": output, "json": data})
}
