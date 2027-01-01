//! Plays the voices that the engine schedules (LLP 1096 D9). `exact.android.SoundOutput` loads
//! this library, and only an app that plays a sound has it.
pub mod speaker;
pub use exact_sounds::{mixer, wav};

#[cfg(any(test, target_os = "android"))]
mod output;
#[cfg(any(test, target_os = "android"))]
#[path = "../../../game/android/surface-ffi/src/stream.rs"]
#[allow(dead_code)] // A game also pauses its stream and reads its rate.
mod stream;
