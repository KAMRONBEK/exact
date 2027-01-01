//! Where the animations of a box are on the window's frame clock (LLP 1055.003).
use super::*;
use exact_core_plan::paint::since_start;

/// A drag takes the place of the clock while a box follows it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Timeline {
    Frame,
    Session { at: u32, zero: Clock },
    Drag(Follow),
}

impl Timeline {
    pub(super) fn drag(self) -> Option<Follow> {
        match self {
            Self::Drag(drag) => Some(drag),
            _ => None,
        }
    }
}

/// The drag that an animation follows instead of the clock.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Follow {
    pub timeline: NamedTimeline,
    pub horizontal: bool,
    knee: bool,
    range: [f64; 2],
    /// Where the dragged element stands without the drag.
    pub rest: [f64; 2],
}

impl Follow {
    pub(super) fn binding(self) -> NamedTimeline {
        match self.timeline {
            NamedTimeline::Source(id) if self.knee => NamedTimeline::Knee(id),
            other => other,
        }
    }

    pub(super) fn read(
        scene: &exact_scene::Snapshot,
        companion: &TerminalCompanion,
        node: u32,
        style: &TimelineStyle,
    ) -> Option<Self> {
        let name = Some(style.consumer).filter(|&name| name != 0)?;
        let names = |id| companion.nodes.get(&id)?.motion.as_ref()?.timeline.as_ref();
        let sets = |id| names(id).is_some_and(|t| t.source == name);
        let found = named_drag(
            node,
            |id| scene.parent(id),
            sets,
            |id| names(id).is_some_and(|t| t.scopes(name)),
            companion.nodes.keys().copied().filter(|&id| sets(id)),
        );
        let source = found.ok().and_then(|id| Some((id, scene.item(id)?)));
        let moved = source.and_then(|(id, _)| companion.nodes.get(&id)?.translation);
        Some(Self {
            timeline: match (found, source) {
                (Err(without), _) => without,
                (_, Some((id, item))) => NamedTimeline::Source(numbered(item.node.generation, id)),
                _ => NamedTimeline::Inactive,
            },
            horizontal: found.is_ok_and(|id| names(id).is_some_and(|t| t.horizontal)),
            knee: style.knee,
            range: style.range.map(f64::from),
            rest: moved.unwrap_or_default().map(f64::from),
        })
    }
}

/// Microseconds of `g_get_monotonic_time`, the clock of GTK's frames.
pub type Clock = i64;

/// Where a clock that began at `origin` reads zero. Both are the system's monotonic clock.
pub fn zero(origin: std::time::Instant) -> Clock {
    measure_zero(glib::monotonic_time, || origin.elapsed())
}

fn measure_zero(
    mut frames: impl FnMut() -> Clock,
    mut elapsed: impl FnMut() -> std::time::Duration,
) -> Clock {
    // Keep the closest pair if the worker is preempted between reads.
    let mut best = (Clock::MAX, 0);
    for _ in 0..3 {
        let before = frames();
        let age = Clock::try_from(elapsed().as_micros()).expect("session fits in microseconds");
        let after = frames();
        let span = after - before;
        best = best.min((span, before + span / 2 - age));
        if span <= 100 {
            break;
        }
    }
    best.1
}

#[test]
fn a_preempted_read_does_not_shift_the_session() {
    use std::time::Duration;
    // The worker loses 20 ms between its first two clock reads.
    let mut times = [100_000, 120_000].into_iter();
    let zero = measure_zero(
        || times.next().unwrap_or(120_000),
        || Duration::from_millis(25),
    );
    assert_eq!(zero, 95_000);
}

#[cfg(test)]
impl Player {
    pub fn resting(&self) -> bool {
        self.state.borrow().engine.quiescent()
    }

    pub fn zero(&self) -> Clock {
        let state = self.state.borrow();
        state
            .boxes
            .values()
            .find_map(|m| match m.timeline {
                Timeline::Session { zero, .. } => Some(zero),
                _ => None,
            })
            .unwrap()
    }

    /// Stop the clock at this second of the session, and give the time of a frame then.
    pub fn hold_clock(&self, seconds: f64) -> f64 {
        let now = self.zero() + (seconds * 1e6) as Clock;
        self.state.borrow_mut().now = Some(now);
        now as f64 / 1e6
    }
}

impl State {
    /// With animations off, a list that ends is over at once, and an endless one never starts. A
    /// list that follows a drag still does: the finger moves it, not the clock.
    pub(super) fn animate(&mut self, key: u64, restart: bool) {
        let moved = &self.boxes[&key];
        let mut list = moved.animations.clone();
        let timeline = moved.timeline;
        let bound = timeline.drag().map(|f| (f.binding(), f.range));
        if self.still && bound.is_none() {
            crate::end_at_once(&mut list);
        }
        // `exact check` admits only the lists that the engine reads.
        if let Timeline::Session { at, zero } = timeline {
            // Advance once per revision, without presenting a frame that would start other plays.
            if !self.sampled {
                let now = (self.clock() as f64 / 1e6).max(self.engine.now());
                let _ = self.engine.advance(now);
                self.sampled = true;
            }
            let now = self.engine.sample_time();
            let elapsed = since_start(now * 1e3 - zero as f64 / 1e3, at) / 1e3;
            self.engine.set_animation_timeline(key, None);
            let _ = self.engine.set_animations_at(key, &list, elapsed, restart);
        } else {
            let _ = self.engine.set_animations(key, &list);
            self.engine.set_animation_timeline(key, bound);
        }
    }

    pub(super) fn finish_sample(&mut self) {
        if std::mem::take(&mut self.sampled) {
            // Advancing for a timed box can finish a transition on a box already placed.
            self.draw();
        } else {
            self.engine.frame();
        }
    }

    /// The engine rests between two frames, so its own time can be long past.
    fn clock(&self) -> Clock {
        #[cfg(test)]
        if let Some(now) = self.now {
            return now;
        }
        glib::monotonic_time()
    }
}
