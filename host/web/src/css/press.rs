use super::{easing_css, num_into, translate_axis, Property, StyleId, StyleProps, TimingFunction};
use exact_kernel::style::relative::{LengthSpec, TranslateLength};
use exact_kernel::{StyleMask, Vec2};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Press rows and the CSS properties that time them (LLP 1061 D7).
pub const PRESS_ROWS: [(StyleId, Property); 6] = [
    (StyleId::PressBackgroundColor, Property::BackgroundColor),
    (StyleId::PressColor, Property::Color),
    (StyleId::PressOpacity, Property::Opacity),
    (StyleId::PressOpacityTo, Property::Opacity),
    (StyleId::PressTranslate, Property::Translate),
    (StyleId::PressScale, Property::Scale),
];

pub(super) fn write_timing(out: &mut String, style: &StyleProps, bound: StyleMask) {
    if !style.mask.union(style.written).has(StyleId::Transition) {
        return;
    }
    let rows = style.mask.union(bound);
    let mut properties = BTreeMap::new();
    let mut has_press = false;
    for (id, property) in PRESS_ROWS {
        if !rows.has(id)
            || (id == StyleId::PressScale && !bound.has(id) && !super::press_composes(style))
        {
            continue;
        }
        has_press = true;
        let Some(item) = style.transition.matching(property) else {
            continue;
        };
        let item = item.governing(property);
        if !item.starts() {
            continue;
        }
        let (duration, easing) = match item.timing {
            TimingFunction::Easing(easing) => (item.duration, easing),
            TimingFunction::Spring(config) => config.easing(),
        };
        properties.insert(
            property.css_name(),
            (duration * 1000.0, item.delay * 1000.0, easing_css(&easing)),
        );
    }
    // An empty map is a written transition that starts no press track.
    if has_press {
        let _ = write!(
            out,
            "--exact-press-timing:{};",
            serde_json::json!(properties)
        );
    }
}

pub(super) fn translate_lengths(style: &StyleProps, id: StyleId) -> Option<[TranslateLength; 2]> {
    debug_assert!(matches!(id, StyleId::Translate | StyleId::PressTranslate));
    if !style.mask.has(id) {
        return None;
    }
    match style.relative.get_spec(id)? {
        LengthSpec::Translate(axes) => Some(*axes),
        _ => None,
    }
}

pub(super) fn translate_axes(
    style: &StyleProps,
    id: StyleId,
    fallback: Vec2,
) -> [TranslateLength; 2] {
    translate_lengths(style, id).unwrap_or([
        TranslateLength::Points(fallback.x),
        TranslateLength::Points(fallback.y),
    ])
}

pub(super) fn authored_translate_axis(out: &mut String, length: TranslateLength, pct: f32) {
    match length {
        TranslateLength::Points(px) => translate_axis(out, px, pct),
        TranslateLength::Viewport(unit, n) => {
            debug_assert!(!unit.is_container() && n.is_finite() && pct.is_finite());
            if pct != 0.0 {
                out.push_str("calc(");
            }
            num_into(out, n);
            out.push_str(unit.name());
            if pct != 0.0 {
                out.push_str(" + ");
                num_into(out, pct);
                out.push_str("%)");
            }
        }
    }
}

pub(super) fn write_translate_axes(out: &mut String, style: &StyleProps) {
    let [tx, ty] = translate_axes(style, StyleId::Translate, style.translate);
    for (axis, length, pct) in [
        ("x", tx, style.translate_percent.x),
        ("y", ty, style.translate_percent.y),
        ("z", TranslateLength::Points(style.translate_z), 0.0),
    ] {
        let _ = write!(out, "--exact-translate-{axis}:");
        authored_translate_axis(out, length, pct);
        out.push(';');
    }
}
