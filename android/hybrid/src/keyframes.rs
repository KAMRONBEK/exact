//! CSS keyframes on the engine that plays the canvas's transitions (LLP 1055 D5).
use exact_motion::animation::Keyframe;
use exact_motion::{
    Animation, Direction, Easing, FillMode, Keyframes, LinearStop, Property, Value,
};
#[cfg(not(all(test, not(exact_core_product), not(exact_box_transforms))))]
pub(crate) use exact_scene::motion as wire;
#[cfg(all(test, not(exact_core_product), not(exact_box_transforms)))]
pub(crate) use exact_scene::motion::with_lists as wire;
use wire::{WireAnim, WireEasing, WireStop};

fn easing(wire: &WireEasing) -> Easing {
    match wire {
        &WireEasing::Steps { count, position } => Easing::Steps {
            count,
            position: exact_motion::StepPosition::from_wire(position)
                .expect("validated step position"),
        },
        WireEasing::Linear => Easing::Linear,
        WireEasing::Ease => Easing::Ease,
        WireEasing::EaseIn => Easing::EaseIn,
        WireEasing::EaseOut => Easing::EaseOut,
        WireEasing::EaseInOut => Easing::EaseInOut,
        &WireEasing::CubicBezier { x1, y1, x2, y2 } => {
            let [x1, y1, x2, y2] = [x1, y1, x2, y2].map(f64::from);
            Easing::CubicBezier { x1, y1, x2, y2 }
        }
        WireEasing::PiecewiseLinear(stops) => {
            let stop = |&(input, output): &(f32, f32)| LinearStop {
                input: input.into(),
                output: output.into(),
            };
            Easing::PiecewiseLinear(stops.iter().map(stop).collect())
        }
    }
}

fn colour([r, g, b, a]: [u8; 4]) -> Value {
    Value::rgba8(r, g, b, a)
}

/// The delta has already chosen the background of the box's colour scheme.
fn keyframe(stop: &WireStop) -> Keyframe {
    let four = |v: [f32; 4]| {
        let [x, y, z, w] = v.map(f64::from);
        Value::four(x, y, z, w)
    };
    let values = [
        (
            Property::Opacity,
            stop.opacity.map(|v| four([v, 0., 0., 0.])),
        ),
        (Property::Translate, stop.translate.map(four)),
        (
            Property::Scale,
            stop.scale.map(|[x, y]| four([x, y, 0., 0.])),
        ),
        (Property::Rotate, stop.rotate.map(|v| four([v, 0., 0., 0.]))),
        (
            Property::BackgroundColor,
            (stop.background).map(|[rgba, _]| colour(rgba.to_be_bytes())),
        ),
    ];
    Keyframe {
        offset: stop.offset.into(),
        easing: stop.easing.as_ref().map(easing),
        values: (values.into_iter())
            .filter_map(|(property, value)| Some((property, value?)))
            .collect(),
        dark: Vec::new(),
        transform: None,
    }
}

pub(crate) fn animation(wire: &WireAnim) -> Animation {
    Animation {
        name: wire.name.clone(),
        duration: f64::from(wire.duration_ms) / 1000.,
        delay: f64::from(wire.delay_ms) / 1000.,
        easing: easing(&wire.easing),
        iterations: match wire.infinite {
            true => f64::INFINITY,
            false => wire.iterations.into(),
        },
        direction: Direction::from_wire(wire.direction).unwrap_or(Direction::Normal),
        fill: FillMode::from_wire(wire.fill_mode).unwrap_or(FillMode::None),
        paused: wire.paused,
        keyframes: Keyframes(wire.stops.iter().map(keyframe).collect()),
    }
}

/// Samples already include continuous easing. Only a step needs the clock to
/// select a level, with the same phase and direction as the other properties.
#[cfg(any(test, all(exact_box_transforms, exact_android_keyframes)))]
pub(crate) struct ListTrack {
    pub index: usize,
    stops: u32,
    samples: Vec<[f32; 7]>,
}

#[cfg(any(test, all(exact_box_transforms, exact_android_keyframes)))]
impl ListTrack {
    pub fn sample(&self, animation: &Animation, time: f64) -> Option<[f64; 6]> {
        let (progress, before) = animation.directed(time)?;
        let (mut start, mut end, mut curve) = (0., 1., &animation.easing);
        for (i, frame) in animation.keyframes.0.iter().enumerate() {
            if self.stops & (1 << i) == 0 {
                continue;
            }
            if frame.offset > progress || frame.offset == 1. {
                end = frame.offset;
                break;
            }
            start = frame.offset;
            curve = frame.easing.as_ref().unwrap_or(&animation.easing);
        }
        let t = if matches!(curve, Easing::Steps { .. }) {
            let span = end - start;
            start + span * curve.progress_from((progress - start) / span, before)
        } else {
            progress
        } as f32;
        let hi = self
            .samples
            .partition_point(|s| s[0] < t)
            .clamp(1, self.samples.len() - 1);
        let (a, b) = (&self.samples[hi - 1], &self.samples[hi]);
        let fraction = f64::from(t - a[0]) / f64::from(b[0] - a[0]);
        Some(std::array::from_fn(|i| {
            let (x, y) = (f64::from(a[i + 1]), f64::from(b[i + 1]));
            x + (y - x) * fraction
        }))
    }
}

/// The drag that a box's keyframes follow, over a range in dp.
#[cfg(any(test, exact_android_drag_timelines))]
#[derive(Clone, Copy)]
pub(crate) struct Follow {
    /// The node whose gesture moves it. Without one the keyframes have no effect.
    pub source: Option<u64>,
    pub horizontal: bool,
    pub knee: bool,
    pub range: [f64; 2],
}

/// The canvas prefixes a timed list with its session start and current age in milliseconds.
#[cfg(any(test, exact_android_animation_start))]
pub(crate) fn split_start(wire: &str) -> Option<(Option<(i32, i32)>, &str)> {
    let Some(row) = wire.strip_prefix('@') else {
        return Some((None, wire));
    };
    let (start, rest) = row.split_once(':')?;
    let (age, wire) = rest.split_once(':')?;
    Some((Some((start.parse().ok()?, age.parse().ok()?)), wire))
}

#[cfg(any(test, exact_android_keyframes))]
impl crate::gestures::HybridGestureSession {
    /// Play the entry list of an `EXKA` row, or stop at an empty one. An animation that was already
    /// playing under its name goes on. With animations off, a list that ends is over at once and an
    /// endless one never starts. What a drag moves still follows the finger. Returns whether the
    /// list follows a drag, or `None` for a wire or a list that is not valid.
    pub fn play_keyframes(&mut self, node: u64, wire: &str, now: f64, still: bool) -> Option<bool> {
        #[cfg(any(test, exact_android_animation_start))]
        let (start, wire) = split_start(wire)?;
        let motion = if wire.is_empty() {
            None
        } else {
            Some(wire::decode_base64_wire(wire).ok()?)
        };
        #[cfg(any(test, exact_android_drag_timelines))]
        let follows = {
            let follow = motion
                .as_ref()
                .and_then(|m| m.timeline.as_ref())
                .filter(|t| t.consumer != 0)
                .map(|t| Follow {
                    source: (t.source != 0 && matches!(t.percent_mask, 0 | wire::KNEE_MASK))
                        .then_some(t.source.into()),
                    knee: t.percent_mask == wire::KNEE_MASK,
                    horizontal: t.horizontal,
                    range: t.range.map(f64::from),
                });
            self.follow(node, follow);
            follow.is_some()
        };
        #[cfg(not(any(test, exact_android_drag_timelines)))]
        let follows = false;
        let mut list = exact_motion::Animations::NONE;
        #[cfg(any(test, exact_box_transforms))]
        let mut tracks = Vec::new();
        for entry in motion.into_iter().flat_map(|m| m.enter) {
            let mut anim = animation(&entry);
            if still && !follows {
                if !anim.end_time().is_finite() {
                    continue;
                }
                (anim.duration, anim.delay) = (0., 0.);
            }
            #[cfg(any(test, exact_box_transforms))]
            if !entry.transforms.is_empty() {
                tracks.push(ListTrack {
                    index: list.0.len(),
                    stops: entry.transform_stops,
                    samples: entry.transforms,
                });
            }
            list.0.push(anim);
        }
        self.set_animations(
            node,
            &list,
            now,
            #[cfg(any(test, exact_android_animation_start))]
            start.filter(|_| !still && !follows),
        )
        .then_some(())?;
        #[cfg(any(test, exact_box_transforms))]
        if tracks.is_empty() {
            self.lists.remove(&node);
        } else {
            self.lists.insert(node, tracks);
        }
        Some(follows)
    }

    /// The ARGB fill that a box with this resting one shows at the last sampled time.
    pub fn sample_fill(&mut self, node: u64, resting: u32) -> u32 {
        let base = colour(resting.rotate_left(8).to_be_bytes());
        match self.sample_over(node, Property::BackgroundColor, base) {
            Some(shown) if shown != base => u32::from_be_bytes(shown.to_rgba8()).rotate_right(8),
            _ => resting,
        }
    }
}

#[cfg(test)]
#[path = "keyframes_tests.rs"]
mod tests;
