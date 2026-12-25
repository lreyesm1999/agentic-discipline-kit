//! The deterministic gates of Agentic Discipline, ported from the Python runtime
//! (`agentic_discipline`): git, `integrity`, the protected paths, `quality`, `crap`,
//! `risk`, `acceptance`, `requirements`, `evidence`, `evolution` and `verifier`, and the
//! commands of `cli.py` over them.
//!
//! Every module has functions that answer with data; [`command`] turns them into what a
//! subcommand prints and its exit code. Relative paths start at the working folder of the
//! process, as in Python. Checking a document against its schema is not done here: the
//! caller passes a [`Validate`], and a quality configuration that is already valid.
//!
//! `tests/differential.rs` compares all of it with Python. The differences are meant:
//!
//! - **Time limits.** Python kills the command and leaves what it started running; here
//!   everything the command started is killed (on Linux whatever still carries the mark in
//!   its environment, elsewhere its descendants).
//! - **Verifiers.** `python` as a verifier's command has to exist: Python always found its
//!   own interpreter. The recorded toolchain is this program, not a Python version.
//! - **Registering a verifier** leaves nothing behind when it fails, and refuses a package
//!   that contains the project's own verification folder, which Python copies into itself.
//!   Modification times are not copied.
//! - **Files** are replaced whole instead of being rewritten in place.
//! - **JSON** holding integers beyond 64 bits, `NaN`, infinities or half a surrogate pair is
//!   refused in documents and ledgers. In the metrics of a gate all are read, and such a
//!   half is replaced by U+FFFD.
//! - **Metric patterns** cannot name a character (`\N{...}`), and nest up to 200 groups.
//! - Where Python ends with a traceback ([`GateError::Crash`]) the exit code is the same
//!   and the error output is one line.

pub mod acceptance;
mod clock;
pub mod command;
pub mod crap;
pub mod error;
pub mod evidence;
pub mod evolution;
pub mod files;
pub mod git;
pub mod integrity;
pub mod json;
pub mod pattern;
pub mod process;
pub mod quality;
pub mod requirements;
pub mod risk;
pub mod shell;
pub mod text;
pub mod unicode;
pub mod verifier;

pub use error::{GateError, Result};

/// `validation.validate_schema(data, schema_name)`: what is wrong with a document, or an
/// error if the schema cannot be read.
pub type Validate<'a> = &'a dyn Fn(&serde_json::Value, &str) -> Result<Vec<String>>;

pub(crate) fn verdict(passed: bool) -> &'static str {
    if passed { "PASS" } else { "FAIL" }
}
