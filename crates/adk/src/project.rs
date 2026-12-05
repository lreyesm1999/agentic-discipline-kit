use serde::{Deserialize, Serialize};

use crate::Result;

const ROADMAP: &str = include_str!("../../../docs/execution/TASKS.json");
const RUNS: &str = include_str!("../../../docs/execution/evidence/RUNS.json");
const CHECKPOINTS: &str = include_str!("../../../docs/execution/CHECKPOINTS.jsonl");

#[derive(Deserialize)]
struct Catalog {
    tasks: Vec<Task>,
}

#[derive(Deserialize)]
struct Ledger {
    runs: Vec<Run>,
}

#[derive(Deserialize, Serialize)]
struct Task {
    id: String,
    phase: u8,
    objective: String,
    scope: String,
    dependencies: Vec<String>,
    risk: String,
    acceptance: Vec<String>,
    verifiers: Vec<String>,
    evidence: Vec<String>,
    status: String,
    blockers: Vec<String>,
    next_action: String,
}

#[derive(Deserialize, Serialize)]
struct Run {
    id: String,
    tool: String,
    exit_code: i32,
    timestamp: String,
    observed: String,
}

#[derive(Deserialize, Serialize)]
struct Checkpoint {
    id: String,
    phase: u8,
    status: String,
    date: Option<String>,
    summary: String,
}

#[derive(Serialize)]
pub struct Overview {
    id: &'static str,
    name: &'static str,
    tasks: Vec<Task>,
    runs: Vec<Run>,
    checkpoints: Vec<Checkpoint>,
}

pub fn overview() -> Result<Overview> {
    let catalog: Catalog = serde_json::from_str(ROADMAP)?;
    let ledger: Ledger = serde_json::from_str(RUNS)?;
    let checkpoints = CHECKPOINTS
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<_>>>()?;
    Ok(Overview {
        id: "agentic-discipline-kit",
        name: "Agentic Discipline 3.0",
        tasks: catalog.tasks,
        runs: ledger.runs,
        checkpoints,
    })
}
