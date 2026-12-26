//! Differential tests: the Rust port against the Python modules, through
//! `scripts/project_oracle.py`.
//!
//!   ADK_ORACLE_PYTHON  a Python 3.12 with `jsonschema` (default `python3`)
//!   ADK_ORACLE_ROOT    folder of v2, from `xtask oracle` (default `.oracle`)
//!   ADK_DIFF_SEED      seed of the generated inputs (default 210)
//!   ADK_DIFF_CASES     generated inputs of each kind (default 150)
//!   ADK_DIFF_PROJECTS  generated projects (default 12)
//! A missing interpreter fails the tests: an unavailable oracle is not a pass.

mod common;
mod functions;
mod projects;
