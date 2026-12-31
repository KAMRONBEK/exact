// Explicit paths let each suite resolve sibling modules and #[path] helpers identically to standalone targets.
#![allow(clippy::duplicate_mod, clippy::module_inception)]

#[path = "final_fixes.rs"]
mod final_fixes;
#[path = "fixes.rs"]
mod fixes;
#[path = "glyph_text.rs"]
mod glyph_text;
#[path = "gpu.rs"]
mod gpu;
#[path = "hud_scale.rs"]
mod hud_scale;
#[path = "inventory.rs"]
mod inventory;
#[path = "lantern_counters.rs"]
mod lantern_counters;
#[path = "lantern_sparks.rs"]
mod lantern_sparks;
#[path = "layers.rs"]
mod layers;
#[path = "metrics.rs"]
mod metrics;
#[path = "particle_admission.rs"]
mod particle_admission;
#[path = "particle_arrival.rs"]
mod particle_arrival;
#[path = "particle_content.rs"]
mod particle_content;
#[path = "particle_history.rs"]
mod particle_history;
#[path = "particle_laws.rs"]
mod particle_laws;
#[path = "particle_notifications.rs"]
mod particle_notifications;
#[path = "particle_order.rs"]
mod particle_order;
#[path = "particle_readback.rs"]
mod particle_readback;
#[path = "particle_report.rs"]
mod particle_report;
#[path = "particle_restore.rs"]
mod particle_restore;
#[path = "particle_timing.rs"]
mod particle_timing;
#[path = "particles.rs"]
mod particles;
#[path = "pixel_art.rs"]
mod pixel_art;
#[path = "pixel_fixes.rs"]
mod pixel_fixes;
#[path = "pose_notifications.rs"]
mod pose_notifications;
#[path = "review.rs"]
mod review;
#[path = "screen_hud.rs"]
mod screen_hud;
#[path = "sprites.rs"]
mod sprites;
#[path = "text.rs"]
mod text;
#[path = "uploads.rs"]
mod uploads;
