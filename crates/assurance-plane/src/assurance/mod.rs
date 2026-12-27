//! `control/assurance`: the claims a change must keep true, who can prove them, and
//! whether the evidence at hand does. Everything reported is recomputed from evidence; a
//! stored obligation only carries what an owner decided about it.

pub mod compiler;
pub mod content;
pub mod decision;
pub mod impact;
pub mod migration;
pub mod model;
pub mod needs;
pub mod planner;
pub mod registry;
pub mod resolver;
pub mod service;
