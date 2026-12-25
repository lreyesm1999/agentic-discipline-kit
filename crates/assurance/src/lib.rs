//! Pure domain core of the Agentic Discipline control plane, ported from the v2 Python
//! runtime (`agentic_discipline.control`) for ADK3-210.
//!
//! Nothing here reads files, clocks, processes or the network: every fact v2 measures
//! (fingerprints, artefact bytes, store rows) is an argument. The v2 behaviour is the
//! specification, quirks included; `tests/vectors.rs` replays the shared corpus in
//! `tests/vectors/` and `tests/differential.rs` compares against the Python runtime.

pub mod authority;
pub mod dumps;
pub mod error;
pub mod evidence;
pub mod json;
pub mod ledger;
pub mod mcp;
pub mod paths;
pub mod readiness;
pub mod secrets;
pub mod transitions;

pub use error::ControlError;
