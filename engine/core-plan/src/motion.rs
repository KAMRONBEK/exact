//! Resolved keyframe animations shared across mounts of a declaring node (`#![no_std]`).
use alloc::borrow::Cow;
use alloc::boxed::Box;

/// Whether a relative `press_opacity` multiplier differs from the resting `1.0` default.
pub fn press_opacity_active(v: f32) -> bool {
    v.is_finite() && (v.clamp(0.0, 1.0) - 1.0).abs() > 1e-6
}

/// Whether a `press_scale` factor is positive and differs from the resting `1.0` default.
pub fn press_scale_active(v: f32) -> bool {
    v.is_finite() && v > 0.0 && (v - 1.0).abs() > 1e-6
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnimEasing {
    Linear,
    Ease,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// Binary32 control points `[x1, y1, x2, y2]`.
    CubicBezier([u32; 4]),
    /// Piecewise-linear `linear(...)` stops `[input_bits, output_bits]`.
    PiecewiseLinear(Box<[[u32; 2]]>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimStop {
    /// Binary32 offset in `[0.0, 1.0]`.
    pub offset: u32,
    pub easing: Option<AnimEasing>,
    /// Binary32 opacity in `[0.0, 1.0]`.
    pub opacity: Option<u32>,
    /// Binary32 `[tx_px, ty_px, tx_pct, ty_pct]`.
    pub translate: Option<[u32; 4]>,
    /// Binary32 uniform scale factor.
    pub scale: Option<u32>,
    /// Binary32 angle in degrees.
    pub rotate: Option<u32>,
    /// `[light_rgba, dark_rgba]` packed `0xRRGGBBAA`.
    pub background: Option<[u32; 2]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimEntry {
    pub name: Cow<'static, str>,
    /// Binary32 duration in milliseconds.
    pub duration_ms: u32,
    /// Binary32 delay in milliseconds.
    pub delay_ms: u32,
    /// Binary32 iteration count (`0.0` bits when `infinite == true`).
    pub iterations: u32,
    pub infinite: bool,
    pub paused: bool,
    /// `0=normal, 1=reverse, 2=alternate, 3=alternate-reverse`.
    pub direction: u8,
    /// `0=none, 1=forwards, 2=backwards, 3=both`.
    pub fill_mode: u8,
    pub easing: AnimEasing,
    pub stops: Box<[AnimStop]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimList {
    entries: Box<[AnimEntry]>,
    exit: bool,
}

impl AnimList {
    pub fn new(entries: Box<[AnimEntry]>, exit: bool) -> Self {
        Self { entries, exit }
    }

    pub fn entries(&self) -> &[AnimEntry] {
        &self.entries
    }

    pub fn is_exit(&self) -> bool {
        self.exit
    }
}

pub const IDENTITY_ROTATION: ([f32; 3], f32) = ([0., 0., 1.], 0.);

/// A zero angle establishes a stacking context (CSS Transforms 2).
/// A value of `none` removes that context and resets the gesture angle.
#[derive(Clone, Copy)]
pub enum Rotation {
    Clear,
    Axis([f32; 3], f32),
}

impl Rotation {
    pub fn transform(self) -> ([f32; 3], f32) {
        match self {
            Self::Clear => IDENTITY_ROTATION,
            Self::Axis(axis, angle) => (axis, angle),
        }
    }
}

/// Names index comma-separated tokens in the plan string pool from one.
/// Zero denotes `all` in a scope. Range ends keep their units until layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Timeline {
    Source(u32),
    Horizontal(bool),
    Scope(Box<[u32]>),
    Consumer(u32),
    Range([u32; 2], u8),
}

#[derive(Default)]
pub struct TimelineInputs<'a> {
    pub source: u32,
    pub horizontal: bool,
    pub scope: &'a [u32],
    pub consumer: u32,
    pub range: Option<([f32; 2], u8)>,
}

impl Timeline {
    pub(crate) fn field(&self) -> super::PaintField {
        use super::PaintField as F;
        match self {
            Self::Source(_) => F::ScrollTimelineName,
            Self::Horizontal(_) => F::ScrollTimelineAxis,
            Self::Scope(_) => F::TimelineScope,
            Self::Consumer(_) => F::AnimationTimeline,
            Self::Range(..) => F::AnimationRange,
        }
    }

    pub(super) fn apply<'a>(&'a self, out: &mut TimelineInputs<'a>) {
        match self {
            Self::Source(id) => out.source = *id,
            Self::Horizontal(x) => out.horizontal = *x,
            Self::Scope(ids) => out.scope = ids,
            Self::Consumer(id) => out.consumer = *id,
            Self::Range(edges, mask) => out.range = Some((edges.map(f32::from_bits), *mask)),
        }
    }
}

#[cfg(not(exact_core_no_std))]
fn convert_easing(e: &exact_motion::Easing) -> Option<AnimEasing> {
    use exact_motion::Easing;
    match e {
        Easing::Linear => Some(AnimEasing::Linear),
        Easing::Ease => Some(AnimEasing::Ease),
        Easing::EaseIn => Some(AnimEasing::EaseIn),
        Easing::EaseOut => Some(AnimEasing::EaseOut),
        Easing::EaseInOut => Some(AnimEasing::EaseInOut),
        Easing::CubicBezier { x1, y1, x2, y2 } => {
            let pts = [*x1 as f32, *y1 as f32, *x2 as f32, *y2 as f32];
            (pts.iter().all(|v| v.is_finite())
                && (0.0..=1.0).contains(&pts[0])
                && (0.0..=1.0).contains(&pts[2]))
            .then(|| AnimEasing::CubicBezier(pts.map(f32::to_bits)))
        }
        Easing::PiecewiseLinear(stops) => {
            if !(2..=exact_scene::motion::MAX_LINEAR_STOPS).contains(&stops.len()) {
                return None;
            }
            let mut out = Vec::with_capacity(stops.len());
            for stop in stops {
                let input = finite(stop.input)?;
                if !(0.0..=1.0).contains(&input) {
                    return None;
                }
                out.push([input.to_bits(), finite(stop.output)?.to_bits()]);
            }
            Some(AnimEasing::PiecewiseLinear(out.into_boxed_slice()))
        }
        Easing::Steps { .. } => None,
    }
}

#[cfg(not(exact_core_no_std))]
fn finite(value: f64) -> Option<f32> {
    let value = value as f32;
    value.is_finite().then_some(value)
}

#[cfg(not(exact_core_no_std))]
pub fn parse_keyframe_animation(
    plan: &exact_plan::Plan,
    is_exit: bool,
    value: &exact_plan::Value,
) -> Option<crate::Declaration> {
    use crate::Declaration;
    use exact_motion::{Animations, Keyframes, Property};
    use exact_plan::Value;

    if matches!(value, Value::Option(None)) {
        return Some(Declaration::EmptyAnim(is_exit));
    }
    let text = value.as_str()?.trim();
    if ["", "none", "unset", "initial"]
        .iter()
        .any(|k| text.eq_ignore_ascii_case(k))
    {
        return Some(Declaration::EmptyAnim(is_exit));
    }
    let parsed = Animations::parse(text).ok()?;
    if parsed.0.is_empty() {
        return Some(Declaration::EmptyAnim(is_exit));
    }
    if parsed.0.len() > exact_motion::MAX_ANIMATIONS {
        return None;
    }
    let mut entries = Vec::with_capacity(parsed.0.len());
    for mut anim in parsed.0 {
        if anim.name.len() > u16::MAX as usize {
            return None;
        }
        let row = plan
            .keyframes
            .iter()
            .rev()
            .find(|row| plan.str(row.name) == anim.name)?;
        let kf = Keyframes::parse(plan.str(row.css)).ok()?;
        if kf.0.len() > exact_motion::MAX_KEYFRAMES {
            return None;
        }
        anim.keyframes = kf;
        if is_exit && (anim.paused || !anim.end_time().is_finite()) {
            return None;
        }
        let direction = anim.direction as u8;
        let fill_mode = anim.fill as u8;
        if direction > 3 || fill_mode > 3 {
            return None;
        }
        let duration_ms = finite(anim.duration * 1000.)?;
        let delay_ms = finite(anim.delay * 1000.)?;
        let infinite = anim.iterations == f64::INFINITY;
        let iterations = if infinite {
            0.
        } else {
            finite(anim.iterations)?
        };
        // Reject negative values even when they round to negative zero.
        if anim.duration < 0. || anim.iterations < 0. {
            return None;
        }
        let easing = convert_easing(&anim.easing)?;
        let mut stops = Vec::with_capacity(anim.keyframes.0.len());
        let mut prev_offset = 0.0f32;
        for frame in anim.keyframes.0.iter() {
            let offset = frame.offset as f32;
            if !(prev_offset..=1.0).contains(&offset) {
                return None;
            }
            prev_offset = offset;
            let stop_easing = match &frame.easing {
                None => None,
                Some(e) => Some(convert_easing(e)?),
            };
            let mut stop = AnimStop {
                offset: offset.to_bits(),
                easing: stop_easing,
                opacity: None,
                translate: None,
                scale: None,
                rotate: None,
                background: None,
            };
            for (prop, val) in &frame.values {
                match prop {
                    Property::Opacity => {
                        stop.opacity = Some(finite(val.x)?.clamp(0., 1.).to_bits())
                    }
                    Property::Translate => {
                        let coords = [
                            finite(val.x)?,
                            finite(val.y)?,
                            finite(val.z)?,
                            finite(val.w)?,
                        ];
                        stop.translate = Some(coords.map(f32::to_bits));
                    }
                    Property::Scale if val.x == val.y => {
                        stop.scale = Some(finite(val.x)?.to_bits())
                    }
                    Property::Rotate => stop.rotate = Some(finite(val.x)?.to_bits()),
                    Property::BackgroundColor => {
                        let light = u32::from_be_bytes(val.to_rgba8());
                        let dark = frame
                            .dark
                            .iter()
                            .find(|(p, _)| *p == Property::BackgroundColor)
                            .map_or(light, |(_, dv)| u32::from_be_bytes(dv.to_rgba8()));
                        stop.background = Some([light, dark]);
                    }
                    _ => return None,
                }
            }
            stops.push(stop);
        }
        entries.push(AnimEntry {
            name: Cow::Owned(anim.name),
            duration_ms: duration_ms.to_bits(),
            delay_ms: delay_ms.to_bits(),
            iterations: iterations.to_bits(),
            infinite,
            paused: anim.paused,
            direction,
            fill_mode,
            easing,
            stops: stops.into_boxed_slice(),
        });
    }
    Some(Declaration::KeyframeAnims(AnimList::new(
        entries.into_boxed_slice(),
        is_exit,
    )))
}
