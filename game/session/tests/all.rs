// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#![allow(clippy::duplicate_mod, clippy::module_inception)]

#[path = "admit.rs"]
mod admit;
#[path = "arrives.rs"]
mod arrives;
#[path = "clock.rs"]
mod clock;
#[path = "devices.rs"]
mod devices;
#[path = "input_order.rs"]
mod input_order;
#[path = "lit.rs"]
mod lit;
#[path = "look_rows.rs"]
mod look_rows;
#[path = "migration.rs"]
mod migration;
#[path = "publications.rs"]
mod publications;
#[path = "rebound.rs"]
mod rebound;
#[path = "rebuild_for.rs"]
mod rebuild_for;
#[path = "reconcile.rs"]
mod reconcile;
#[path = "reload.rs"]
mod reload;
#[path = "resume.rs"]
mod resume;
#[path = "settings.rs"]
mod settings;
#[path = "shake.rs"]
mod shake;
#[path = "tape.rs"]
mod tape;
#[path = "tracks.rs"]
mod tracks;
