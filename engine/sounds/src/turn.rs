//! Encodes the engine's sound operations for the mixer.
use crate::mixer::{END, LOOP, PLAY, SET};
use exact_core_engine::sounds::Op;
use exact_plan::Plan;

/// What a turn asked for.
#[derive(Default)]
pub struct Turn {
    /// The records that [`crate::mixer`] reads. The clip's index is its row in `plan.sounds`.
    pub records: Vec<u8>,
    /// Why each dropped hit does not sound.
    pub dropped: Vec<&'static str>,
}

/// The clips in the order that the records count them.
pub fn files(plan: &Plan) -> Vec<String> {
    let mut files = Vec::new();
    for row in plan.sounds.iter() {
        files.push(plan.str(row.src).to_owned());
    }
    files
}

impl Turn {
    /// Adds what the engine asked for at `now`. `shift` turns the session's milliseconds into
    /// those of the mixer's clock.
    pub fn add(&mut self, plan: &Plan, now: f64, shift: f64, ops: Vec<Op>) {
        for op in ops {
            let (kind, id, values) = match op {
                Op::Play {
                    id,
                    src,
                    at,
                    gain,
                    rate,
                    pan,
                    looped,
                    ..
                } => {
                    let row = plan.sounds.iter().position(|row| plan.str(row.src) == src);
                    let clip = row.expect("the engine plays declared sounds") as u64;
                    // A hit for now is never late, however long the output takes to open.
                    let at = if at > now {
                        at + shift
                    } else {
                        f64::NEG_INFINITY
                    };
                    let kind = if looped { LOOP } else { PLAY };
                    (kind | clip << 8, id, [at, gain, rate, pan, 0.])
                }
                Op::Set {
                    id,
                    gain,
                    rate,
                    pan,
                    ramp,
                } => {
                    let [gain, rate, pan] =
                        [gain, rate, pan].map(|value| value.unwrap_or(f64::NAN));
                    (SET, id, [0., gain, rate, pan, ramp])
                }
                Op::End { id, at } => (END, id, [at + shift, 0., 0., 0., 0.]),
                Op::Dropped(why) => {
                    self.dropped.push(why);
                    continue;
                }
            };
            for word in [kind, id].into_iter().chain(values.map(f64::to_bits)) {
                self.records.extend(word.to_ne_bytes());
            }
        }
    }
}
