//! Session-scoped gesture runtime + motion engine for the Android hybrid host (`LLP 1215.002`).
//!
//! All mutable state hangs off [`HybridGestureSession`] (zero process-wide globals, `P12`).

use exact_motion::gesture::{
    EdgeDistances, GestureCommit, GestureEventKind, GestureId, GestureProgramEvent, GestureRuntime,
    HapticCue, HapticKind, KneePress, PlatformFeel, PointerPhase, PointerSample,
    ReorderAvailableActions, ReorderHandleDesc, ReorderListDesc, ReorderPhase, ReorderSlot,
    ReorderStepAction, ScrollAxes, REORDER_OFFSET_NODE_BIT,
};
use exact_motion::{
    Change, Engine, Property, TimingFunction, Transition, TransitionProperty, Transitions, Value,
};

pub(crate) fn android_transition(
    property: TransitionProperty,
    curve: i32,
    duration: f64,
    delay: f64,
    parameters: [f64; 4],
) -> Option<Transition> {
    // The canvas widens f32 seconds to f64. Recover a whole millisecond only
    // when it encodes to exactly the same word, so 600ms ends at 0.6s.
    let seconds = |value: f64| {
        let whole = (value * 1000.).round() / 1000.;
        if f64::from(whole as f32) == value {
            whole
        } else {
            value
        }
    };
    exact_motion::native::transition(
        property,
        curve,
        seconds(duration),
        seconds(delay),
        parameters,
    )
}

/// The properties of a gesture that an authored `transition` can time, in the order of their rows.
const CLOCKED: [Property; 3] = [Property::Translate, Property::Scale, Property::Rotate];
const CLOCK_COLUMNS: usize = 7;
pub(crate) type ClockRows = [f64; CLOCKED.len() * CLOCK_COLUMNS];
/// Curve codes of `CanvasMotion.kt` beside those of [`android_transition`].
const CLOCK_NONE: i32 = -1;
const CLOCK_SPRING: i32 = -2;

pub(crate) const STYLE_PROPERTIES: &[Property] = Property::ALL.split_at(5).0;

/// Scroll arbitration bitmask constants shared with `GestureController.kt`.
pub const SCROLL_ALLOW_SIMULTANEOUS: u32 = 1 << 0;
pub const SCROLL_REQUIRE_FAILURE: u32 = 1 << 1;
pub const SCROLL_BLOCK_INTERCEPT: u32 = 1 << 2;

/// Recognizer lifecycle state codes returned to `GestureController.kt`.
pub const STATE_POSSIBLE: u32 = 0;
pub const STATE_BEGAN: u32 = 1;
pub const STATE_CHANGED: u32 = 2;
pub const STATE_ENDED: u32 = 3;
pub const STATE_CANCELLED: u32 = 4;
/// Set beside a state code while the press under the drag waits for the knee of its swipe.
pub const PRESS_WAITS: u32 = 1 << 3;

/// Session-scoped Android gesture runtime + motion spring engine (`P12`).
pub struct HybridGestureSession {
    #[cfg(any(test, exact_list_transitions))]
    transitions: std::collections::BTreeMap<u64, (exact_motion::engine::TransformTrack, String)>,
    #[cfg(any(test, exact_android_animation_start))]
    starts: std::collections::BTreeMap<u64, i32>,
    engine: Engine,
    runtime: GestureRuntime,
    press: KneePress,
    pending_haptics: Vec<HapticCue>,
    pending_commits: Vec<GestureCommit>,
    height_handles: std::collections::BTreeSet<u64>,
    #[cfg(any(test, exact_android_drag_timelines))]
    follows: std::collections::BTreeMap<u64, crate::keyframes::Follow>,
    #[cfg(any(test, all(exact_box_transforms, exact_android_keyframes)))]
    pub(crate) lists: std::collections::BTreeMap<u64, Vec<crate::keyframes::ListTrack>>,
}

#[cfg(any(test, exact_pinch))]
fn moves_pinch(commit: &GestureCommit) -> bool {
    matches!(commit.kind, exact_motion::gesture::GestureCommitKind::Pinch(p) if !p.ended)
}

impl HybridGestureSession {
    /// Creates a new gesture session calibrated to Android's `scaledTouchSlop` in dp.
    pub fn new(scaled_touch_slop_dp: f64) -> Self {
        let mut feel = PlatformFeel::android();
        if scaled_touch_slop_dp.is_finite() && scaled_touch_slop_dp > 0.0 {
            feel.slop = scaled_touch_slop_dp;
        }
        let mut runtime = GestureRuntime::new();
        runtime.set_platform_feel(feel);
        Self {
            #[cfg(any(test, exact_list_transitions))]
            transitions: Default::default(),
            #[cfg(any(test, exact_android_animation_start))]
            starts: Default::default(),
            engine: Engine::new(),
            runtime,
            press: KneePress::default(),
            pending_haptics: Vec::new(),
            pending_commits: Vec::new(),
            height_handles: Default::default(),
            #[cfg(any(test, exact_android_drag_timelines))]
            follows: Default::default(),
            #[cfg(any(test, all(exact_box_transforms, exact_android_keyframes)))]
            lists: Default::default(),
        }
    }

    fn seed_node(&mut self, node: u64) {
        let now = self.engine.now();
        for (prop, val) in [
            (Property::Translate, Value::new(0.0, 0.0)),
            (Property::Scale, Value::new(1.0, 0.0)),
            (Property::Rotate, Value::new(0.0, 0.0)),
            (Property::Opacity, Value::new(1.0, 0.0)),
        ] {
            if self.engine.value(node, prop).is_none() {
                let _ = self.engine.advance(now);
                self.observe_value(node, prop, val);
            }
        }
        let _ = self
            .engine
            .set_transitions(node, Transitions(vec![Self::spring()]));
    }

    fn spring() -> Transition {
        Transition::new(
            TransitionProperty::All,
            0.0,
            TimingFunction::Spring(PlatformFeel::android().spring),
        )
    }

    /// Set how a node with a gesture reaches the values that the app writes. Each row holds the
    /// curve, duration, delay and parameters of one property. A property without a transition of
    /// its own keeps the gesture's spring. Without `rows` every change is immediate.
    pub fn set_clocks(&mut self, node: u64, rows: Option<&ClockRows>, now: f64) -> bool {
        let mut list = Transitions::NONE;
        let mut ended = Vec::new();
        if let Some(rows) = rows {
            // The last row that covers a property governs it.
            list.0.push(Self::spring());
            for (&property, row) in CLOCKED.iter().zip(rows.chunks_exact(CLOCK_COLUMNS)) {
                let [curve, duration, delay, parameters @ ..] = row else {
                    return false;
                };
                let named = TransitionProperty::Property(property);
                list.0.push(match *curve as i32 {
                    CLOCK_SPRING => continue,
                    CLOCK_NONE => {
                        ended.push(property);
                        Transition {
                            property: named,
                            ..Transition::INITIAL
                        }
                    }
                    curve => {
                        let parameters = parameters.try_into().expect("four parameters");
                        match android_transition(named, curve, *duration, *delay, parameters) {
                            Some(row) => row,
                            None => return false,
                        }
                    }
                });
            }
        }
        if now > self.engine.now() && self.engine.advance(now).is_err()
            || self.engine.set_transitions(node, list).is_err()
        {
            return false;
        }
        // `none` also ends a transition on its way to an unchanged value. A finger keeps its hold.
        ended.into_iter().all(|property| self.land(node, property))
    }

    /// End a running transition at its value. Leave a property under a finger alone.
    fn land(&mut self, node: u64, property: Property) -> bool {
        !self.engine.is_active(node, property)
            || (self.engine.target(node, property))
                .is_none_or(|value| self.engine.snap(node, property, value).is_ok())
    }

    /// Registers a Contract `gesture="..."` DSL on `node` and returns the primary `GestureId` (`0` on error).
    pub fn register_dsl(&mut self, node: u64, dsl: &str) -> u32 {
        self.seed_node(node);
        self.runtime
            .register_dsl(node, dsl)
            .ok()
            .and_then(|pids| {
                pids.first()
                    .and_then(|p| self.runtime.primary_gesture_id(*p).map(|g| g.0))
            })
            .unwrap_or(0)
    }

    /// Update a swipe if its recognizer and the held direction still apply.
    pub fn retune(&mut self, node: u64, from: &str, to: &str, contact_width: f64) -> bool {
        self.runtime.retune_at_width(
            node,
            from,
            to,
            exact_motion::gesture::program::SwipeHaptic::Outward,
            Some(contact_width),
        )
    }

    /// Gives the layout width of `node` before a contact begins on it.
    pub fn measure(&mut self, node: u64, width: f64) {
        self.runtime.measure(node, width);
    }

    /// A named sheet reports its measured height. Only the action chooses the stop.
    pub fn register_height_handle(&mut self, node: u64) -> u32 {
        use exact_motion::gesture::{GestureProgram, ReleaseRule, ScrollPolicy, TransferBounds};
        let GestureProgram::Single(mut p) =
            GestureProgram::height_drag(node, 0.0, f32::MAX.into(), Vec::new())
        else {
            return 0;
        };
        p.release = ReleaseRule::ReturnToRest;
        p.bounds = TransferBounds::Clamp {
            min: 0.0,
            max: f32::MAX.into(),
        };
        p.scroll = ScrollPolicy::BlockScroll;
        self.seed_node(node);
        let gesture = self
            .runtime
            .register(GestureProgram::Single(p))
            .ok()
            .and_then(|id| self.runtime.primary_gesture_id(id))
            .map_or(0, |id| id.0);
        if gesture != 0 {
            self.height_handles.insert(node);
        }
        gesture
    }

    /// An ordinary style occupies a motion slot without a gesture registration.
    #[allow(clippy::too_many_arguments)]
    pub fn set_style(
        &mut self,
        node: u64,
        property: Property,
        [x, y, z, w]: [f64; 4],
        size: (f64, f64),
        curve: i32,
        duration: f64,
        delay: f64,
        parameters: [f64; 4],
        now: f64,
    ) -> bool {
        // `motion(transition="none")` ends the transition that this update started. The
        // property keeps its declared transition for the next one.
        #[cfg(exact_motion_transaction)]
        if curve == -2 {
            return self
                .engine
                .snap(node, property, Value::four(x, y, z, w))
                .is_ok();
        }
        // Zero duration still covers a running transition to the same target.
        let transitions = if curve == -1 {
            Transitions::NONE
        } else {
            let Some(row) = android_transition(
                TransitionProperty::Property(property),
                curve,
                duration,
                delay,
                parameters,
            ) else {
                return false;
            };
            if property == Property::Translate && matches!(row.timing, TimingFunction::Spring(_)) {
                self.engine.set_translate_box(node, Some(size));
            }
            Transitions(vec![row])
        };
        (now <= self.engine.now() || self.engine.advance(now).is_ok())
            && self.engine.set_transitions(node, transitions).is_ok()
            && self.observe_value(node, property, Value::four(x, y, z, w))
    }

    #[cfg(any(test, exact_android_keyframes))]
    pub(crate) fn set_animations(
        &mut self,
        node: u64,
        list: &exact_motion::Animations,
        now: f64,
        #[cfg(any(test, exact_android_animation_start))] start: Option<(i32, i32)>,
    ) -> bool {
        if now > self.engine.now() && self.engine.advance(now).is_err() {
            return false;
        }
        #[cfg(any(test, exact_android_animation_start))]
        if let Some((start, age)) = start {
            let restart = self.starts.get(&node) != Some(&start);
            if self
                .engine
                .set_animations_at(node, list, f64::from(age) / 1000., restart)
                .is_err()
            {
                return false;
            }
            self.starts.insert(node, start);
            return true;
        }
        if self.engine.set_animations(node, list).is_err() {
            return false;
        }
        #[cfg(any(test, exact_android_animation_start))]
        self.starts.remove(&node);
        true
    }

    /// Bind `node`'s keyframes to a drag, or return them to the clock.
    #[cfg(any(test, exact_android_drag_timelines))]
    pub(crate) fn follow(&mut self, node: u64, follow: Option<crate::keyframes::Follow>) {
        match follow {
            Some(follow) => _ = self.follows.insert(node, follow),
            None if self.follows.remove(&node).is_some() => {
                self.engine.set_animation_timeline(node, None);
            }
            None => {}
        }
        self.seek(node);
    }

    /// Move a follower to where its source is now. The source can have registered again since.
    #[cfg(any(test, exact_android_drag_timelines))]
    fn seek(&mut self, node: u64) {
        use exact_motion::NamedTimeline;
        let Some(&follow) = self.follows.get(&node) else {
            return;
        };
        let timeline = follow.source.map_or(NamedTimeline::Inactive, |source| {
            // A source whose gesture is off stands at rest. One that is on keeps its transitions.
            if self.engine.value(source, Property::Translate).is_none() {
                self.seed_node(source);
            }
            self.engine
                .set_drag_timeline(source, Some(follow.horizontal));
            if follow.knee {
                let x = self
                    .engine
                    .value(source, Property::Translate)
                    .unwrap_or_default()
                    .x;
                self.engine.set_swipe_percent(
                    source,
                    self.runtime
                        .swipe_percent(&self.engine, source, x)
                        .unwrap_or_default(),
                );
                NamedTimeline::Knee(source)
            } else {
                NamedTimeline::Source(source)
            }
        });
        self.engine
            .set_animation_timeline(node, Some((timeline, follow.range)));
    }

    /// Queries the scroll arbitration bitmask for `(gesture_id, scroller_axes)`.
    pub fn scroll_arbitration(&self, gesture_id: u32, scroller_axes: u32) -> u32 {
        let axes = match scroller_axes {
            1 => ScrollAxes::Horizontal,
            2 => ScrollAxes::Vertical,
            3 => ScrollAxes::Both,
            _ => ScrollAxes::None,
        };
        let Some(d) = self
            .runtime
            .arena()
            .scroll_arbitration(GestureId(gesture_id), axes)
        else {
            return 0;
        };
        let mut bits = 0u32;
        if d.allow_simultaneous {
            bits |= SCROLL_ALLOW_SIMULTANEOUS;
        }
        if d.require_scroll_failure {
            bits |= SCROLL_REQUIRE_FAILURE;
        }
        if d.block_scroll_intercept {
            bits |= SCROLL_BLOCK_INTERCEPT;
        }
        bits
    }

    pub fn set_still(&mut self, still: bool) {
        self.engine.set_still(still);
    }

    /// Steps one pointer sample through `GestureRuntime` and returns `STATE_*`, with
    /// [`PRESS_WAITS`] while the press goes on.
    #[allow(clippy::too_many_arguments)]
    pub fn step_pointer(
        &mut self,
        pointer_id: u32,
        phase: u32,
        x: f64,
        y: f64,
        time_s: f64,
        leading_edge: f64,
        trailing_edge: f64,
        hit_chain: &[u64],
    ) -> u32 {
        let phase = match phase {
            0 => PointerPhase::Down,
            1 => PointerPhase::Move,
            2 => PointerPhase::Up,
            4 => PointerPhase::LostCapture,
            _ => PointerPhase::Cancel,
        };
        let sample = PointerSample {
            pointer_id,
            phase,
            x,
            y,
            time_s,
            edge: EdgeDistances {
                leading: leading_edge,
                trailing: trailing_edge,
            },
        };
        if phase == PointerPhase::Down {
            self.press = KneePress::default();
        }
        let res = self.runtime.step_host(sample, hit_chain, &mut self.engine);
        self.answer(res.ok())
    }

    /// Advances active recognizer deadlines to `now_s` and returns what [`Self::step_pointer`] does.
    pub fn advance(&mut self, now_s: f64) -> u32 {
        let res = self.runtime.advance(now_s, &mut self.engine);
        self.answer(res.ok())
    }

    fn answer(&mut self, events: Option<Vec<GestureProgramEvent>>) -> u32 {
        let state = events.map_or(STATE_POSSIBLE, |events| {
            self.press.step(&events, &self.runtime);
            self.record_events(events)
        });
        state | u32::from(self.press == KneePress::Waits) * PRESS_WAITS
    }

    /// Returns the earliest active recognizer deadline in seconds, or `-1.0` when idle.
    pub fn next_deadline(&self) -> f64 {
        self.runtime.next_deadline().unwrap_or(-1.0)
    }

    /// Detaches all gesture programs on `node`.
    pub fn detach_node(&mut self, node: u64) {
        self.unregister(node, false);
    }

    pub(crate) fn unregister(&mut self, node: u64, replacing: bool) {
        let evs = self
            .runtime
            .unregister_host(&mut self.engine, node, replacing);
        self.height_handles.remove(&node);
        #[cfg(any(test, exact_android_animation_start))]
        self.starts.remove(&node);
        #[cfg(any(test, exact_android_drag_timelines))]
        self.follows.remove(&node);
        #[cfg(any(test, all(exact_box_transforms, exact_android_keyframes)))]
        self.lists.remove(&node);
        #[cfg(any(test, exact_list_transitions))]
        self.transitions.remove(&node);
        self.pending_commits.retain(|commit| commit.node != node);
        self.pending_haptics.retain(|cue| cue.node != node);
        let _ = self.record_events(evs);
    }

    /// Samples `[tx, ty, scale, rotate_deg, opacity, height, tx_pct, ty_pct, scale_y]` at `now_s`;
    /// returns `true` while this node is active.
    pub fn sample_transform(&mut self, node: u64, now_s: f64) -> ([f64; 9], bool) {
        // All nodes in a frame share one clock. Advancing resamples every running track.
        if now_s > self.engine.now() {
            let _ = self.engine.advance(now_s);
            let _ = self.engine.frame();
        }
        // System animations are off. That ends what already runs, except under a finger.
        if self.engine.is_still() {
            for &property in STYLE_PROPERTIES {
                self.land(node, property);
            }
        }
        // A move of the finger takes no time, so no frame seeks its followers.
        #[cfg(any(test, exact_android_drag_timelines))]
        self.seek(node);
        #[cfg(not(any(test, exact_android_keyframes)))]
        let value = |property| self.engine.value(node, property);
        #[cfg(any(test, exact_android_keyframes))]
        let value = |property| self.engine.sampled_value(node, property);
        let tr = value(Property::Translate).unwrap_or(Value::ZERO);
        // A gesture sets only the first factor.
        let [scale, scale_y] = value(Property::Scale).map_or([1.0; 2], |v| [v.x, v.y]);
        let rotation = value(Property::Rotate).map_or(0.0, |v| v.x);
        let opacity = value(Property::Opacity).map_or(1.0, |v| v.x);
        let height = value(Property::Height)
            .filter(|_| self.runtime.has_height_program(node))
            .map_or(f64::NAN, |v| v.x);
        #[cfg(any(test, exact_list_transitions))]
        let moving = self.transitions.get_mut(&node).is_some_and(|(track, _)| {
            if self.engine.is_still() {
                track.snap();
            }
            track.present(&self.engine);
            track.underway().is_some()
        });
        #[cfg(not(any(test, exact_list_transitions)))]
        let moving = false;
        let active = moving
            || STYLE_PROPERTIES
                .iter()
                .any(|p| self.engine.is_active(node, *p));
        #[cfg(any(test, exact_android_keyframes))]
        let active = active || {
            let (now, plays) = (self.engine.now(), self.engine.animation_plays(node));
            plays.iter().any(|play| {
                play.hold.is_none()
                    && exact_motion::AnimationPlay::local(play, now) < play.animation.end_time()
            })
        };
        (
            [
                tr.x, tr.y, scale, rotation, opacity, height, tr.z, tr.w, scale_y,
            ],
            active,
        )
    }

    #[cfg(any(test, exact_list_transitions))]
    pub(crate) fn set_list(
        &mut self,
        node: u64,
        text: String,
        timing: Option<Transition>,
        now: f64,
    ) -> bool {
        use exact_motion::{engine::TransformTrack, transform::TransformList};
        // An empty row detaches the player. The identity target is spelled "none".
        if text.is_empty() && timing.is_none() {
            self.transitions.remove(&node);
            return true;
        }
        let Some(list) = TransformList::parse(&text) else {
            return false;
        };
        if now > self.engine.now() && self.engine.advance(now).is_err() {
            return false;
        }
        if self
            .engine
            .set_transitions(node, Transitions(timing.into_iter().collect()))
            .is_err()
        {
            return false;
        }
        let (track, target) = self
            .transitions
            .entry(node)
            .or_insert_with(|| (TransformTrack::new(list.clone()), String::new()));
        track.present(&self.engine);
        track.observe(&mut self.engine, node, list);
        *target = text;
        true
    }

    #[cfg(any(
        test,
        exact_list_transitions,
        all(exact_box_transforms, exact_android_keyframes)
    ))]
    pub(crate) fn sample_list(&self, node: u64) -> Option<[f64; 6]> {
        #[cfg(any(test, exact_list_transitions))]
        if let Some((track, _)) = self.transitions.get(&node) {
            track.underway()?;
            return Some(track.sample(&self.engine, node).matrix().map(f64::from));
        }
        #[cfg(any(test, all(exact_box_transforms, exact_android_keyframes)))]
        return self.keyframe_list(node);
        #[cfg(not(any(test, all(exact_box_transforms, exact_android_keyframes))))]
        None
    }

    #[cfg(any(test, all(exact_box_transforms, exact_android_keyframes)))]
    fn keyframe_list(&self, node: u64) -> Option<[f64; 6]> {
        let tracks = self.lists.get(&node)?;
        let plays = self.engine.animation_plays(node);
        tracks.iter().rev().find_map(|track| {
            let play = plays.get(track.index)?;
            track.sample(
                &play.animation,
                exact_motion::AnimationPlay::local(play, self.engine.now()),
            )
        })
    }

    /// Returns `(min_detent, max_detent)` when `node` declares a vertical `scroll=handoff` detent sheet.
    pub fn handoff_bounds(&self, node: u64) -> Option<(f64, f64)> {
        self.runtime.handoff_detent_bounds(node)
    }

    /// Feeds an authored style update into `Engine` for `prop_code` (`0=Translate,1=Scale,2=Rotate,3=Opacity,4=Height`).
    /// `z` and `w` are the percentages of a translation, and `size` is the box they refer to.
    /// Returns `true` when a spring to the new target should wake. A held property keeps its presentation and
    /// goes to the new target when the gesture lets go.
    pub fn observe_box_style(
        &mut self,
        node: u64,
        prop_code: u32,
        [x, y, z, w]: [f64; 4],
        size: (f64, f64),
        now_s: f64,
    ) -> bool {
        if [x, y, z, w].iter().any(|n| !n.is_finite()) {
            return false;
        }
        let Some(&prop) = STYLE_PROPERTIES.get(prop_code as usize) else {
            return false;
        };
        if prop == Property::Height && !self.runtime.has_height_program(node) {
            return false;
        }
        let value = Value::four(x, y, z, w);
        if !self
            .runtime
            .needs_style_update(&self.engine, node, prop, value)
        {
            return false;
        }
        if prop == Property::Translate {
            // The place that the box leaves can have percentages too.
            self.engine.set_translate_box(node, Some(size));
        }
        (now_s <= self.engine.now() || self.engine.advance(now_s).is_ok())
            && self.observe_value(node, prop, value)
            && !self.engine.is_held(node, prop)
    }

    /// What keyframes show of a property that rests at `value`.
    #[cfg(any(test, exact_android_keyframes))]
    pub(crate) fn sample_over(
        &mut self,
        node: u64,
        property: Property,
        value: Value,
    ) -> Option<Value> {
        if self.engine.target(node, property) != Some(value) {
            self.observe_value(node, property, value);
        }
        self.engine.sampled_value(node, property)
    }

    fn observe_value(&mut self, node: u64, property: Property, value: Value) -> bool {
        let ok = self
            .engine
            .observe(Change {
                node,
                property,
                value,
                velocity: None,
            })
            .is_ok();
        if ok {
            let _ = self.engine.frame();
        }
        ok
    }

    /// Drains queued committed gesture actions once (`LLP 1215.003` D3).
    pub fn take_commits(&mut self) -> Vec<GestureCommit> {
        core::mem::take(&mut self.pending_commits)
    }

    /// Drains queued haptic wire codes (`0=Selection, 1=Light, 2=Medium, 3=Commit`).
    pub fn take_haptics(&mut self) -> Vec<i32> {
        self.pending_haptics
            .drain(..)
            .map(|c| match c.kind {
                HapticKind::Selection => 0,
                HapticKind::ImpactLight => 1,
                HapticKind::ImpactMedium => 2,
                HapticKind::Commit => 3,
            })
            .collect()
    }

    /// Decodes a packed little-endian reorder scene snapshot and syncs `ReorderSession`.
    pub fn sync_reorder_bytes(&mut self, bytes: &[u8], now_s: f64) -> bool {
        let Some((lists, handles)) = decode_reorder_sync(bytes) else {
            return false;
        };
        let evs = self
            .runtime
            .reorder_mut()
            .sync_lists(lists, handles, &mut self.engine, now_s);
        let _ = self.record_events(evs);
        self.runtime.reorder().is_active()
    }

    /// Steps one root-space pointer sample through `ReorderSession`.
    /// Returns bitmask: bit 0 = `claimed`, bit 1 = `is_active`, bit 2 = `is_dragging`.
    #[allow(clippy::too_many_arguments)]
    pub fn reorder_step_pointer(
        &mut self,
        pointer_id: u32,
        phase: u32,
        root_x: f64,
        root_y: f64,
        time_s: f64,
        hit_chain: &[u64],
    ) -> u32 {
        let phase = match phase {
            0 => PointerPhase::Down,
            1 => PointerPhase::Move,
            2 => PointerPhase::Up,
            4 => PointerPhase::LostCapture,
            _ => PointerPhase::Cancel,
        };
        let slop = self
            .runtime
            .platform_feel()
            .map_or(PlatformFeel::android().slop, |f| f.slop);
        let (claimed, evs) = self.runtime.reorder_mut().step_pointer_root(
            pointer_id,
            phase,
            root_x,
            root_y,
            time_s,
            hit_chain,
            slop,
            &mut self.engine,
        );
        let _ = self.record_events(evs);
        let mut bits = u32::from(claimed);
        if self.runtime.reorder().is_active() {
            bits |= 1 << 1;
        }
        if self.runtime.reorder().phase() == ReorderPhase::Dragging {
            bits |= 1 << 2;
        }
        bits
    }

    /// Feeds live scroll offset into `ReorderSession` during drag/auto-scroll.
    pub fn reorder_step_scroll(&mut self, list_node: u64, scroll_y: f64, now_s: f64) -> bool {
        let evs =
            self.runtime
                .reorder_mut()
                .step_scroll(list_node, scroll_y, now_s, &mut self.engine);
        let _ = self.record_events(evs);
        self.runtime.reorder().is_active()
    }

    /// Rejects an active post-drop hold immediately when native drop input is refused.
    pub fn reorder_reject_hold(&mut self, now_s: f64) {
        let evs = self
            .runtime
            .reorder_mut()
            .reject_hold(now_s, &mut self.engine);
        let _ = self.record_events(evs);
    }

    /// Cancels any active reorder interaction cleanly.
    pub fn reorder_cancel(&mut self, now_s: f64) {
        let evs = self.runtime.reorder_mut().cancel(now_s, &mut self.engine);
        let _ = self.record_events(evs);
    }

    /// Queries the active edge auto-scroll hint `[list_node, axis, vel_dp_s]`.
    pub fn reorder_autoscroll(&self) -> Option<[f64; 3]> {
        let h = self.runtime.reorder().autoscroll_hint()?;
        Some([h.list_node as f64, f64::from(h.axis), h.velocity_dp_s])
    }

    /// Samples the elevated lifted overlay visual state.
    pub fn reorder_lifted(&mut self, now_s: f64) -> Option<([i64; 4], [f64; 9])> {
        let t = now_s.max(self.engine.now());
        let evs = self.runtime.reorder_mut().advance(t, &mut self.engine);
        self.record_events(evs);
        let v = self.runtime.reorder().lifted_visual(&self.engine)?;
        Some((
            [
                v.origin_row_node as i64,
                v.origin_list_node as i64,
                v.hidden_row_node.unwrap_or(0) as i64,
                v.target_list_node as i64,
            ],
            [
                v.origin_rect[0],
                v.origin_rect[1],
                v.origin_rect[2],
                v.origin_rect[3],
                v.dx,
                v.dy,
                v.scale,
                v.elevation,
                v.opacity,
            ],
        ))
    }

    /// Samples additive sibling offsets as `[row0, dy0, ..., active_flag]`. With a grid they are
    /// `[row0, dx0, dy0, ..., active_flag + 2]`.
    pub fn reorder_sibling_offsets(&mut self, now_s: f64) -> Vec<f64> {
        if now_s > self.engine.now() {
            let _ = self.engine.advance(now_s);
            let _ = self.engine.frame();
        }
        let rows = self.runtime.reorder().active_sibling_nodes();
        let grid = TILES && self.runtime.reorder().has_grid();
        let mut out = Vec::with_capacity(rows.len() * (2 + usize::from(grid)) + 1);
        let mut active = self.runtime.reorder().is_active();
        for row in rows {
            active |= self
                .engine
                .is_active(REORDER_OFFSET_NODE_BIT | row, Property::Translate);
            let [dx, dy] = self.runtime.reorder().sibling_shift(row, &self.engine);
            out.push(row as f64);
            if grid {
                out.push(dx);
            }
            out.push(dy);
        }
        out.push(f64::from(u8::from(active) + 2 * u8::from(grid)));
        out
    }

    /// Queries available atomic screen-reader actions for `handle_node`.
    pub fn reorder_available_actions(&self, handle_node: u64) -> ReorderAvailableActions {
        self.runtime.reorder().available_actions(handle_node)
    }

    /// Executes an atomic screen-reader reorder action (`0=MoveUp, 1=MoveDown, 2=MoveToList`).
    pub fn reorder_step_action(
        &mut self,
        handle_node: u64,
        kind: u32,
        target_list_node: u64,
        now_s: f64,
    ) -> bool {
        let action = match kind {
            0 => ReorderStepAction::MoveUp,
            1 => ReorderStepAction::MoveDown,
            2 => ReorderStepAction::MoveToList(target_list_node),
            _ => return false,
        };
        let Some(ev) =
            self.runtime
                .reorder_mut()
                .step_action(handle_node, action, now_s, &mut self.engine)
        else {
            return false;
        };
        let _ = self.record_events(vec![ev]);
        true
    }

    fn record_events(&mut self, evs: Vec<GestureProgramEvent>) -> u32 {
        let mut state = STATE_POSSIBLE;
        for ev in evs {
            match ev {
                GestureProgramEvent::Lifecycle { kind, .. } => {
                    state = match kind {
                        GestureEventKind::Began => STATE_BEGAN,
                        GestureEventKind::Changed => STATE_CHANGED,
                        GestureEventKind::Ended => STATE_ENDED,
                        GestureEventKind::Cancelled => STATE_CANCELLED,
                    };
                }
                GestureProgramEvent::Haptic(cue) => self.pending_haptics.push(cue),
                GestureProgramEvent::Commit(commit) => {
                    // The owner settles even a no-op. Do not spring toward the old
                    // height between lifting the finger and receiving its decision.
                    if let exact_motion::gesture::GestureCommitKind::HeightRelease {
                        height, ..
                    } = commit.kind
                    {
                        if self.height_handles.contains(&commit.node) {
                            // A returning spring still owns its slot. Readopt
                            // only height, keeping other properties and timing.
                            self.engine.remove_property(commit.node, Property::Height);
                            let _ = self.engine.observe(Change {
                                node: commit.node,
                                property: Property::Height,
                                value: Value::new(height, 0.0),
                                velocity: None,
                            });
                        }
                    }
                    // The fingers of a frame step one by one. The app hears the last scale.
                    #[cfg(any(test, exact_pinch))]
                    if moves_pinch(&commit) {
                        self.pending_commits
                            .retain(|c| c.node != commit.node || !moves_pinch(c));
                    }
                    self.pending_commits.push(commit);
                }
                GestureProgramEvent::Present { .. } => {}
            }
        }
        state
    }
}

/// Encodes the trailing gesture spec + authored transform style sections of a hybrid delta
/// (`LLP 1215.002`, `LLP 1215.003` D4).
#[allow(clippy::too_many_arguments)]
pub(crate) fn encode_gesture_tail(
    buf: &mut Vec<u8>,
    whole: bool,
    removed: &[u32],
    gesture_updates: &[(u32, String)],
    removed_gestures: &[u32],
    gesture_nodes: &mut std::collections::BTreeSet<u32>,
    prev_gesture_styles: &mut std::collections::HashMap<u32, (u8, [u32; 6], [u32; 2])>,
    snapshot: &crate::Snapshot,
) {
    let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
    let push_f32 = |b: &mut Vec<u8>, v: f32| b.extend_from_slice(&v.to_le_bytes());
    push_u32(buf, gesture_updates.len() as u32);
    for (id, spec) in gesture_updates {
        push_u32(buf, *id);
        let bytes = spec.as_bytes();
        push_u32(buf, bytes.len() as u32);
        buf.extend_from_slice(bytes);
        if spec.is_empty() {
            gesture_nodes.remove(id);
            prev_gesture_styles.remove(id);
        } else {
            gesture_nodes.insert(*id);
        }
    }
    push_u32(buf, removed_gestures.len() as u32);
    for &id in removed_gestures {
        push_u32(buf, id);
        gesture_nodes.remove(&id);
        prev_gesture_styles.remove(&id);
    }
    if whole {
        gesture_nodes.clear();
        for (id, spec) in gesture_updates {
            if !spec.is_empty() {
                gesture_nodes.insert(*id);
            }
        }
        prev_gesture_styles.retain(|id, _| gesture_nodes.contains(id));
    } else {
        for &id in removed {
            gesture_nodes.remove(&id);
            prev_gesture_styles.remove(&id);
        }
    }
    #[allow(unused_mut)]
    let mut style_updates: Vec<(u32, u8, [f32; 6])> = Vec::new();
    #[cfg(exact_native)]
    for &gid in gesture_nodes.iter() {
        let Some((g, _)) = snapshot.row::<crate::Gesture>(gid) else {
            continue;
        };
        // A removed transform returns to its initial value. Paint owns opacity, so leave
        // its wire slot at one even if a transform changes in the same revision.
        let sent = prev_gesture_styles.get(&gid).map_or(0, |(mask, ..)| *mask);
        let smask = (g.style_mask & 0x17) as u8 | sent & 7;
        if smask == 0 {
            continue;
        }
        let vals = [g.tx, g.ty, g.scale, g.rotate, 1., g.height];
        // The transform section carries the percentages. The host reads them with this row, so a
        // new percentage sends the row again.
        let percent = snapshot
            .row::<exact_scene::Transform>(gid)
            .map_or([0.; 2], |(t, _)| [t.tx_pct, t.ty_pct]);
        let key = (smask, vals.map(f32::to_bits), percent.map(f32::to_bits));
        if whole || prev_gesture_styles.get(&gid) != Some(&key) {
            prev_gesture_styles.insert(gid, key);
            style_updates.push((gid, smask, vals));
        }
    }
    #[cfg(not(exact_native))]
    let _ = snapshot;
    push_u32(buf, style_updates.len() as u32);
    for (gid, smask, vals) in style_updates {
        push_u32(buf, gid);
        buf.push(smask);
        for v in vals {
            push_f32(buf, v);
        }
    }
    // Trailing Table::Reorder snapshot section (`LLP 1215.004` D5).
    #[cfg(exact_native)]
    {
        let reorders = snapshot.rows::<exact_scene::Reorder>();
        push_u32(buf, reorders.len() as u32);
        for (row, text) in reorders.values() {
            push_u32(buf, row.node);
            buf.push((row.role & 0xFF) as u8);
            buf.push((row.flags & 0xFF) as u8);
            push_u32(buf, row.parent_list);
            push_u32(buf, row.row_node);
            push_u32(buf, row.index);
            push_u32(buf, row.id_len);
            let bytes = text.as_bytes();
            push_u32(buf, bytes.len() as u32);
            buf.extend_from_slice(bytes);
        }
    }
    #[cfg(not(exact_native))]
    {
        push_u32(buf, 0);
    }
}

const TILES: bool = cfg!(any(not(exact_core_product), exact_tile_reorder));

fn decode_reorder_sync(bytes: &[u8]) -> Option<(Vec<ReorderListDesc>, Vec<ReorderHandleDesc>)> {
    let mut off = 0usize;
    let read_u32 = |o: &mut usize| -> Option<u32> {
        let s = bytes.get(*o..*o + 4)?;
        *o += 4;
        Some(u32::from_le_bytes(s.try_into().ok()?))
    };
    let read_f32 = |o: &mut usize| -> Option<f32> { Some(f32::from_bits(read_u32(o)?)) };
    let read_str = |o: &mut usize| -> Option<String> {
        let len = read_u32(o)? as usize;
        let s = bytes.get(*o..*o + len)?;
        *o += len;
        core::str::from_utf8(s).ok().map(str::to_owned)
    };
    let list_count = read_u32(&mut off)? as usize;
    let mut lists = Vec::with_capacity(list_count.min(64));
    for _ in 0..list_count {
        let list_node = u64::from(read_u32(&mut off)?);
        let total_count = read_u32(&mut off)? as usize;
        let vp_x = f64::from(read_f32(&mut off)?);
        let vp_y = f64::from(read_f32(&mut off)?);
        let vp_w = f64::from(read_f32(&mut off)?);
        let vp_h = f64::from(read_f32(&mut off)?);
        let scroll_y = f64::from(read_f32(&mut off)?);
        let max_scroll_y = f64::from(read_f32(&mut off)?);
        let content_extent = f64::from(read_f32(&mut off)?);
        let list_id = read_str(&mut off)?;
        let group_raw = read_str(&mut off)?;
        let group = (!group_raw.is_empty()).then_some(group_raw);
        // The high bit marks a grid, whose slots also carry a left edge and a width.
        let slot_count = read_u32(&mut off)?;
        let grid = TILES && slot_count >> 31 != 0;
        let slot_count = (slot_count & !(1 << 31)) as usize;
        let mut slots = Vec::with_capacity(slot_count.min(256));
        let mut tiles = Vec::new();
        for _ in 0..slot_count {
            let row_node = u64::from(read_u32(&mut off)?);
            let logical_index = read_u32(&mut off)? as usize;
            let y = f64::from(read_f32(&mut off)?);
            let height = f64::from(read_f32(&mut off)?);
            if grid {
                tiles.push([
                    f64::from(read_f32(&mut off)?),
                    f64::from(read_f32(&mut off)?),
                ]);
            }
            let key = read_str(&mut off)?;
            slots.push(ReorderSlot {
                row_node,
                logical_index,
                key,
                y,
                height,
                selected: false,
            });
        }
        // The host sends a grid in order, so `tiles` matches the sorted slots.
        slots.sort_by_key(|s| s.logical_index);
        lists.push(ReorderListDesc {
            list_node,
            list_id,
            group,
            document_x: vp_x,
            top_clip: 0.,
            first_y: 0.,
            viewport_origin: [vp_x, vp_y],
            viewport_size: [vp_w, vp_h],
            scroll_y,
            max_scroll_y,
            content_extent,
            total_count,
            slots,
            #[cfg(any(not(exact_core_product), exact_tile_reorder))]
            tiles,
            ..Default::default()
        });
    }
    let handle_count = read_u32(&mut off)? as usize;
    let mut handles = Vec::with_capacity(handle_count.min(256));
    for _ in 0..handle_count {
        let handle_node = u64::from(read_u32(&mut off)?);
        let row_node = u64::from(read_u32(&mut off)?);
        let list_node = u64::from(read_u32(&mut off)?);
        let disabled = *bytes.get(off)? != 0;
        off += 1;
        handles.push(ReorderHandleDesc {
            handle_node,
            row_node,
            list_node,
            disabled,
        });
    }
    Some((lists, handles))
}

#[cfg(any(test, exact_motion_tracks))]
mod tracks;

#[cfg(test)]
#[path = "gestures_tests.rs"]
mod tests;
