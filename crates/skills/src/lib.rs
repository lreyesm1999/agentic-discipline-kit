//! Skill engine of the Agentic Discipline kit, ported from SkillMesh 1.1.0 for ADK3-310.
//!
//! Planning only reads: [`plan_install`] looks at the registry and the project and returns
//! an [`InstallPlan`]. [`apply`](apply::apply) carries it out, and is the only way this
//! crate changes a project; it can be interrupted at any point and undone. Nothing here
//! starts a process or uses the network. A skill is guidance text from a source that may
//! be hostile, so every id and path is checked before it is joined to a root, links are
//! not followed, and nothing in a skill is run.
//!
//! `tests/vectors.rs` compares resolution, order, conflicts, hashes and the audit with
//! recorded answers of the original. Where this crate refuses more than the original did,
//! the comment on the check says why.

mod activation;
pub mod apply;
pub mod audit;
pub mod catalog;
#[cfg(test)]
mod crash_tests;
pub mod disk;
pub mod error;
mod faults;
mod fields;
pub mod hash;
mod journal;
pub mod lock;
pub mod manifest;
pub mod paths;
pub mod plan;
mod write;

pub use audit::{ContextAudit, audit_context};
pub use catalog::{Catalog, Resolution};
pub use error::SkillError;
pub use lock::Lockfile;
pub use manifest::Manifest;
pub use plan::{InstallPlan, InstallRequest, plan_install, plan_uninstall};
