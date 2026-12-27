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
//!
//! What belongs to other crates (the quality configuration, the risk of a change, the
//! preflight, the installation) is asked through [`host::Host`]. [`commands`] is the logic
//! of every subcommand of `cli.py` without its argument parser.
//!
//! Deliberate differences from v2:
//!
//! - Without a host, the operations that need one answer `HOST_REQUIRED`.
//! - The message of an `OPERATION_FAILED` refusal (a missing file, JSON that does not parse)
//!   is this runtime's, not the text of Python's exception.
//! - A 1.x graph that stops v2 with a traceback (a document that is not an object, a list as
//!   the type of a node or the relation of an edge) is refused as `INVALID_LEGACY_GRAPH`.
//! - A session file is private before the token is written into it; v2 writes it and then
//!   restricts it.
//! - The console answers each connection on its own thread with a time limit, sends no
//!   `Server` or `Date` header, and explains an error in plain text instead of HTML.
//! - Work in progress keeps its claim: `work_checkpoint`, `work_widen`, `work_verify` and
//!   `work_finish` extend a lease that is about to run out, and take back one that did if
//!   nobody else has the task. `work_start` offers again what ran out, and does not say that
//!   it claimed what it did not. In v2 any work of more than five minutes could not finish.
//! - The numbered points of a document that the request names are shown one by one before the
//!   task is complete (`points`), the risk of a change is also read in its lines
//!   (`assurance::content`), and a refused completion says in words what it needs
//!   (`assurance::needs`).
//! - `NaN` and `Infinity` are not accepted in JSON input, and an integer beyond 64 bits is
//!   read as a float.

pub mod adopt;
pub mod api;
pub mod assurance;
pub mod baseline;
pub mod commands;
pub mod compiled_context;
pub mod console;
pub mod contract;
pub mod discovery;
pub mod doctor;
pub mod gate;
pub mod host;
pub mod intelligence;
pub mod knowledge;
pub mod knowledge_import;
pub mod legacy;
pub mod measure;
pub mod plane;
pub mod points;
pub mod questions;
pub mod record;
pub mod requirement_graph;
pub mod schema;
pub mod server;
pub mod session_file;
pub mod start;
pub mod symbols;
pub mod verification;
pub mod work;
pub mod workspaces;

pub use adk_assurance_store::{Record, Result, Store, StoreError};
pub use plane::{Env, Plane};
