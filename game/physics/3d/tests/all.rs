// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#![allow(clippy::duplicate_mod, clippy::module_inception)]

#[path = "authoring.rs"]
mod authoring;
#[path = "benchmark.rs"]
mod benchmark;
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
#[path = "free_and_swept.rs"]
mod free_and_swept;
#[path = "geometry.rs"]
mod geometry;
#[path = "heightfield.rs"]
mod heightfield;
#[path = "interior_edges.rs"]
mod interior_edges;
#[path = "kinematic.rs"]
mod kinematic;
#[path = "mesh_saves.rs"]
mod mesh_saves;
#[path = "mesh_sweeps.rs"]
mod mesh_sweeps;
#[path = "observe.rs"]
mod observe;
#[path = "play.rs"]
mod play;
#[path = "point_hull.rs"]
mod point_hull;
#[path = "prism.rs"]
mod prism;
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
