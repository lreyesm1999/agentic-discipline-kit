//! Skill engine of the Agentic Discipline kit, ported from SkillMesh 1.1.0 for ADK3-310.
//!
//! Nothing here writes to disk, starts a process or uses the network. [`plan_install`]
//! reads the registry and the project and returns an [`InstallPlan`]; executing that plan
//! is a separate step. A skill is guidance text from a source that may be hostile, so
//! every id and path is checked before it is joined to a root, and links are not followed.
//!
//! `tests/vectors.rs` compares resolution, order, conflicts, hashes and the audit with
//! recorded answers of the original. Where this crate refuses more than the original did,
//! the comment on the check says why.

pub mod audit;
pub mod catalog;
pub mod disk;
pub mod error;
mod fields;
pub mod hash;
pub mod lock;
pub mod manifest;
pub mod paths;
pub mod plan;

pub use audit::{ContextAudit, audit_context};
pub use catalog::{Catalog, Resolution};
pub use error::SkillError;
pub use lock::Lockfile;
pub use manifest::Manifest;
pub use plan::{InstallPlan, InstallRequest, plan_install};
