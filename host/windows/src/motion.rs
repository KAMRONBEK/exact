//! The transitions of a page, sampled for each frame that its window shows (LLP 1271.005 D5).
use crate::{reads::Host, Sources};
use display::{
    host::motion::{Motion, Stated, TargetPoses},
    paint::{Effect, Painted},
};
use exact_core_plan::{literal_value, presentation::transition_text, BindingKey};
use exact_scene::motion::hover_flag;
use exact_schema::StyleId;
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

/// How many earlier places of the targets a queued press can still reach.
const EARLIER: usize = 16;

pub(crate) struct Player {
    pub(crate) motion: Motion,
    /// Milliseconds since the window opened.
    clock: Box<dyn Fn() -> f64>,
    /// The time of the last sample.
    at: f64,
    /// When something can look different. Nothing at rest.
    change: Option<f64>,
    /// An action that ran at the end of a motion started one that is over already. Its answer goes
    /// with the next sample, so that a chain of them leaves time for input.
    answered: bool,
    /// Frames without their pixels whose targets only motion has moved since, oldest first. Each
    /// has the number of the last frame with its targets in these places.
    earlier: VecDeque<(u64, Painted, Option<Box<TargetPoses>>)>,
    reads_target: bool,
    /// The first frame whose targets are still known.
    pub known_since: u64,
    /// The frame that the person saw when they sent the message that the window reads now.
    pub seen: u64,
    /// How long the display shows a frame, in milliseconds.
    frame: f64,
    still: bool,
    /// The states of elements make something else of a box than when the page was last read.
    turned: bool,
}

/// The `opacity` and `scale` in `:active` of the pressed control and the boxes around it. The check
/// refuses the other styles there.
pub(crate) fn pressed<C: Sources>(host: &Host<C>) -> HashMap<u32, Stated> {
    let stated = host.active().filter_map(|node| {
        let press = host.companion().held(node)?.press;
        let has = |flag| press.flags & flag != 0;
        let stated = Stated {
            opacity: has(hover_flag::HAS_OPACITY).then_some(press.opacity),
            background: None,
            scale: has(hover_flag::HAS_SCALE).then_some([press.scale_x, press.scale_y]),
        };
        (stated != Stated::default()).then_some((node, stated))
    });
    stated.collect()
}

impl Player {
    /// Nothing for a page in which nothing plays. Its boxes rest where [`Host::pose`] says.
    pub fn of(plan: &exact_plan::Plan) -> Result<Option<Box<Self>>, String> {
        let plays = |b: exact_plan::BindingsRow| {
            if b.is_style(StyleId::Visibility) {
                return true;
            }
            let listed = b.is_style(StyleId::Transition)
                || b.is_style(StyleId::Animation)
                || b.is_style(StyleId::ExitAnimation);
            let fixed = || literal_value(plan, &b);
            listed && fixed().is_none_or(|v| transition_text(&v) != Some("none"))
        };
        // A page rests where its own styles put it, and not where a state does.
        let states = plan.looks.iter().flat_map(|look| look.bindings.iter());
        let mut states = states.map(|id| plan.binding(id));
        let scales = states.any(|b| b.is_style(StyleId::Scale))
            || (plan.bindings.iter())
                .any(|b| b.style_id().is_some_and(display::host::motion::pressed));
        let plays = scales || plan.bindings.iter().any(plays);
        if !plays && !exact_core_plan::uses_motion_results(plan) {
            return Ok(None);
        }
        let start = Instant::now();
        let player = |motion| Self {
            motion,
            clock: Box::new(move || start.elapsed().as_secs_f64() * 1000.),
            at: 0.,
            change: None,
            answered: false,
            earlier: VecDeque::new(),
            reads_target: ["MouseEvent", "PointerEvent"]
                .iter()
                .any(|name| plan.optional_fields(name).any(|field| field == "target")),
            known_since: 0,
            seen: 0,
            frame: 1000. / 60.,
            still: false,
            turned: false,
        };
        Ok(Motion::of(plan, |_| Ok(()))?.map(|motion| Box::new(player(motion))))
    }

    /// Whether nothing plays, nor will without something new.
    #[cfg(feature = "uniform")]
    pub fn rests(&self) -> bool {
        self.change.is_none()
    }

    pub fn effect(&self, node: u32) -> Effect {
        self.motion.effect(node)
    }

    pub fn target_poses(&self) -> Option<Box<TargetPoses>> {
        self.reads_target
            .then(|| Box::new(self.motion.target_poses()))
    }

    /// A press can name a moving child even when its button never moved.
    pub fn swap_seen<C: Sources>(&mut self, host: &mut Host<C>) {
        let seen = self.seen;
        if let Some((_, painted, poses)) = self.earlier.iter_mut().find(|(last, ..)| *last >= seen)
        {
            host.swap_presented(painted);
            if let Some(poses) = poses {
                host.swap_target_poses(poses);
            }
        }
    }

    /// Keep the targets of `frame`, which motion has moved.
    pub fn keep(&mut self, frame: u64, painted: Painted, poses: Option<Box<TargetPoses>>) {
        if self.earlier.len() == EARLIER {
            if let Some((last, ..)) = self.earlier.pop_front() {
                self.known_since = last + 1;
            }
        }
        self.earlier.push_back((frame, painted, poses));
    }

    /// The page itself moved its targets, so no earlier press counts.
    pub fn forget(&mut self) {
        self.earlier.clear();
    }

    /// What the states of elements make of each box from now on. A transition can go there.
    pub fn turn(&mut self, stated: HashMap<u32, Stated>) {
        if self.motion.stated != stated {
            self.motion.stated = stated;
            self.turned = true;
        }
    }

    fn still(&mut self, still: bool) {
        if std::mem::replace(&mut self.still, still) != still {
            self.motion.still(still);
            // The next turn shows it, and does not wait for the time of a frame.
            self.at -= self.frame;
            self.change = Some(self.at);
        }
    }

    /// The time of the next sample, at least one frame of the display after the last.
    fn next(&self) -> Option<f64> {
        let change = if self.answered {
            Some(self.at)
        } else {
            self.change
        };
        change.map(|at| at.max(self.at + self.frame))
    }

    /// Read what the page has become, or with `timed` where its motion is by now. Whether the
    /// frame then differs. A layout pixel is `density` pixels of the window.
    pub fn follow<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        density: (f32, f32),
        timed: bool,
    ) -> Result<bool, String> {
        let now = (self.clock)().max(self.at);
        let due = timed && self.next().is_some_and(|at| at <= now);
        let turned = std::mem::take(&mut self.turned);
        if !due && !turned && !host.stale() {
            return Ok(false);
        }
        self.at = now;
        self.motion.advance(now)?;
        let moved = self.motion.follow(host, density)?;
        self.motion.apply_visibility(host);
        self.change = self.motion.next_change();
        Ok(moved)
    }

    /// Run the actions that wait for a motion that the shown frame has ended, once in each turn.
    /// Whether some ran.
    pub fn finish<C: Sources>(
        &mut self,
        host: &mut Host<C>,
        finished: bool,
    ) -> Result<bool, String> {
        if finished {
            self.answered = self.motion.over(host);
            return Ok(false);
        }
        self.answered = false;
        self.motion.finish(host)
    }
}

impl<C: Sources> crate::Display<C> {
    /// Take the time of the page's motion from `clock`, in milliseconds that never go back. An
    /// animation with a start needs the clock of `performanceNow()`.
    pub fn motion_clock(&mut self, clock: impl Fn() -> f64 + 'static) {
        if let Some(player) = &mut self.view.motion {
            player.clock = Box::new(clock);
        }
    }

    /// Follow the person's wish for less motion. A `hidden` window plays none either, so that
    /// an action that waits for the end of a motion runs.
    pub fn reduce_motion(&mut self, reduced: bool, hidden: bool) -> Result<(), String> {
        if let Some(player) = &mut self.view.motion {
            player.still(reduced || hidden);
        }
        self.host.follow_motion(reduced)
    }

    /// How long until the page needs another frame, on a display that shows each one for `frame`
    /// milliseconds. Nothing at rest.
    pub fn motion_due(&mut self, frame: impl FnOnce() -> f64) -> Option<Duration> {
        let player = self.view.motion.as_mut()?;
        player.next()?;
        player.frame = frame();
        let wait = (player.next()? - (player.clock)()).max(0.);
        Some(Duration::from_secs_f64(wait / 1000.))
    }
}
