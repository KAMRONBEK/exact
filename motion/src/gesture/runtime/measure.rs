//! Swipe distances from the mouse and the layout width of the element.
use super::{GestureRuntime, RegisteredProgram};
use crate::gesture::program::{GestureProgram, ReleaseRule, SingleProgram, TransferBounds};

impl GestureRuntime {
    // The arena waits for slop before choosing a swipe. Its knee measures
    // the full distance from mouse-down, even for a single drag event.
    #[cfg(exact_mac_swipes)]
    pub(super) fn begin_mouse_swipe(
        &mut self,
        mut event: super::GestureEvent,
        engine: &mut super::Engine,
        out: &mut Vec<super::GestureProgramEvent>,
    ) -> Result<(), super::GestureError> {
        use super::GestureEventKind;
        if event.kind != GestureEventKind::Began {
            return Ok(());
        }
        let Some(RegisteredProgram::Single {
            program,
            active: Some(hold),
            ..
        }) = self
            .by_gesture
            .get(&(event.node, event.gesture_id))
            .and_then(|pid| self.programs.get_mut(pid))
        else {
            return Ok(());
        };
        if program.is_swipe() {
            let [dx, dy] = self.arena.initial_swipe_travel(event.gesture_id);
            hold.began_input[0] -= dx;
            hold.began_input[1] -= dy;
            event.kind = GestureEventKind::Changed;
            self.apply_arena_event(event, engine, out)?;
        }
        Ok(())
    }

    /// Whether the horizontal swipe also moves the element vertically.
    pub fn swipe_follows_y(&self, node: u64) -> bool {
        super::programs_on(&self.by_gesture, node).any(|pid| {
            matches!(&self.programs[pid], RegisteredProgram::Single { program, .. } if program.follow_y)
        })
    }

    /// Return a released swipe to its authored place whatever its `commit` offset, for a host
    /// that leaves no element open.
    pub fn return_swipes(&mut self, node: u64) {
        for pid in super::programs_on(&self.by_gesture, node) {
            if let Some(RegisteredProgram::Single { program, .. }) = self.programs.get_mut(pid) {
                if let ReleaseRule::CommitThreshold {
                    committed_target, ..
                } = &mut program.release
                {
                    *committed_target = None;
                }
            }
        }
    }

    /// Signed distance from the authored rest, in percent of the release threshold.
    pub fn swipe_percent(&self, engine: &super::Engine, node: u64, x: f64) -> Option<f64> {
        for pid in super::programs_on(&self.by_gesture, node) {
            if let Some(RegisteredProgram::Single {
                program:
                    SingleProgram {
                        release: ReleaseRule::CommitThreshold { threshold, .. },
                        ..
                    },
                origin,
                ..
            }) = self.programs.get(pid)
            {
                // A spring still travels from the drag's origin. Once it settles,
                // only a swipe that left the card open has a displacement.
                let distance = if engine.has_hold_or_return(node, super::Property::Translate) {
                    x - origin
                } else {
                    self.swiped
                        .get(&node)
                        .map_or(0., |[left, rest]| left - rest)
                };
                return Some(distance * 100. / threshold);
            }
        }
        None
    }

    /// Give the centre of `node` without its translation, in the space of the contacts, before a
    /// contact begins on it. A photo that is being moved keeps the one it began with.
    pub fn center(&mut self, node: u64, at: [f64; 2]) {
        for pid in super::programs_on(&self.by_gesture, node) {
            if let Some(RegisteredProgram::TransformPair {
                program,
                offset,
                active: None,
                ..
            }) = self.programs.get_mut(pid)
            {
                program.center = [offset[0] + at[0], offset[1] + at[1]];
            }
        }
    }

    /// Give the layout width of `node`, before a contact begins on it. A knee in percent keeps
    /// the distance of that width while a contact belongs to its recognizer.
    pub fn measure(&mut self, node: u64, width: f64) {
        for pid in super::programs_on(&self.by_gesture, node) {
            if let Some(RegisteredProgram::Single {
                gesture_id,
                program,
                width: measured,
                ..
            }) = self.programs.get_mut(pid)
            {
                if !self.arena.holds_contact(*gesture_id) {
                    *measured = width;
                    program.measure(width);
                }
            }
        }
    }
}

impl SingleProgram {
    /// Take the knee of a swipe from the layout width that the element has now.
    pub(super) fn measure(&mut self, width: f64) {
        let (
            Some(percent),
            ReleaseRule::CommitThreshold {
                direction,
                committed_target,
                ..
            },
            TransferBounds::RubberBand { resistance, .. },
        ) = (self.knee_percent, &self.release, self.bounds)
        else {
            return;
        };
        if !(width.is_finite() && width > 0.0) {
            return;
        }
        let swipe = GestureProgram::swipe(
            self.node,
            *direction,
            percent * width / 100.0,
            resistance,
            *committed_target,
        );
        if let GestureProgram::Single(swipe) = swipe {
            self.bounds = swipe.bounds;
            self.release = swipe.release;
            for (cue, at) in self.haptics.iter_mut().zip(swipe.haptics) {
                (cue.value, cue.hysteresis) = (at.value, at.hysteresis);
            }
        }
    }
}
