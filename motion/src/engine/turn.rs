//! An element that comes back while its exit plays goes on from what it shows (LLP 1063 D4).

use super::{AnimationPlay, Engine};
use crate::animation::{Animation, Animations, Direction, FillMode, Keyframe, Keyframes};
use crate::easing::{Easing, StepPosition};
use crate::property::{Property, Value};
use exact_svg_parse::TransformList;

/// What a play has to do with an exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Turn {
    /// Nothing. The play is as its row has it.
    No,
    /// An entrance that starts at what the interrupted exit showed.
    Entrance,
    /// Beside the row: a value on its way back.
    Track,
    /// Beside the row: a value that waits for the entrance to start.
    Wait,
    /// An exit of the element that leaves.
    Exit,
}

impl Turn {
    fn beside(self) -> bool {
        matches!(self, Turn::Track | Turn::Wait)
    }
}

/// A property that keyframes set. `None` is the `transform` list.
pub(super) type Set = Option<Property>;

/// What the leaving element shows of one property.
enum Shown {
    Value(Property, Value),
    List(TransformList),
}

impl Shown {
    fn set(&self) -> Set {
        match self {
            Shown::Value(property, _) => Some(*property),
            Shown::List(_) => None,
        }
    }

    fn put(&self, frame: &mut Keyframe) {
        match self {
            Shown::Value(property, value) => {
                clear(frame, Some(*property));
                frame.values.push((*property, *value));
            }
            Shown::List(list) => frame.transform = Some(list.clone()),
        }
    }
}

fn sets(frame: &Keyframe, set: Set) -> bool {
    match set {
        Some(property) => frame.values.iter().any(|(p, _)| *p == property),
        None => frame.transform.is_some(),
    }
}

fn clear(frame: &mut Keyframe, set: Set) {
    match set {
        Some(property) => {
            frame.values.retain(|(p, _)| *p != property);
            frame.dark.retain(|(p, _)| *p != property);
        }
        None => frame.transform = None,
    }
}

fn first(easing: Option<Easing>) -> Keyframe {
    Keyframe {
        offset: 0.,
        easing,
        values: Vec::new(),
        dark: Vec::new(),
        transform: None,
    }
}

fn animates(animation: &Animation, set: Set) -> bool {
    animation.keyframes.0.iter().any(|frame| sets(frame, set))
}

/// The keyframe that gives a property its value at 0%.
fn opening(animation: &Animation, set: Set) -> Option<&Keyframe> {
    let frames = animation.keyframes.0.iter();
    frames
        .take_while(|f| f.offset == 0.)
        .filter(|f| sets(f, set))
        .last()
}

/// Start these keyframes at what the exit showed, with the easing they had.
fn start_at(animation: &mut Animation, shown: &Shown) {
    let set = shown.set();
    let easing = opening(animation, set).and_then(|f| f.easing.clone());
    let mut frames = animation.keyframes.0.to_vec();
    let start = frames.iter_mut().take_while(|f| f.offset == 0.);
    start.for_each(|frame| clear(frame, set));
    match frames.first_mut() {
        Some(frame) if frame.offset == 0. && frame.easing == easing => shown.put(frame),
        _ => {
            let mut frame = first(easing);
            shown.put(&mut frame);
            frames.insert(0, frame);
        }
    }
    animation.keyframes = Keyframes(frames.into());
}

/// A track from what the exit showed to the element's own value.
fn track(shown: &Shown, duration: f64, easing: Easing) -> Animation {
    let mut frame = first(None);
    shown.put(&mut frame);
    Animation {
        duration,
        easing,
        keyframes: Keyframes([frame].into()),
        ..Default::default()
    }
}

/// The value of the last play that applies to `set`. `sample` reads a play at a local time.
///
/// An exit starts from what the entrance or the return that it interrupts showed. An endless
/// animation gives it no start, and any other play starts from `own`. A value on its way back is
/// below the row, so an animation that the row starts later covers it.
pub(super) fn topmost<V>(
    plays: &[AnimationPlay],
    set: Set,
    now: f64,
    own: &V,
    sample: impl Fn(&AnimationPlay, f64, &V) -> Option<V>,
) -> Option<V> {
    let exits = |p: &AnimationPlay| p.turn == Turn::Exit && animates(&p.animation, set);
    let leaves = plays.iter().any(exits);
    let last = |layer: fn(Turn) -> bool, own: &V| {
        let mut plays = plays.iter().rev().filter(|p| layer(p.turn));
        plays.find_map(|p| {
            let left = p.left.filter(|_| leaves);
            let value = sample(p, left.unwrap_or_else(|| p.local(now)), own)?;
            Some((value, left.is_some()))
        })
    };
    let below = last(|turn| matches!(turn, Turn::No | Turn::Entrance), own)
        .or_else(|| last(Turn::beside, own));
    if !leaves {
        return below.map(|(value, _)| value);
    }
    let from = match &below {
        Some((value, true)) => value,
        _ => own,
    };
    let exit = last(|turn| turn == Turn::Exit, from);
    exit.or(below).map(|(value, _)| value)
}

impl AnimationPlay {
    fn beside(
        turn: Turn,
        animation: Animation,
        now: f64,
        pending: Option<f64>,
        dark: bool,
    ) -> Self {
        Self {
            animation,
            start: now,
            hold: None,
            dark,
            pending,
            clock_wait: false,
            at_end: false,
            turn,
            left: None,
        }
    }

    /// The time before it first shows, counted from now.
    fn wait(&self) -> f64 {
        match self.animation.fill {
            FillMode::Backwards | FillMode::Both => 0.,
            _ => self.animation.delay.max(0.),
        }
    }
}

impl Engine {
    /// Bring an element back as `node` while `leaving` plays its exit, its last `count` plays.
    /// `list` is the `transform` list that `leaving` shows, if it has one. Call it once `node`
    /// has its values and its `animation` row, and before removing `leaving`.
    ///
    /// The entrance that shows first starts at what `leaving` shows, if it plays once forwards.
    /// Every other property of the exit goes back to the value of `node` with the exit's easing,
    /// in the time that the exit has played, up to one iteration. That includes what was left of
    /// an earlier return.
    pub fn turn_exit(
        &mut self,
        leaving: u64,
        count: usize,
        node: u64,
        list: Option<&TransformList>,
    ) {
        let now = self.sample_time();
        let left = self.animations.get(&leaving).map_or(&[][..], Vec::as_slice);
        if self.still || left.is_empty() {
            return;
        }
        let (before, exits) = left.split_at(left.len().saturating_sub(count));
        let mut mask = exits.iter().fold(0, |mask, play| {
            mask | play.animation.keyframes.property_mask()
        });
        let mut shown = Vec::new();
        while mask != 0 {
            let property = Property::from_slot(mask.trailing_zeros());
            mask &= mask - 1;
            let value = self.sampled_value(leaving, property);
            shown.extend(value.map(|value| Shown::Value(property, value)));
        }
        let listed = exits.iter().any(|play| animates(&play.animation, None));
        shown.extend(list.filter(|_| listed).cloned().map(Shown::List));

        let timed = self.timeline_bound(node);
        let mut plays = self.animations.get(&node).cloned().unwrap_or_default();
        let entrances = plays.len();
        let pending = self.start_on_frame.then_some(now);
        let dark = plays.first().is_some_and(|play| play.dark);
        for shown in shown {
            let set = shown.set();
            let entrance = plays[..entrances]
                .iter_mut()
                .filter(|play| animates(&play.animation, set))
                .rev()
                .min_by(|a, b| a.wait().total_cmp(&b.wait()));
            if let Some(play) = entrance {
                let row = &play.animation;
                let once = row.direction == Direction::Normal && row.iterations == 1.;
                // A session clock or a drag can have it partway already.
                if once && !row.paused && !timed && play.local(now) == 0. {
                    start_at(&mut play.animation, &shown);
                    play.turn = Turn::Entrance;
                    let wait = play.wait();
                    if wait > 0. {
                        let held = Easing::Steps {
                            count: 1,
                            position: StepPosition::JumpEnd,
                        };
                        let held = track(&shown, wait, held);
                        plays.push(AnimationPlay::beside(Turn::Wait, held, now, pending, dark));
                    }
                }
                continue;
            }
            let play = exits.iter().rev().find(|p| animates(&p.animation, set));
            let Some(play) = play else { continue };
            let row = &play.animation;
            let opening = opening(row, set);
            // A delay counts while the exit holds a first keyframe of its own.
            let held =
                opening.is_some() && matches!(row.fill, FillMode::Backwards | FillMode::Both);
            let begun = if held { row.delay.min(0.) } else { row.delay };
            let remains = before
                .iter()
                .filter(|play| play.turn == Turn::Track && animates(&play.animation, set))
                .map(|play| play.animation.duration - play.left.unwrap_or(play.local(now)))
                .fold(0., f64::max);
            let duration = ((play.local(now) - begun).max(0.) + remains).min(row.duration);
            if duration > 0. {
                let easing = opening.and_then(|f| f.easing.as_ref());
                let back = track(&shown, duration, easing.unwrap_or(&row.easing).clone());
                plays.push(AnimationPlay::beside(Turn::Track, back, now, pending, dark));
            }
        }
        if plays.is_empty() {
            return;
        }
        self.dirty_mask(node, super::animate::plays_mask(&plays, false));
        self.animations.insert(node, plays);
        self.schedule_animations(node);
    }

    /// Bring an element back as `node` before a frame has shown that `gone` left: its animations
    /// go on as if it had stayed. Call it once `node` has its `animation` row, and before removing
    /// `gone`, which has not started its exit.
    pub fn stay(&mut self, gone: u64, node: u64) {
        let old = self.animations.get(&gone).filter(|_| !self.still);
        let Some(old) = old.cloned() else { return };
        let plays = self.animation_plays(node);
        // A row with a time of the session is there already.
        let elapsed = (plays.first()).map_or(0., |play| play.local(self.sample_time()));
        let timed = elapsed != 0. && !self.timeline_bound(node);
        let row = Animations(plays.iter().map(|play| play.animation.clone()).collect());
        self.dirty_mask(node, super::animate::plays_mask(&old, false));
        self.animations.insert(node, old);
        self.keep_turned(node, &row, |engine, row| {
            if timed {
                engine.install_animations::<true>(node, row, elapsed, false);
            } else {
                engine.install_animations::<false>(node, row, 0., false);
            }
        });
    }

    /// Take a new `animation` row and keep what an exit has turned around: a restated row
    /// neither restarts an entrance at its own first keyframe nor drops a value on its way.
    pub(super) fn keep_turned(
        &mut self,
        node: u64,
        animations: &Animations,
        install: impl FnOnce(&mut Self, &Animations),
    ) {
        let turned = |play: &AnimationPlay| play.turn == Turn::Entrance || play.turn.beside();
        let turned = |plays: &Vec<AnimationPlay>| plays.iter().any(turned);
        if !self.animations.get(&node).is_some_and(turned) {
            return install(self, animations);
        }
        let (now, still) = (self.sample_time(), self.still);
        let plays = self.animations.get_mut(&node).expect("a turned play");
        let mut tracks: Vec<_> = plays.extract_if(.., |p| p.turn.beside()).collect();
        let mut row = animations.clone();
        // As the row is paired: from its end, each name with the last play of that name.
        let mut unpaired: Vec<_> = plays.iter().filter(|_| !still).collect();
        for entry in row.0.iter_mut().rev() {
            let paired = unpaired
                .iter()
                .rposition(|p| p.animation.name == entry.name);
            let play = paired.map(|at| unpaired.remove(at));
            if let Some(play) = play.filter(|p| p.turn == Turn::Entrance) {
                entry.keyframes = play.animation.keyframes.clone();
            }
        }
        if still {
            plays.iter_mut().for_each(|p| p.turn = Turn::No);
        }
        install(self, &row);
        let plays = self.animation_plays(node);
        let gone = |play: &mut AnimationPlay| {
            // A value waits only while its entrance is in the row.
            let set = play.animation.keyframes.0[0].values.first();
            let set = set.map(|(property, _)| *property);
            let enters =
                |p: &AnimationPlay| p.turn == Turn::Entrance && animates(&p.animation, set);
            still
                || play.local(now) >= play.animation.duration
                || play.turn == Turn::Wait && !plays.iter().any(enters)
        };
        let gone: Vec<_> = tracks.extract_if(.., gone).collect();
        self.dirty_mask(node, super::animate::plays_mask(&gone, false));
        if !tracks.is_empty() {
            self.animations.entry(node).or_default().extend(tracks);
            self.schedule_animations(node);
        }
    }
}
