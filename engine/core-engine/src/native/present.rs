//! The scene rows of a field, a press and a presentation.
use super::*;

pub(in super::super) fn field(
    sides: &mut Sides,
    node: u32,
    margins: [f32; 2],
    site: Site,
    control: Option<&str>,
    source: &TextNode,
    linked: Option<NativeTables>,
) -> Result<(), String> {
    use exact_scene::{field_capitalization, field_content, field_keyboard, field_returnkey};
    let raw_ty = control.unwrap_or("text").to_ascii_lowercase();
    let is_textarea = source
        .properties
        .string(StringProperty::SemanticTag)
        .is_some_and(|tag| tag == "textarea");
    let ty = if is_textarea { "text" } else { raw_ty.as_str() };
    let special = matches!(ty, "email" | "url" | "password");
    let (keyboard, content, returnkey) = match ty {
        _ if is_textarea => ("text", "on", "enter"),
        "email" => ("email", "email", "done"),
        "password" => ("text", "current-password", "done"),
        "search" => ("search", "on", "search"),
        _ => (ty, "on", "done"),
    };
    let keyboard = field_keyboard(keyboard).or_else(|_| field_keyboard("text"))?;
    let [light, dark] = site.placeholder_colour.unwrap_or_default();
    let mut row = FieldHints {
        node,
        capitalization: field_capitalization(if special { "none" } else { "sentences" })?,
        keyboard,
        returnkey: field_returnkey(returnkey)?,
        content: field_content(content)?,
        correction_off: special.into(),
        search: u32::from(ty == "search"),
        secure: u32::from(ty == "password"),
        editor_events: u32::from((is_textarea || Site::SELECTION) && site.selection_change)
            | (u32::from(site.composition_end) << 1),
        content_sizing: u32::from(is_textarea && site.content_sizing),
        coloured: site.placeholder_colour.is_some().into(),
        light,
        dark,
        scroll_margin_top: margins[0],
        scroll_margin_bottom: margins[1],
        ..FieldHints::default()
    };
    if let Some(read) = linked.and_then(|rows| rows.field) {
        read(&source.properties, ty, &mut row)?;
    }
    let placeholder = source
        .properties
        .owned(StringProperty::Placeholder)
        .map_err(|e| format!("{e:?}"))?
        .unwrap_or_default();
    insert(sides, row, placeholder);
    Ok(())
}

pub(in super::super) fn press_feedback(
    sides: &mut Sides,
    node: u32,
    flags: u32,
    paint: Option<&PaintInputs<'_>>,
) {
    if flags & (exact_scene::flag::PRESSABLE | exact_scene::flag::EDITABLE) != 0 {
        if let Some(cue) = paint.map(|p| p.press_haptic).filter(|&cue| cue != 0) {
            side(sides, exact_scene::PressCue::new(node, cue));
        }
    }
}

/// The start, the end and the light and dark stops of a layer, as fractions of its box.
/// A radial layer starts at its centre and ends at the corner of the box its shape fills.
#[inline]
fn gradient_layer(
    fill: &exact_core_plan::paint::LinearFill,
    [w, h]: [f32; 2],
) -> ([f32; 4], [exact_scene::GradientRamp; 2]) {
    #[allow(unused_mut)]
    let mut line = exact_schema::gradient::line([w, h], fill.axis.map(f32::from_bits), fill.corner);
    #[cfg(exact_background_layers)]
    if let Some(shape) = fill.shape() {
        let [(x, y), radii] = shape.place([w, h], f32::hypot);
        // A shape without an area paints its last colour (CSS Images 3 §3.2.3).
        let (rx, ry) = match radii {
            (rx, ry) if rx > 0. && ry > 0. => (rx, ry),
            _ => (1e-3, 1e-3),
        };
        line = [(x, y), (x + rx, y + ry)];
    }
    let [(x, y), (u, v)] = line;
    let ramps = fill.ramps.each_ref().map(|stops| {
        let mut ramp = exact_scene::GradientRamp {
            count: stops.len() as u32,
            ..Default::default()
        };
        for (dest, [pos, c]) in ramp.stops.iter_mut().zip(stops.iter().copied()) {
            *dest = exact_scene::GradientStop::new(f32::from_bits(pos), c);
        }
        ramp
    });
    ([x / w, y / h, u / w, v / h], ramps)
}

pub(in super::super) fn present<const SELECT: u32>(
    core: &exact_core_plan::paint::Reader<'_>,
    sides: &mut Sides,
    [w, h]: [f32; 2],
    node: u32,
    kind: Kind,
    row: &TextNode,
    style: Option<&ComputedStyle>,
    paint: Option<&PaintInputs<'_>>,
    presentation: Presentation,
) -> Result<(), String> {
    if kind == Kind::Scroll {
        use exact_core_plan::lists::scroll_offset;
        let left = scroll_offset(&row.properties, PropId::ScrollLeft);
        let top = scroll_offset(&row.properties, PropId::ScrollTop);
        let axes = u32::from(left.is_some()) | (u32::from(top.is_some()) << 1);
        // Leave the first request pending until a window has rows to position.
        if axes != 0 && (!cfg!(exact_host_appkit) || core.list_total_count(row.id) != Some(0)) {
            let (x, y) = (left.unwrap_or_default(), top.unwrap_or_default());
            let request = axes + 3 * u32::from(presentation.smooth_scroll);
            side(sides, exact_scene::ScrollPosition::new(node, request, x, y));
        }
    }
    // A symbol-only button has no text run to carry its own foreground.
    if kind == Kind::Button {
        if let Some(l) = row.layout.filter(|l| l.text.colour()) {
            let [light, dark] = l.text.ink(l.color, l.dark);
            side(sides, exact_scene::TextColour::new(node, light, dark));
        }
    }
    if presentation.slop != [0.; 4] {
        let [top, right, bottom, left] = presentation.slop;
        side(
            sides,
            exact_scene::Slop::new(node, top, right, bottom, left),
        );
    }
    if let Some(enabled) = presentation.selection {
        side(sides, exact_scene::TextSelection::new(node, enabled.into()));
    }
    // AppKit has no gesture presenter. Its box keeps the authored transform.
    if !cfg!(exact_host_appkit)
        && (SELECT & exact_core_plan::CARRIED != 0 || presentation.depth != 0)
    {
        record_gesture(sides, node, row, style, paint, presentation);
    }
    if SELECT & exact_core_plan::STYLE_MASK != 0 && kind.flags() & exact_scene::flag::SCROLLS != 0 {
        if let Some(edge) = crate::carried::scroll_edge_row(node, paint) {
            side(sides, edge);
        }
    }
    if let Some(radius) = paint.and_then(|p| p.foreground_blur) {
        side(sides, exact_scene::ForegroundBlur::new(node, radius));
    }
    if let Some(fill) = paint.and_then(|p| p.gradient.as_ref()) {
        if w > 0. && h > 0. {
            let ([x, y, u, v], [light, dark]) = gradient_layer(fill, [w, h]);
            #[cfg_attr(not(exact_background_layers), allow(unused_mut))]
            let mut row = exact_scene::LinearGradient::new(node, x, y, u, v, light, dark);
            #[cfg(exact_background_layers)]
            {
                let above = fill.above();
                row.radial = u32::from(fill.shape().is_some());
                row.above_count = above.len() as u32;
                for (i, (dest, fill)) in row.above.iter_mut().zip(above).enumerate() {
                    let ([x, y, u, v], [light, dark]) = gradient_layer(fill, [w, h]);
                    *dest = exact_scene::GradientLayer::new(x, y, u, v, light, dark);
                    row.radial |= u32::from(fill.shape().is_some()) << (i + 1);
                }
            }
            side(sides, row);
        }
    }
    if let Some((shadow, wire)) = crate::carried::box_shadow_row(node, row, paint) {
        insert(sides, shadow, wire);
    }
    if presentation.depth != 0 || !sides.gestures.contains_key(&u64::from(node)) {
        if let Some(tr) = crate::carried::transform_row(node, paint, presentation) {
            side(sides, tr);
        }
    }
    if let Some(press) = crate::carried::press_feedback_row(node, paint) {
        side(sides, press);
    }
    if let Some((animation, wire)) = crate::carried::keyframe_anim_row(node, paint)? {
        insert(sides, animation, wire);
    }
    Ok(())
}
