// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#![allow(clippy::duplicate_mod, clippy::module_inception)]

#[path = "authoring.rs"]
mod authoring;
#[path = "benchmark.rs"]
mod benchmark;
#[path = "compounds.rs"]
mod compounds;
#[path = "constraints.rs"]
mod constraints;
#[path = "continuation.rs"]
mod continuation;
#[path = "cost_laws.rs"]
mod cost_laws;
#[path = "durable_save.rs"]
mod durable_save;
#[path = "earlier_rows.rs"]
mod earlier_rows;
#[path = "kinematic.rs"]
mod kinematic;
#[path = "play.rs"]
mod play;
#[path = "queries.rs"]
mod queries;
#[path = "save_layout.rs"]
mod save_layout;
#[path = "stacks.rs"]
mod stacks;
#[path = "sweep.rs"]
mod sweep;
#[path = "swept_rest.rs"]
mod swept_rest;
#[path = "topology.rs"]
mod topology;
