//! The values of sliders, steppers and the other form controls.
use super::*;

/// An invalid authored value places the thumb at the nearest step to the midpoint.
#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
pub(in super::super) fn shown_range_value(
    min: f64,
    max: f64,
    step: Option<f64>,
    text: &str,
) -> f64 {
    let value = text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .unwrap_or(min + (max - min) / 2.0);
    sanitize_range_value(min, max, step, value)
}

#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
pub(in super::super) fn range_number(set: &dyn Set, id: PropId) -> Option<f64> {
    match set.get(id as u16)? {
        Value::Str(s) => s.with_str(|t| t.trim().parse::<f64>().ok().filter(|n| n.is_finite())),
        _ => number(set, id),
    }
}

/// Where a slider's fill starts, as a fraction of its track in 22 bits.
#[cfg(all(exact_native, any(not(exact_core_product), exact_slider_neutral)))]
fn neutral_flags(properties: &Properties, min: f64, max: f64) -> u32 {
    let neutral = (max > min)
        .then(|| range_number(properties.carried()?.as_ref(), PropId::NeutralValue))
        .flatten();
    neutral.map_or(0, |at| {
        let part = ((at - min) / (max - min)).clamp(0.0, 1.0);
        (1 << 9) | ((part * f64::from((1 << 22) - 1) + 0.5) as u32) << 10
    })
}

#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
pub(in super::super) fn range_bounds_from_props(
    properties: &Properties,
) -> (f64, f64, Option<f64>) {
    let Some(set) = properties.carried() else {
        return (0.0, 100.0, Some(1.0));
    };
    let num = |id: PropId| range_number(set.as_ref(), id);
    let min = num(PropId::Min).unwrap_or(0.0);
    let max = num(PropId::Max).unwrap_or(100.0).max(min);
    let is_any = column_text(set.as_ref(), PropId::Step)
        .is_some_and(|s| s.with_str(|t| t.trim().eq_ignore_ascii_case("any")));
    let step = (!is_any).then(|| num(PropId::Step).filter(|n| *n > 0.0).unwrap_or(1.0));
    (min, max, step)
}

/// Sanitize a range value using the HTML `input type="range"` algorithm (`kernel/style/src/control.rs`).
#[cfg(any(not(exact_core_product), exact_native, feature = "form-controls"))]
pub(in super::super) fn sanitize_range_value(
    min: f64,
    max: f64,
    step: Option<f64>,
    value: f64,
) -> f64 {
    let clamped = value.clamp(min, max);
    let Some(step) = step else {
        return clamped;
    };
    #[cfg(not(exact_core_no_std))]
    let (floor, round) = (f64::floor, f64::round);
    #[cfg(exact_core_no_std)]
    let (floor, round) = (libm::floor, libm::round);
    let tidy = |x: f64| round(x * 1e9) / 1e9;
    // Subtracting a nonzero minimum can put a decimal tie just below half a step.
    // Limit the correction to a small fraction of one step even at very large offsets.
    let ticks = (clamped - min) / step;
    let error = f64::EPSILON * (clamped.abs().max(min.abs()) / step + ticks);
    let mut snapped = min + floor(ticks + 0.5 + error.min(1e-7)) * step;
    if snapped > max && (tidy(snapped) != max || tidy(min) != min || tidy(step) != step) {
        snapped -= step;
    }
    tidy(snapped).clamp(min, max)
}

/// A native slider divides by `max - min` in `f32`. Keep each bound within half the range of
/// `f32`, so that the difference is finite too.
#[cfg(exact_native)]
pub(in super::super) fn scene_number(value: f64) -> f32 {
    const LIMIT: f64 = f32::MAX as f64 / 2.0;
    value.clamp(-LIMIT, LIMIT) as f32
}

/// Keep the step grid anchored at the track minimum. An inverted pair disables selection.
#[cfg(all(exact_native, exact_slider_limits))]
pub(in super::super) fn slider_limits(properties: &Properties) -> Option<(f64, f64)> {
    let set = properties.carried()?;
    let low = range_number(set.as_ref(), PropId::EnabledMin);
    let high = range_number(set.as_ref(), PropId::EnabledMax);
    if low.is_none() && high.is_none() {
        return None;
    }
    let (min, max, step) = range_bounds_from_props(properties);
    let low = low.unwrap_or(min).max(min);
    let high = high.unwrap_or(max).min(max);
    let snap = |x| sanitize_range_value(min, max, step, x);
    let first = snap(low);
    let last = snap(high);
    let stride = step.unwrap_or(0.);
    let first = if first < low {
        snap(first + stride)
    } else {
        first
    };
    let last = if last > high {
        snap(last - stride)
    } else {
        last
    };
    if first < low || last > high || first > last {
        return Some((1., 0.));
    }
    Some((first, last))
}

/// Shared form-control row and authored state for native controls
/// (`LLP 1258.001` D1, `P11`). Emits nothing for unpresented `Radio`.
#[cfg(exact_native)]
pub(in super::super) fn form_control_row(
    node: u32,
    kind: exact_scene::Kind,
    properties: &Properties,
    authored_state: &mut (u32, u32),
) -> Option<exact_scene::FormControl> {
    use exact_scene::{FormControl, Kind};
    match kind {
        Kind::Select if crate::native::search_control(properties.carried().as_deref()) => {
            let multiple = cfg!(any(not(exact_core_product), exact_search_tokens))
                && properties.flag(PropId::Multiple as u16) == Some(true);
            if multiple {
                // The field presents the tokens. Its sibling is only their event target.
                authored_state.0 |= exact_scene::state::HIDDEN;
            }
            let flags = (1 << 8) | (u32::from(multiple) << 5);
            Some(FormControl::new(node, flags, 0., 0., 0., 0.))
        }
        #[cfg(any(not(exact_core_product), exact_search_tokens))]
        Kind::Text if properties.flag(PropId::Checked as u16) == Some(true) => {
            authored_state.0 |= exact_scene::state::CHECKED;
            None
        }
        #[cfg(any(not(exact_core_product), exact_select_wheel))]
        Kind::Select if properties.flag(PropId::SelectWheel as u16) == Some(true) => {
            Some(FormControl::new(node, 1 << 10, 0., 0., 0., 0.))
        }
        #[cfg(any(not(exact_core_product), exact_select_push))]
        Kind::Select
            if properties
                .carried()
                .is_some_and(|c| c.get(PropId::NavigationPresentation as u16).is_some()) =>
        {
            Some(FormControl::new(node, 1 << 9, 0., 0., 0., 0.))
        }
        #[cfg(any(not(exact_core_product), exact_color_input))]
        Kind::Color if crate::input::controls::color_alpha(properties) => Some(FormControl::new(
            node,
            FormControl::COLOR_ALPHA,
            0.,
            0.,
            0.,
            0.,
        )),
        Kind::Checkbox | Kind::Switch => {
            let crate::forms::FormState::Toggle { checked, mixed } =
                crate::forms::FormState::read(kind, properties)?
            else {
                return None;
            };
            if checked {
                authored_state.0 |= exact_scene::state::CHECKED;
            }
            let flags = u32::from(checked) | (u32::from(mixed) << 1);
            Some(FormControl::new(node, flags, 0.0, 0.0, 1.0, 1.0))
        }
        #[cfg(any(not(exact_core_product), exact_file_input))]
        Kind::File => {
            let m = u32::from(properties.flag(PropId::Multiple as u16) == Some(true));
            let flags = m << 5;
            #[cfg(any(not(exact_core_product), exact_file_folders))]
            let flags = flags
                | (u32::from(properties.flag(PropId::Webkitdirectory as u16) == Some(true)) << 9);
            Some(FormControl::new(node, flags, 0., 0., 0., 0.))
        }
        #[cfg(any(not(exact_core_product), exact_date_input))]
        Kind::Date | Kind::Time | Kind::DateTimeLocal => {
            use crate::input::controls::{bounds_row, limit};
            let set = properties.carried()?;
            let bounds = bounds_row(node, kind, |id| limit(kind, set.as_ref(), id));
            #[cfg(any(not(exact_core_product), exact_multiple_dates))]
            if kind == Kind::Date && properties.flag(PropId::Multiple as u16) == Some(true) {
                let mut row = bounds.unwrap_or_else(|| FormControl::new(node, 0, 0., 0., 0., 0.));
                row.flags |= 1 << 6;
                return Some(row);
            }
            #[cfg(exact_suggestions)]
            if kind == Kind::Date
                && matches!(set.get(PropId::ListOnly as u16), Some(Value::Bool(true)))
            {
                let mut row = bounds.unwrap_or_else(|| FormControl::new(node, 0, 0., 0., 0., 0.));
                row.flags |= 1 << 5;
                return Some(row);
            }
            bounds
        }
        Kind::Range | Kind::Stepper => {
            let crate::forms::FormState::Range {
                value,
                min,
                max,
                step,
            } = crate::forms::FormState::read(kind, properties)?
            else {
                return None;
            };
            range_position(value, min, max, authored_state);
            let flags = 1 << 2;
            #[cfg(any(not(exact_core_product), exact_slider_thumbless))]
            let flags = flags
                | (u32::from(properties.flag(PropId::SliderThumbless as u16) == Some(true)) << 3);
            #[cfg(any(not(exact_core_product), exact_slider_neutral))]
            let flags = flags | neutral_flags(properties, min, max);
            Some(FormControl::new(
                node,
                flags,
                scene_number(value),
                scene_number(min),
                scene_number(max),
                scene_number(step.unwrap_or(0.0)),
            ))
        }
        _ => None,
    }
}

#[cfg(any(exact_native, feature = "painted-range"))]
pub(in super::super) fn range_position(value: f64, min: f64, max: f64, state: &mut (u32, u32)) {
    let span = max - min;
    if span > 0.0 {
        state.0 |= exact_scene::state::VALUED;
        state.1 = (((value - min) / span).clamp(0.0, 1.0) * 1e6 + 0.5) as u32;
    }
}
