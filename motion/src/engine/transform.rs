//! A box's `transform` list under `transition` and `animation` (LLP 1055.000 D5).
//!
//! @ref CSS Transitions 1 §3 (starting, interrupting, reversing)
//!
//! A list is not a [`Value`](crate::Value), so the engine has no slot for it.
//! The host keeps a [`TransformTrack`] for each box that has a list, beside the
//! engine that plays the box's other properties. The track reads the node's
//! `transition` and `animation` rows and the clock from that engine, so both
//! start and end together.

use super::turn::topmost;
use super::Engine;
use crate::property::Property;
use crate::transition::{Curve, Running, Transition, TransitionProperty};
use exact_svg_parse::TransformList;

/// One box's `transform` list and the transition on its way to it.
#[derive(Debug, Clone, Default)]
pub struct TransformTrack {
    target: TransformList,
    from: TransformList,
    /// CSS §3.2: the list a reversal is measured against.
    reversing_adjusted_start: TransformList,
    /// The progress from `from` to `target`.
    running: Option<Running>,
}

impl TransformTrack {
    /// A box first seen with `list`, which takes it without a transition.
    pub fn new(list: TransformList) -> Self {
        Self {
            target: list,
            ..Self::default()
        }
    }

    /// Take the box's committed list, as [`Engine::observe`] takes a value.
    /// The engine has the node's rows by then.
    pub fn observe(&mut self, engine: &mut Engine, node: u64, list: TransformList) {
        // Keyframes that set only `transform` name no property that the engine
        // samples. This keeps its clock running for them.
        engine.set_node_sampled(node, true);
        let declaration = match engine.transitions.get(&node) {
            None => Some(&Transition::INITIAL),
            Some(rows) => rows.0.iter().rev().find(|t| {
                use TransitionProperty::{All, Transform};
                matches!(t.property, All | Transform)
            }),
        };
        if list == self.target {
            if declaration.is_none() {
                self.running = None;
            }
            return;
        }
        let now = engine.sample_time();
        let current = self.own(now);
        let declaration = declaration
            .filter(|t| t.starts() && !engine.still && current != list)
            // As for a path, a spring plays its curve from rest.
            .map(|t| t.governing(Property::D));
        let Some(declaration) = declaration else {
            *self = Self::new(list);
            return;
        };
        let reverses = self
            .running
            .as_ref()
            .filter(|r| matches!(r.curve, Curve::Easing { .. }))
            .filter(|_| list == self.reversing_adjusted_start);
        let mut curve = Running::progress(&declaration, reverses, now);
        curve.pending = engine.start_on_frame.then_some(now);
        self.reversing_adjusted_start = match reverses {
            Some(_) => std::mem::replace(&mut self.target, list),
            None => {
                self.target = list;
                current.clone()
            }
        };
        self.from = current;
        self.running = Some(curve);
    }

    /// The list that a transition is on its way to.
    pub fn underway(&self) -> Option<&TransformList> {
        self.running.as_ref().map(|_| &self.target)
    }

    /// When the transition under way ends, in seconds on the clock.
    pub fn end(&self) -> Option<f64> {
        self.running.as_ref().map(Running::end_time)
    }

    /// Finish the transition at once.
    pub fn snap(&mut self) {
        self.running = None;
    }

    /// Start a waiting transition at the frame that the engine presented last,
    /// and end one that is over.
    pub fn present(&mut self, engine: &Engine) {
        let Some(curve) = &mut self.running else {
            return;
        };
        if let Some(begin) = curve.pending.filter(|&begin| begin <= engine.shown) {
            curve.start += engine.shown - begin;
            curve.pending = None;
        }
        if curve.sample_value(engine.sample_time()).1 {
            self.running = None;
        }
    }

    fn own(&self, now: f64) -> TransformList {
        match &self.running {
            Some(curve) => {
                let progress = curve.sample_value(now).0.x;
                self.from.between(&self.target, progress as f32)
            }
            None => self.target.clone(),
        }
    }

    /// The list to draw now. A running transition is above the animations in
    /// CSS's cascade, and the last animation that applies wins.
    pub fn sample(&self, engine: &Engine, node: u64) -> TransformList {
        let now = engine.sample_time();
        let own = self.own(now);
        if self.running.is_some() {
            return own;
        }
        let plays = engine.animation_plays(node);
        let shown = topmost(plays, None, now, &own, |play, at, own| {
            play.animation.transform(at, own)
        });
        shown.unwrap_or(own)
    }

    /// When the list can change next, as [`Engine::next_change`] says for the
    /// engine's own values.
    pub fn next_change(&self, engine: &Engine, node: u64) -> Option<f64> {
        let now = engine.sample_time();
        // A transition covers the animations until it ends.
        if let Some(curve) = &self.running {
            return Some(curve.next_change(now).max(now));
        }
        let plays = engine.animation_plays(node).iter();
        let plays = plays
            .filter(|p| p.hold.is_none() && p.animation.keyframes.transforms().next().is_some())
            .filter_map(|p| {
                if p.pending.is_some() {
                    return Some(now);
                }
                let next = p
                    .animation
                    .next_transform_change(p.local(now), &self.target)?;
                Some((p.start + next).max(now))
            });
        plays.reduce(f64::min)
    }
}
