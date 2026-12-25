//! The v2 control-plane services over the v2 database (ADK3-210, third slice).
//!
//! `measure` reads the repository, `knowledge` and `plane` are the services of
//! `knowledge.py` and `plane.py`, and `verification` decides whether proof is still
//! current. Every write goes through `adk_assurance_store::Store`, so v2 keeps reading,
//! auditing and extending the same file. `tests/plane` runs the same scripts here and in
//! v2 and compares every answer and every table.
//!
//! v2 passes the open plane around; here the paths ([`Env`]) and the store are separate
//! arguments, because a transaction holds the store exclusively.

pub mod api;
pub mod assurance;
pub mod compiled_context;
pub mod contract;
pub mod discovery;
pub mod gate;
pub mod intelligence;
pub mod knowledge;
pub mod knowledge_import;
pub mod measure;
pub mod plane;
pub mod questions;
pub mod record;
pub mod symbols;
pub mod verification;
pub mod work;
pub mod workspaces;

pub use adk_assurance_store::{Record, Result, Store, StoreError};
pub use plane::{Env, Plane};
