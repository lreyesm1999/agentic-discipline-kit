//! Pure knowledge core of Agentic Discipline (ADK3-310), ported from the Python package
//! `agentic_intelligence` of Agentic Intelligence Kit.
//!
//! Nothing here reads files, clocks, databases or the network: nodes and edges are
//! arguments. `tests/vectors.rs` replays cases recorded from the Python source, and
//! `tests/vectors/deviations.json` lists every deliberate difference with its reason.
//!
//! Knowledge can add context, obligations and conflicts. It never grants authority:
//! see [`model::KnowledgeNode::standing`].

pub mod constraints;
pub mod contradictions;
pub mod firewall;
pub mod model;
pub mod scoring;
pub mod window;

pub use adk_assurance::ControlError;
