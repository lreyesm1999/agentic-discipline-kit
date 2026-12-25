//! Store tests in one binary, so the shared helpers are all used.
//!
//! - `contract`: `tests/control/test_store_records.py` behaviour, one assertion at a time.
//! - `faults`: interrupted writes, busy and locked databases, tampering, crash recovery.
//! - `cross_runtime`: the same scripts through v2 and Rust, compared byte for byte, and
//!   each runtime reading and extending the other's database. Needs the v2 oracle
//!   (`ADK_ORACLE_PYTHON`, `ADK_ORACLE_SCRIPT`, `ADK_STORE_SHARED_DIR`,
//!   `ADK_ORACLE_PATH_MAP`); an oracle that cannot run fails the test.

mod common;
mod contract;
mod cross_runtime;
mod faults;
