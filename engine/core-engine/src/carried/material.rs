use super::*;

/// Carried material / Liquid Glass backdrop state (`LLP 1053.000`).
#[cfg(exact_native)]
pub(in super::super) fn material_row_in(
    node: u32,
    set: Option<&dyn Set>,
    computed_style: Option<&exact_core::style_ir::ComputedStyle>,
    glass_tint: Option<[u32; 2]>,
) -> Option<exact_scene::Material> {
    use exact_core::style_ir::{Display, FlexDirection};
    let set = set?;
    let mut row = exact_scene::Material {
        node,
        material: style_index(
            Some(set),
            PropId::BackgroundMaterial,
            exact_schema::MATERIALS,
        ),
        ..Default::default()
    };
    let resolve_auto_gap = |style: &exact_core::style_ir::ComputedStyle| {
        let gap_px = |raw| spacing(raw).unwrap_or_default().clamp(0.0, 10000.0);
        match (style.display.blockified(), style.flex_direction) {
            (Display::Flex, FlexDirection::Row | FlexDirection::RowReverse) => gap_px(style.gap[1]),
            (Display::Flex, _) => gap_px(style.gap[0]),
            (Display::Grid, _) => gap_px(style.gap[0]).min(gap_px(style.gap[1])),
            _ => 0.0,
        }
    };
    if let Some(value) = number(set, PropId::GlassGroup) {
        (row.group, row.group_spacing) = if value == -1.0 {
            (1, computed_style.map_or(0., resolve_auto_gap))
        } else {
            (2, (value as f32).clamp(0.0, 10000.0))
        };
    }
    // `progressive-blur` (37) reads the authored radius; unset uses 16 pt, and zero or less draws no blur.
    if row.material == 37 {
        row.blur_radius = match set.get(PropId::ProgressiveBlurRadius as u16) {
            Some(Value::Float(bits)) => {
                let v = f64::from_bits(*bits);
                if v.is_finite() {
                    (v as f32).clamp(0.0, 100.0)
                } else {
                    16.0
                }
            }
            Some(Value::Int(v)) => (*v as f32).clamp(0.0, 100.0),
            _ => 16.0,
        };
    }
    // Only glass (21) and glass-clear (22) honor tint and interaction.
    if matches!(row.material, 21 | 22) {
        if let Some(Value::Bool(enabled)) = set.get(PropId::GlassInteractive as u16) {
            row.interactive = 1 + u32::from(*enabled);
        }
        if let Some([light, dark]) = glass_tint {
            row.tinted = 1;
            row.tint_light = light;
            row.tint_dark = dark;
        }
    }
    (row.material != 0 || row.group != 0).then_some(row)
}

/// Platform-native button face overrides (`Table::ButtonFace`, `LLP 1069.011.001`).
/// Emits a row only when at least one non-default authored override is active.
#[cfg(exact_native)]
pub(in super::super) fn button_face_row(
    node: u32,
    set: Option<&dyn Set>,
    computed_style: Option<&exact_core::style_ir::ComputedStyle>,
    padding: [Option<f32>; 4],
    caption_style: Option<&exact_core::style_ir::ComputedStyle>,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
    symbol_after_text: bool,
) -> Option<exact_scene::ButtonFace> {
    use exact_core::style_ir::{FlexDirection, StylePropId as P};
    let mut face = exact_scene::ButtonFace::default();
    #[cfg(any(not(exact_core_product), exact_destructive_button))]
    if matches!(
        set.and_then(|s| s.get(PropId::Destructive as u16)),
        Some(Value::Bool(true))
    ) {
        face.flags |= 1 << 7;
    }
    [face.style, face.control_size] = computed_style.map_or([0, 0], |s| s.button_configuration());
    if face.style == 0 {
        face.style = style_index(set, PropId::ButtonStyle, exact_schema::BUTTON_STYLES);
    }
    face.image_placement = match (computed_style.map(|s| s.flex_direction), symbol_after_text) {
        (Some(FlexDirection::Column), false) | (Some(FlexDirection::ColumnReverse), true) => 3,
        (Some(FlexDirection::Column), true) | (Some(FlexDirection::ColumnReverse), false) => 4,
        (Some(FlexDirection::RowReverse), true) => 1,
        (Some(FlexDirection::RowReverse), false) | (_, true) => 2,
        _ => 0,
    };
    if let Some(s) = computed_style {
        let mut insets = [0.0; 4];
        for (i, prop) in [P::PAD_TOP, P::PAD_RIGHT, P::PAD_BOTTOM, P::PAD_LEFT]
            .into_iter()
            .enumerate()
        {
            if let Some(val) = padding[i].filter(|_| s.written(P::PADDING) || s.written(prop)) {
                insets[i] = val;
                face.flags |= 1 << i;
            }
        }
        [
            face.inset_top,
            face.inset_right,
            face.inset_bottom,
            face.inset_left,
        ] = insets;
        let (column, gap) = s.caption_axis();
        let prop = if column { P::ROW_GAP } else { P::COLUMN_GAP };
        if let Some(val) = spacing(gap).filter(|_| s.written(P::GAP) || s.written(prop)) {
            face.image_padding = val;
            face.flags |= 1 << 4;
        }
        // Face 6 carries an explicit radius, so the sixth named style uses 7.
        face.corner_style = match s.control_corner_style() {
            6 => 7,
            other => other,
        };
    }
    let styles = || computed_style.into_iter().chain(caption_style);
    if let Some(s) = styles().find(|s| s.written(P::TEXT_ALIGN)) {
        face.text_align = match s.text.alignment {
            5 => 1,
            6 => 2,
            1 => 3,
            3 => 4,
            2 => 5,
            _ => 0,
        };
    }
    face.line_break =
        exact_core::style_ir::ComputedStyle::title_line_break(caption_style, computed_style);
    face.title_scale =
        exact_core::style_ir::ComputedStyle::title_scale(caption_style, computed_style);
    if let Some(r) = paint
        .filter(|p| p.corners_written)
        .map(|p| p.corners[0][0])
        .filter(|&r| r.is_finite() && r >= 0.0)
    {
        face.corner_style = 6;
        face.corner_radius = r;
        face.flags |= 1 << 5;
    }
    if let Some([light, dark]) = paint
        .filter(|_| matches!(face.style, 9..=12))
        .and_then(|p| p.glass_tint)
        .filter(|&[l, d]| (l | d) & 255 != 0)
    {
        face.flags |= 1 << 6;
        face.tint_light = light;
        face.tint_dark = dark;
    }
    if face == exact_scene::ButtonFace::default() {
        return None;
    }
    face.node = node;
    Some(face)
}
