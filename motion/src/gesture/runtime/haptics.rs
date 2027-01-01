//! The cues of a drag and changes to a swipe while it is held.
use super::{GestureRuntime, RegisteredProgram, SwipeHaptic};
use crate::gesture::dsl::{parse_clauses, GestureClause};
use crate::gesture::program::{
    CrossingDirection, GestureProgram, GestureProgramEvent, HapticCue, HapticThreshold, ReleaseRule,
};
use crate::gesture::types::MAX_HAPTIC_THRESHOLDS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HapticSide {
    Below,
    /// Within the hysteresis since the drag began.
    Neutral,
    /// Within the hysteresis after an upward crossing.
    Rose,
    /// Within the hysteresis after a downward crossing.
    Fell,
    Above,
}

#[derive(Debug, Clone)]
pub(super) struct SchmittTracker {
    sides: [HapticSide; MAX_HAPTIC_THRESHOLDS],
}

impl SchmittTracker {
    pub(super) fn new(thresholds: &[HapticThreshold], start: f64) -> Self {
        let mut sides = [HapticSide::Neutral; MAX_HAPTIC_THRESHOLDS];
        for (side, t) in sides.iter_mut().zip(thresholds) {
            if start < t.value - t.hysteresis {
                *side = HapticSide::Below;
            } else if start > t.value + t.hysteresis {
                *side = HapticSide::Above;
            }
        }
        Self { sides }
    }

    pub(super) fn update(
        &mut self,
        thresholds: &[HapticThreshold],
        prev: f64,
        x: f64,
        node: u64,
        out: &mut Vec<GestureProgramEvent>,
    ) {
        if thresholds.is_empty() {
            return;
        }
        // Registration bounds the threshold count. Sort indices so ties keep declaration order.
        let mut crossed = [0usize; MAX_HAPTIC_THRESHOLDS];
        let mut len = 0;
        for (i, (t, side)) in thresholds.iter().zip(&mut self.sides).enumerate() {
            use CrossingDirection::{Both, Falling, Paired, Rising};
            let h = t.hysteresis;
            let was = *side;
            let below = x < t.value - h;
            let above = x > t.value + h;
            let cue = match was {
                HapticSide::Below if x >= t.value => {
                    *side = if above {
                        HapticSide::Above
                    } else {
                        HapticSide::Rose
                    };
                    matches!(t.direction, Rising | Both | Paired)
                }
                HapticSide::Above if x <= t.value => {
                    *side = if below {
                        HapticSide::Below
                    } else {
                        HapticSide::Fell
                    };
                    matches!(t.direction, Falling | Both | Paired)
                }
                HapticSide::Neutral | HapticSide::Rose | HapticSide::Fell if below => {
                    *side = HapticSide::Below;
                    was == HapticSide::Rose && t.direction == Paired
                }
                HapticSide::Neutral | HapticSide::Rose | HapticSide::Fell if above => {
                    *side = HapticSide::Above;
                    was == HapticSide::Fell && t.direction == Paired
                }
                _ => false,
            };
            if cue {
                crossed[len] = i;
                len += 1;
            }
        }
        if len != 0 {
            let crossed = &mut crossed[..len];
            let distance = |i: usize| (thresholds[i].value - prev).abs();
            crossed.sort_by(|&a, &b| distance(a).total_cmp(&distance(b)));
            // The lifecycle and presentation events follow the haptics.
            out.reserve(len + 2);
            for &i in crossed.iter() {
                out.push(GestureProgramEvent::Haptic(HapticCue {
                    node,
                    kind: thresholds[i].kind,
                }));
            }
        }
    }
}

impl GestureRuntime {
    /// Update swipes without releasing a contact. Return false before changing anything if
    /// the recognizers or followed axes must change, or the swipe excludes the held direction.
    pub fn retune(&mut self, node: u64, from: &str, to: &str) -> bool {
        self.retune_with_default(node, from, to, SwipeHaptic::Outward)
    }

    /// Use the same default for omitted cues as at registration.
    pub fn retune_with_default(
        &mut self,
        node: u64,
        from: &str,
        to: &str,
        default: SwipeHaptic,
    ) -> bool {
        self.retune_at_width(node, from, to, default, None)
    }

    /// A host that kept the width locally can send it with the change instead of at touch-down.
    pub fn retune_at_width(
        &mut self,
        node: u64,
        from: &str,
        to: &str,
        default: SwipeHaptic,
        contact_width: Option<f64>,
    ) -> bool {
        let (Ok(from), Ok(to)) = (parse_clauses(from, default), parse_clauses(to, default)) else {
            return false;
        };
        if from.relations != to.relations || from.clauses.len() != to.clauses.len() {
            return false;
        }
        // The programs of one declaration are registered in clause order. Check the
        // whole declaration before changing the first swipe.
        let mut registered = super::programs_on(&self.by_gesture, node).filter_map(|&pid| {
            match &self.programs[&pid] {
                RegisteredProgram::Single {
                    program,
                    active,
                    width,
                    ..
                } if program.is_swipe() => Some((pid, active, *width)),
                _ => None,
            }
        });
        let mut updates = Vec::new();
        for (old, new) in from.clauses.into_iter().zip(to.clauses) {
            use GestureClause::Program;
            use GestureProgram::Single;
            let (old, mut next) = match (old, new) {
                (Program(Single(a)), Program(Single(b))) if a.is_swipe() && b.is_swipe() => (a, b),
                (a, b) if a == b => continue,
                _ => return false,
            };
            let Some((pid, active, width)) = registered.next() else {
                return false;
            };
            if old.scroll != next.scroll || old.follow_y != next.follow_y {
                return false;
            }
            if let Some(hold) = active {
                // A one-way swipe can already be stretched the other way.
                let allows = |rule: &ReleaseRule| {
                    matches!(rule, ReleaseRule::CommitThreshold { direction, .. }
                        if direction.commits(hold.last_presented_scalar, 0.))
                };
                if allows(&old.release) && !allows(&next.release) {
                    return false;
                }
            }
            next.node = node;
            next.measure(contact_width.unwrap_or(width));
            updates.push((pid, next));
        }
        for (pid, next) in updates {
            let Some(RegisteredProgram::Single {
                gesture_id,
                program,
                active,
                ..
            }) = self.programs.get_mut(&pid)
            else {
                unreachable!()
            };
            if let Some(hold) = active {
                let x = hold.last_presented_scalar;
                if next.bounds != program.bounds {
                    let caught = self
                        .swiped
                        .get(&node)
                        .map_or(0., |[_, origin]| hold.caught_value.x - origin);
                    hold.began_input[0] = self.arena.pan_translation(*gesture_id)[0];
                    hold.caught_scalar = x;
                    (hold.origin_scalar, hold.dyn_clamp_min, hold.dyn_clamp_max) =
                        next.hold_origin(x, caught);
                }
                if next.haptics != program.haptics {
                    hold.haptics = SchmittTracker::new(&next.haptics, x);
                }
            }
            *program = next;
        }
        true
    }
}
