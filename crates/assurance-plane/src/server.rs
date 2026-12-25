//! `mcp.serve`: one JSON message per line until the input ends.

use crate::Plane;
use adk_assurance::mcp::{MAX_MESSAGE, Session};
use std::io::{BufRead, Read, Write};

/// The longest message there can be, at four bytes for each character.
const LONGEST: u64 = 4 * MAX_MESSAGE as u64;

/// Serves the operations of a worker over this plane. Those of `api::HOSTED` are offered
/// when the plane has its host.
pub fn serve(
    plane: &mut Plane,
    mut input: impl BufRead,
    mut output: impl Write,
) -> std::io::Result<()> {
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
