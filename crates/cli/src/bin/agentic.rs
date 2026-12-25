//! `agentic`: the project's control plane.

use adk_cli::{control, host::Kit, parser::parser};
use std::process::ExitCode;
use std::sync::Arc;

fn main() -> ExitCode {
    let matches = parser("agentic").get_matches();
    ExitCode::from(control::run(&matches, Arc::new(Kit)))
}
