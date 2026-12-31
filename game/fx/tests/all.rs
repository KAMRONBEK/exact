// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#![allow(clippy::duplicate_mod, clippy::module_inception)]

#[path = "constant_content.rs"]
mod constant_content;
#[path = "frames.rs"]
mod frames;
#[path = "history.rs"]
mod history;
#[path = "laws.rs"]
mod laws;
#[path = "local.rs"]
mod local;
#[path = "minified.rs"]
mod minified;
#[path = "packing.rs"]
mod packing;
#[path = "particles.rs"]
mod particles;
#[path = "phase_restore.rs"]
mod phase_restore;
#[path = "regressions.rs"]
mod regressions;
#[path = "restore.rs"]
mod restore;
#[path = "retention.rs"]
mod retention;
#[path = "ring_model.rs"]
mod ring_model;
#[path = "seeds.rs"]
mod seeds;
#[path = "shader_source.rs"]
mod shader_source;
#[path = "table.rs"]
mod table;
