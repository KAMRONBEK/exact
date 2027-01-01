//! What an app asks of its player, from the turn that asks until the window's worker sends it on
//! (LLP 1096 D12).
use exact_core_engine::sounds::{Op, Voices};
use exact_plan::Plan;
pub(crate) use exact_sounds::Turn;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc,
};

/// The voices of a session, which outlive its scenes.
#[derive(Default)]
pub(crate) struct Sounds {
    voices: Voices,
    turn: Turn,
    /// How many outputs the player has lost. Each took every voice with it.
    pub lost: Arc<AtomicU32>,
    /// The lost outputs that `voices` knows of.
    pub known: u32,
}

impl Sounds {
    /// The voices at `now`, for the engine to change.
    pub fn voices(&mut self, now: f64) -> &mut Voices {
        let lost = self.lost.load(Ordering::Acquire);
        if self.known != lost {
            self.known = lost;
            self.voices.end(now);
            self.turn.records.clear();
        }
        &mut self.voices
    }

    /// Keeps what the engine asked for at `now`. The player reads the session's clock.
    pub fn add(&mut self, plan: &Plan, now: f64, ops: Vec<Op>) {
        self.turn.add(plan, now, 0., ops);
    }

    /// What the turns since the last call asked for.
    pub fn take(&mut self) -> Option<Turn> {
        let turn = std::mem::take(&mut self.turn);
        (!turn.records.is_empty() || !turn.dropped.is_empty()).then_some(turn)
    }
}
