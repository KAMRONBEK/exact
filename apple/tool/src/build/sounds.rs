//! Link the player of an app's declared sounds (LLP 1096 D8).

use super::core_product::Selected;
use exact_plan::Plan;
use std::{fmt::Write, path::PathBuf};

/// The player's sources, which both Apple hosts compile.
pub const SOURCES: [&str; 2] = [
    "apple/sound/SoundPlayer.swift",
    "apple/sound/SoundCommands.swift",
];

impl Selected {
    pub(super) fn link_sounds(
        &self,
        prefix: &str,
        plan: &Plan,
        manifest: &serde_json::Value,
        header: &mut String,
        registry: &mut String,
        sources: &mut Vec<PathBuf>,
    ) {
        return_if!(!self.config.sounds);
        register(prefix, &files(plan), header, registry);
        let session = manifest["audio_session"].as_str();
        writeln!(
            registry,
            "let soundSession = (playback: {}, mixes: {})",
            matches!(session, Some("playback" | "playback-mix")),
            session == Some("playback-mix")
        )
        .unwrap();
        sources.extend(SOURCES.map(|file| crate::root().join(file)));
    }
}

/// The declared files, which the player decodes after the first frame.
pub fn files(plan: &Plan) -> Vec<String> {
    let sounds = plan.sounds.iter();
    sounds.map(|s| plan.str(s.src).to_owned()).collect()
}

pub fn register(prefix: &str, files: &[String], header: &mut String, registry: &mut String) {
    header.push_str(
        "typedef struct { uint64_t id; double at, gain, rate, pan, ramp; const uint8_t *text; size_t text_len; uint32_t kind; } ExactSoundRecord;\n",
    );
    writeln!(
        header,
        "void {prefix}take_sounds(void *, void *, void (*)(void *, const ExactSoundRecord *));"
    )
    .unwrap();
    writeln!(registry, "let takeSounds = {prefix}take_sounds").unwrap();
    writeln!(registry, "let soundFiles: [String] = {files:?}").unwrap();
}

#[cfg(test)]
#[path = "sounds_tests.rs"]
mod tests;
