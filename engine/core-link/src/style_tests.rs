use super::*;

#[test]
fn grouped_symbol_metrics_follow_the_apple_host_and_fixed_theme() {
    use exact_kernel_style::{style::roles, StyleId};
    use exact_plan::{builder::PlanBuilder, BindingKind, Code};
    let binding = BindingsRow {
        kind: BindingKind::Style,
        id: StyleId::TextColor as u16,
        expr: Code { offset: 0, len: 0 },
        written: false,
    };
    let plan = PlanBuilder::new(0, 0).finish().unwrap();
    let mut override_plan = PlanBuilder::new(0, 0);
    override_plan.theme_token("brand.ink", "AccentColor", "#123456", 0, &[]);
    let themed = override_plan.finish().unwrap();
    let ink = |decl| match decl {
        Some(Declaration::Set(v)) => v,
        _ => panic!("expected a symbol colour"),
    };
    let label = ink(ios_literal(&plan, &binding, &Value::str("-exact-label")));
    for name in [
        "-exact-grouped-symbol-tint",
        "-exact-grouped-checkmark-tint",
    ] {
        let value = Value::str(name);
        let ios = |p| ink(metric_literal_colours(p, &binding, &value, Column::Web));
        assert_eq!(
            ios(&plan),
            StyleValue::ColorRole(roles::role("AccentColor").unwrap() + 1)
        );
        assert_eq!(ios(&themed), StyleValue::ColorPair([0x123456ff; 2]));
        assert_eq!(
            ink(appkit_metric(&plan, &binding, &value, Column::Web)),
            label
        );
    }
}

#[test]
fn lower_rem_and_em_match_property_sign_and_acceptance_rules() {
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    use exact_kernel_style::{style::relative::Unit, StyleId, StyleProps};

    let lower_relative = |p: P, k: StyleId, unit: Unit, n: f32| {
        let mut patch = StyleProps::default();
        patch.mask.set(k);
        patch.relative.put(k, Some((unit, n)));
        box_values::lower(p, k, &patch, &Value::str(""))
    };

    for (p, k) in [
        (P::WIDTH, StyleId::Width),
        (P::HEIGHT, StyleId::Height),
        (P::MIN_WIDTH, StyleId::MinWidth),
        (P::MAX_HEIGHT, StyleId::MaxHeight),
        (P::FLEX_BASIS, StyleId::FlexBasis),
        (P::PAD_LEFT, StyleId::PaddingLeft),
        (P::PAD_INLINE_END, StyleId::PaddingInlineEnd),
        (P::ROW_GAP, StyleId::RowGap),
        (P::COLUMN_GAP, StyleId::ColumnGap),
        (P::SCROLL_PADDING[0], StyleId::ScrollPaddingTop),
    ] {
        assert_eq!(
            lower_relative(p, k, Unit::Rem, 2.5),
            Some(V::Rem(2.5f32.to_bits())),
            "{p:?}"
        );
        assert_eq!(
            lower_relative(p, k, Unit::Rem, 0.0),
            Some(V::Rem(0.0f32.to_bits())),
            "{p:?}"
        );
        assert_eq!(
            lower_relative(p, k, Unit::Em, 1.25),
            Some(V::Em(1.25f32.to_bits())),
            "{p:?}"
        );
        for bad in [-0.25f32, -1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(lower_relative(p, k, Unit::Rem, bad), None, "{p:?} {bad}");
            assert_eq!(lower_relative(p, k, Unit::Em, bad), None, "{p:?} {bad}");
        }
    }

    for (p, k) in [
        (P::MARGIN_TOP, StyleId::MarginTop),
        (P::TOP, StyleId::Top),
        (P::LEFT, StyleId::Left),
        (P::MARGIN_INLINE_START, StyleId::MarginInlineStart),
        (P::INSET_INLINE_END, StyleId::InsetInlineEnd),
        (P::SCROLL_MARGIN[0], StyleId::ScrollMarginTop),
    ] {
        for n in [-0.25f32, 0.0, 1.5] {
            assert_eq!(
                lower_relative(p, k, Unit::Rem, n),
                Some(V::Rem(n.to_bits())),
                "{p:?} {n}"
            );
            assert_eq!(
                lower_relative(p, k, Unit::Em, n),
                Some(V::Em(n.to_bits())),
                "{p:?} {n}"
            );
        }
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(lower_relative(p, k, Unit::Rem, bad), None, "{p:?} {bad}");
            assert_eq!(lower_relative(p, k, Unit::Em, bad), None, "{p:?} {bad}");
        }
    }

    assert_eq!(
        lower_relative(
            P::BORDER_WIDTH_TOP,
            StyleId::BorderWidthTop,
            Unit::Rem,
            0.25
        ),
        None
    );
    assert_eq!(
        lower_relative(P::BORDER_WIDTH_TOP, StyleId::BorderWidthTop, Unit::Em, 0.25),
        None
    );
    assert_eq!(
        lower_relative(
            P::BORDER_WIDTH_TOP,
            StyleId::BorderWidthTop,
            Unit::Hairline,
            1.0
        ),
        Some(V::Hairline)
    );
}

#[test]
fn oklch_forma_tokens_keep_both_inks_and_alpha() {
    use super::super::paint::{PaintOp, ShadowColour, Tint, VectorColor};
    use exact_plan::{builder::PlanBuilder, BindingKind, Code};

    let mut builder = PlanBuilder::new(0, 0);
    let css = "light-dark(oklch(0.7 0.1 200 / 50%), oklch(0 0 0))";
    builder.theme_token("divider", "", css, 0, &[]);
    let plan = builder.finish().unwrap();
    let parse = |id: StyleId, text: &str| {
        let b = BindingsRow {
            kind: BindingKind::Style,
            id: id as u16,
            expr: Code { offset: 0, len: 0 },
            written: true,
        };
        ios_literal(&plan, &b, &Value::str(text)).unwrap_or_else(|| panic!("{id:?}: {text}"))
    };
    let pair = [0x40b1_b780, 0x0000_00ff];
    for (id, expected) in [
        (StyleId::BackgroundColor, PaintOp::background(pair)),
        (StyleId::Fill, PaintOp::fill(VectorColor::Pair(pair))),
        (StyleId::Stroke, PaintOp::stroke(VectorColor::Pair(pair))),
        (StyleId::TintColor, PaintOp::tint(Tint::Pair(pair))),
    ] {
        assert_eq!(parse(id, "divider"), Declaration::Paint(expected));
    }
    assert_eq!(
        parse(StyleId::TextColor, "divider"),
        Declaration::Set(StyleValue::ColorPair(pair))
    );
    assert_eq!(
        parse(StyleId::PlaceholderColor, "divider"),
        Declaration::PlaceholderColour(pair)
    );
    assert_eq!(
        parse(StyleId::SymbolPalette, "divider"),
        Declaration::Palette(vec![[pair[0], pair[1], 0]].into())
    );
    let Declaration::Shadows(list) = parse(StyleId::BoxShadow, "0 0 0 1px divider") else {
        panic!("missing shadow")
    };
    assert_eq!(list.layers()[0].colour, ShadowColour::Pair(pair));
    let Declaration::Gradient(Some(gradient)) = parse(
        StyleId::BackgroundImage,
        "linear-gradient(transparent, divider)",
    ) else {
        panic!("missing gradient")
    };
    for (ramp, ink) in gradient.ramps.iter().zip(pair) {
        assert_eq!(ramp.last(), Some(&[1f32.to_bits(), ink]));
        assert_eq!(ramp[0][1] & 255, 0);
    }
}

#[test]
fn wide_gradient_keeps_interior_colours_and_hard_stops() {
    let parse =
        |css| paint_values::gradient(&exact_kernel_style::gradient::BackgroundImage::parse(css)?);
    let css = "linear-gradient(oklch(0 0 0), white 19%, red 50%, blue 50%, black)";
    let g = parse(css).unwrap().unwrap();
    let max = exact_scene::GradientRamp::default().stops.len();
    for ramp in &g.ramps {
        assert!(ramp.len() <= max);
        assert_eq!(ramp.first(), Some(&[0, 0xff]));
        assert_eq!(ramp.last(), Some(&[1f32.to_bits(), 0xff]));
        assert!(ramp.contains(&[0.19f32.to_bits(), 0xffffffff]), "{ramp:?}");
        let mid = 0.5f32.to_bits();
        assert!(ramp
            .windows(2)
            .any(|w| w == [[mid, 0xff0000ff], [mid, 0x0000ffff]]));
    }
    let overflow = format!("linear-gradient({}oklch(1 0 0))", "red, ".repeat(max));
    assert!(parse(&overflow).is_none());
    // Each transparent stop needs the hidden RGB of both neighbours.
    let splits = format!(
        "linear-gradient({}oklch(1 0 0))",
        "red, transparent, blue, ".repeat(4)
    );
    assert!(parse(&splits).is_none());
}

#[test]
fn filter_drop_shadow_and_text_shadow_lower_to_drop_shadows() {
    use exact_kernel_style::StyleId;
    use exact_plan::{builder::PlanBuilder, BindingKind, Code};
    let plan = PlanBuilder::new(0, 0).finish().unwrap();
    let bind = |id: StyleId| BindingsRow {
        kind: BindingKind::Style,
        id: id as u16,
        expr: Code { offset: 0, len: 0 },
        written: false,
    };
    match ios_literal(
        &plan,
        &bind(StyleId::Filter),
        &Value::str("drop-shadow(0 1px 2px rgb(0 0 0 / 0.55))"),
    ) {
        Some(Declaration::Shadows(list)) => {
            assert_eq!(list.layers().len(), 1);
            assert!(list.layers()[0].drop && !list.layers()[0].inset);
            assert_eq!(f32::from_bits(list.layers()[0].geometry[2]), 2.);
        }
        other => panic!("filter drop-shadow must lower to drop Shadows, got {other:?}"),
    }
    match ios_literal(
        &plan,
        &bind(StyleId::TextShadow),
        &Value::str("0 1px 3px rgb(0 0 0 / 0.6)"),
    ) {
        Some(Declaration::Shadows(list)) => {
            assert_eq!(list.layers().len(), 1);
            assert!(list.layers()[0].drop && !list.layers()[0].inset);
            assert_eq!(f32::from_bits(list.layers()[0].geometry[2]), 1.5);
        }
        other => panic!("text-shadow must lower to drop Shadows, got {other:?}"),
    }
}
