//! Project setup of the Agentic Discipline Kit: `init`, `adapters`, `doctor`, `repair`,
//! `migrate` and `preflight`, ported from the Python modules of the same names.
//!
//! The functions return data (`serde_json::Value`, with the keys in the order of Python), and
//! a `render` function beside each gives the text that a person reads. A JSON report is
//! printed with [`json::render`]. A failure is an [`Error`], printed with [`Error::report`].
//!
//! # Differences from Python, all on purpose
//!
//! What is installed and validated against:
//! - The payload and the schemas are inside the executable. There is no
//!   `AGENTIC_DISCIPLINE_CONTRACT_ROOT`, and a `schemas/` folder in the working directory does
//!   not replace a schema, as it does in Python.
//! - The source tree of the kit is recognised by its shape, since there is no other folder to
//!   compare the target with.
//! - `python` in the report of `doctor` is null: there is no interpreter.
//!
//! Failures:
//! - What ends Python with a traceback is a reported failure (exit code 2): a
//!   `.agentic/config.json` that is not an object, a gate whose command has no words, a state
//!   database that fails halfway. A `package.json` that is not an object has no scripts, and
//!   an audit record that is not JSON is an audit chain that does not verify.
//! - `rmtree` on a link says so; Python answers `[Errno None] None: ...`.
//! - A stale `agentic-*` that is a link is removed itself; Python empties what it leads to.
//! - A parser with malformed `metrics` is only reported by the schema.
//!
//! Limits of the readers:
//! - JSON: half of a surrogate pair is refused, and so are more than 200 levels.
//! - Regular expressions are only checked for their syntax. The names in `\N{...}` are not
//!   looked up, `(?t)` is accepted with any pattern, and at most 200 groups may be nested.
//! - A `NaN` time limit of a gate is refused.
//! - `repr` and `isprintable` follow the Unicode tables of the Rust libraries.
//! - `title` gives the upper case of a letter such as `ǆ`, which has a title case of its own.
//!
//! Files:
//! - Every file is written beside its place and then renamed, so none is ever half written.
//!   Only one that cannot be replaced is written in place, as Python writes all of them.
//! - A program counts as runnable by its mode bits, and not by asking the system.
//! - A file name that is not Unicode is shown with replacement characters.

pub mod adapters;
pub mod bootstrap;
pub mod control;
pub mod doctor;
pub mod error;
pub mod files;
pub mod json;
pub mod migration;
pub mod pattern;
pub mod payload;
pub mod preflight;
pub mod profiles;
pub mod readiness;
pub mod regex_syntax;
pub mod repair;
pub mod report;
pub mod schema;
pub mod skills;
pub mod text;
pub mod validation;

pub use error::{Error, Result};

/// `agentic_discipline.__version__`, as the reports and generated files show it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
