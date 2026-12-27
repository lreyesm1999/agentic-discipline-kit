//! The services against v2, in one binary.
//!
//! `differential` runs scripts of service calls here and through the v2 oracle on the same
//! adopted project (`ADK_ORACLE_PYTHON`, `ADK_ORACLE_ROOT`); an oracle that cannot run
//! fails the test. `ADK_PLANE_SEED` (default 210) and `ADK_PLANE_CASES` (default 12) size
//! the random part.

mod command_line;
mod commands;
mod common;
mod compiled_context;
mod console;
mod details;
mod differential;
mod discovery;
mod engine;
mod faults;
mod host;
mod knowledge_import;
mod leases;
mod legacy;
mod odd;
mod operations;
mod points;
mod questions;
mod random;
mod start;
