//! Shader bake and verification entry point for the preview world.
#![forbid(unsafe_code)]

#[cfg(any(target_os = "macos", target_os = "linux"))]
use exact_game_animated_preview as preview;

include!("../../examples/bake_shaders/shared.rs");
