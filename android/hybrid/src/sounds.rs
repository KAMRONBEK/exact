//! Hands the engine's sound operations to `libexact_sound.so` (LLP 1096 D9).

use exact_core_engine::sounds::Voices;
use exact_core_engine::CoreEngine;
pub use exact_sounds::{files, Turn};

/// The voices of a session, which outlive its scenes and its reloads.
#[derive(Default)]
pub struct Sounds(Voices);

impl Sounds {
    /// Empties the engine's queue. `shift` turns the session's milliseconds, which count
    /// from the launch, into those of `CLOCK_MONOTONIC`. Without it the app is in the
    /// background, and its voices end. `ended` says that Android ended them since the last take.
    pub fn take<const D: bool, const E: bool, const R: bool, const S: u32>(
        &mut self,
        engine: &mut CoreEngine<D, E, R, S>,
        shift: Option<f64>,
        ended: bool,
    ) -> Turn {
        let now = engine.now_ms();
        if ended {
            self.0.end(now);
        }
        let ops = engine.take_sounds(&mut self.0);
        let Some(shift) = shift else {
            self.0.end(now);
            return Turn::default();
        };
        let mut turn = Turn::default();
        turn.add(engine.plan(), now, shift, ops);
        turn
    }
}

impl crate::Session {
    /// Takes what the last turns asked for. `monotonic` is the time of `CLOCK_MONOTONIC` in
    /// milliseconds, or `None` in the background.
    pub fn take_sounds(&mut self, monotonic: Option<f64>, ended: bool) -> Turn {
        let shift = monotonic.map(|now| now - self.deadline.clock.now_ms());
        self.sounds.take(&mut self.engine, shift, ended)
    }
}
