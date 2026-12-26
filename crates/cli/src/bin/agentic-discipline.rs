//! `agentic-discipline`: the installation and the deterministic gates.

use adk_cli::{kit, parser::parser};
use std::process::ExitCode;

fn main() -> ExitCode {
    let matches = parser("agentic-discipline").get_matches();
    ExitCode::from(kit::run(&matches))
}
