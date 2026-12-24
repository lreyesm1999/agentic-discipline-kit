//! `adk-mcp [project]`: the control plane of an adopted project as an MCP server on stdio.

use adk_assurance::mcp::{MAX_MESSAGE, Session};
use adk_assurance_plane::Plane;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;

/// The longest message there can be, at four bytes for each character.
const LONGEST: u64 = 4 * MAX_MESSAGE as u64;

fn serve(plane: &mut Plane) -> std::io::Result<()> {
    let (mut input, mut output) = (std::io::stdin().lock(), std::io::stdout().lock());
    let mut session = Session::new();
    loop {
        let mut line = Vec::new();
        if input
            .by_ref()
            .take(LONGEST + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        // Whatever is left of an endless line is dropped without being kept in memory.
        if line.len() as u64 > LONGEST && !line.ends_with(b"\n") {
            input.skip_until(b'\n')?;
        }
        if let Some(answer) = session.handle_line(&String::from_utf8_lossy(&line), plane) {
            output.write_all(answer.as_bytes())?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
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
