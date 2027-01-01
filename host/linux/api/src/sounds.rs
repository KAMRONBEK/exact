//! The declared sounds that a GTK window plays from the app's own files (LLP 1096 D12).
use super::{videos, App, Plan};

/// Ends the protocol of a presenter that links the player.
pub const PART: &str = "+sounds";
pub const REPAIR: &str =
    "This presenter was built without the sound player. Install it again with the `sounds` Cargo feature.";
pub const UPDATES: &str = "A Linux app with signed updates plays no declared sounds, because an update carries no files. Remove the `sound` lines and their commands from the Linux entry, or omit host.linux.updates from app.json.";

const WINDOW: &str = "This Linux window plays no declared sounds. An app plays none with a drawing of its own Rust or a game. Leave the `sound` lines and their commands out of the Linux entry.";

pub fn used(plan: &Plan) -> bool {
    exact_core_plan::sounds_required(plan)
}

/// The files that the build puts beside the app. The compiler has read each.
pub fn files(plan: &Plan) -> impl Iterator<Item = &str> {
    plan.sounds.iter().map(|row| plan.str(row.src))
}

pub(super) fn admit(app: &App, plan: &Plan) -> Result<(), String> {
    match used(plan) {
        true if !videos::window(app) => Err(WINDOW.into()),
        true if cfg!(not(feature = "sounds")) => Err(REPAIR.into()),
        _ => Ok(()),
    }
}
