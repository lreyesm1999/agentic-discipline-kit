//! `adk-mcp [project]`: the control plane of an adopted project as an MCP server on stdio.
//! It has no `Host`, so it does not offer `doctor`; a program with one calls `server::serve`.

use adk_assurance_plane::{Plane, server};
use std::path::PathBuf;
use std::process::ExitCode;

fn serve(plane: &mut Plane) -> std::io::Result<()> {
    server::serve(plane, std::io::stdin().lock(), std::io::stdout().lock())
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if arguments.len() > 1
        || arguments
            .iter()
            .any(|a| a.to_string_lossy().starts_with('-'))
    {
        eprintln!("usage: adk-mcp [project]");
        return ExitCode::from(2);
    }
    let root = arguments.first().map_or(PathBuf::from("."), PathBuf::from);
    let served = Plane::open(&root)
        .map_err(|error| error.to_string())
        .and_then(|mut plane| serve(&mut plane).map_err(|error| error.to_string()));
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("adk-mcp: {}: {error}", root.display());
            ExitCode::FAILURE
        }
    }
}
