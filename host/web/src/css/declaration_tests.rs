use super::*;
use exact_kernel::StyleValue;

fn css(rows: &[(StyleId, StyleValue)], fonts: &[&str]) -> String {
    let mut style = StyleProps::default();
    for (id, value) in rows {
        style.set_dynamic(*id, value).unwrap();
    }
    let fonts: Vec<String> = fonts.iter().map(|f| f.to_string()).collect();
    css_text(&style, &fonts).0
}

#[test]
fn explicit_transition_none_covers_no_property_in_the_browser() {
    exact_kernel::style::link_all();
    assert_eq!(css(&[], &[]), "");
    assert_eq!(
        css(
            &[(StyleId::Transition, StyleValue::Text("none".into()))],
            &[]
        ),
        "transition:none;"
    );
}

/// LLP 1001 §6's balance; LLP 1104 D3's `::placeholder` colour; LLP
/// 1035.001 D11's `::backdrop` colour.
#[test]
fn balance_and_the_part_colours_are_written_for_the_browser() {
    let text = |id, v: &str| css(&[(id, StyleValue::Text(v.into()))], &[]);
    let wrap = text(StyleId::TextWrapStyle, "balance");
    assert_eq!(wrap, "text-wrap-style:balance;");
    let ink = text(StyleId::PlaceholderColor, "#00800080");
    assert_eq!(ink, "--exact-placeholder-color:rgba(0,128,0,0.5019608);");
    let dim = text(StyleId::BackdropColor, "#00000000");
    assert_eq!(dim, "--exact-backdrop-color:rgba(0,0,0,0);");
}

/// CSS Fonts 4 §6.12: `font-feature-settings` is written as CSS serializes it.
#[test]
fn font_feature_settings_are_their_css() {
    let value = StyleValue::Text("'cv05' 1,'tnum' on,'liga' off".into());
    assert_eq!(
        css(&[(StyleId::FontFeatureSettings, value)], &[]),
        r#"font-feature-settings:"cv05", "tnum", "liga" 0;"#
    );
}

#[test]
fn backdrop_filters_keep_order_and_identity_in_css() {
    exact_kernel::style::link_backdrop_filter();
    for value in [
        "none",
        "blur(0px)",
        "saturate(1)",
        "saturate(0)",
        "blur(12px) saturate(1.14)",
        "saturate(1.8) blur(4px)",
    ] {
        assert_eq!(
            css(
                &[(StyleId::BackdropFilter, StyleValue::Text(value.into()))],
                &[]
            ),
            format!("backdrop-filter:{value};")
        );
    }
}

#[test]
fn cursor_emits_the_css_keyword_including_explicit_auto_override() {
    for value in ["auto", "default", "crosshair"] {
        assert_eq!(
            css(&[(StyleId::Cursor, StyleValue::Text(value.into()))], &[]),
            format!("cursor:{value};")
        );
    }
}

/// The declarations `css_text` composes itself, as the `write!`-built
/// text had them, byte for byte.
#[test]
fn composed_declarations_keep_their_text() {
    exact_kernel::style::link_all();
    let cases = [
        css(
            &[(StyleId::FontFamily, StyleValue::Number(1.0))],
            &["x", "ui-monospace, monospace"],
        ),
        css(
            &[(
                StyleId::Transition,
                StyleValue::Text(
                    "opacity 250ms ease-in-out, all 0.5s cubic-bezier(0.4, 0, 0.2, 1) 100ms".into(),
                ),
            )],
            &[],
        ),
        css(&[(StyleId::LineClamp, StyleValue::Number(3.0))], &[]),
        // LLP 1077 D4: one row, CSS's list.
        css(
            &[(
                StyleId::BoxShadow,
                StyleValue::Text(
                    "0 2.5px 12px #11223359, inset 0 1px 0 2px light-dark(#00000080, #ffffff)"
                        .into(),
                ),
            )],
            &[],
        ),
        css(
            &[(StyleId::BoxShadow, StyleValue::Text("none".into()))],
            &[],
        ),
        css(
            &[(StyleId::TextTransform, StyleValue::Text("uppercase".into()))],
            &[],
        ),
        css(
            &[
                (
                    StyleId::FontVariantNumeric,
                    StyleValue::Text("tabular-nums".into()),
                ),
                (StyleId::WhiteSpace, StyleValue::Text("nowrap".into())),
            ],
            &[],
        ),
        css(
            &[(
                StyleId::FontVariantNumeric,
                StyleValue::Text("normal".into()),
            )],
            &[],
        ),
        css(
            &[(
                StyleId::FontVariantLigatures,
                StyleValue::Text("none".into()),
            )],
            &[],
        ),
        css(
            &[(
                StyleId::FontVariantLigatures,
                StyleValue::Text("discretionary-ligatures no-contextual".into()),
            )],
            &[],
        ),
        css(
            &[(StyleId::WhiteSpace, StyleValue::Text("pre-line".into()))],
            &[],
        ),
        css(
            &[
                (StyleId::Opacity, StyleValue::Number(0.125)),
                (StyleId::Width, StyleValue::Number(33.5)),
            ],
            &[],
        ),
    ];
    let golden = [
        "font-family:ui-monospace, monospace;",
        "transition:opacity 0.25s ease-in-out 0s,all 0.5s cubic-bezier(0.4,0,0.2,1) 0.1s;",
        "display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:3;overflow:hidden;",
        "box-shadow:0px 2.5px 12px 0px #11223359, inset 0px 1px 0px 2px light-dark(#00000080, #ffffffff);",
        "box-shadow:none;",
        "text-transform:uppercase;",
        "font-variant-numeric:tabular-nums;white-space:nowrap;",
        "font-variant-numeric:normal;",
        "font-variant-ligatures:none;",
        "font-variant-ligatures:discretionary-ligatures no-contextual;",
        "white-space:pre-line;",
        "width:33.5px;opacity:0.125;",
    ];
    assert_eq!(cases, golden);
}

/// LLP 1053: `aspect-ratio` as authored (never a rounded float),
/// `direction`, the `flex-grow` longhand and `transform-origin` reach
/// the page as CSS.
#[test]
fn layout_rows_keep_their_css() {
    fn t(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    for (rows, want) in [
        (
            vec![(StyleId::AspectRatio, t("16/9"))],
            "aspect-ratio:16 / 9;",
        ),
        (
            vec![(StyleId::AspectRatio, StyleValue::Number(2.0))],
            "aspect-ratio:2 / 1;",
        ),
        (
            vec![(StyleId::AspectRatio, t("4/3 auto"))],
            "aspect-ratio:auto 4 / 3;",
        ),
        (
            vec![(StyleId::AspectRatio, StyleValue::Auto)],
            "aspect-ratio:auto;",
        ),
        (
            vec![(StyleId::Direction, t("rtl"))],
            "direction:rtl;--exact-separator-x:100%;--exact-separator-dir:-1;",
        ),
        // LLP 1061 D6: canonical, each axis a percentage or px.
        (
            vec![(StyleId::TransformOrigin, t("top left"))],
            "transform-origin:0% 0%;",
        ),
        (
            vec![(StyleId::TransformOrigin, StyleValue::Percent(25.0))],
            "transform-origin:25% 50%;",
        ),
        (
            vec![(StyleId::TransformOrigin, t("right 4px 0"))],
            "transform-origin:100% 4px;",
        ),
        (
            vec![(StyleId::FlexGrow, StyleValue::Number(1.0))],
            "flex-grow:1;",
        ),
    ] {
        assert_eq!(css(&rows, &[]), want);
    }
}

#[test]
fn every_grid_row_has_css_and_none_is_skipped() {
    exact_kernel::style::link_all();
    fn t(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    for (row, value, want) in [
        (
            StyleId::GridTemplateColumns,
            t("repeat(2, minmax(80px, 1fr)) 25%"),
            "grid-template-columns:repeat(2, minmax(80px, 1fr)) 25%;",
        ),
        (
            StyleId::GridTemplateRows,
            t("40px auto min-content max-content"),
            "grid-template-rows:40px auto min-content max-content;",
        ),
        (
            StyleId::GridColumn,
            t("-3 / span 2"),
            "grid-column:-3 / span 2;",
        ),
        (StyleId::GridRow, t("2 / -1"), "grid-row:2 / -1;"),
        (
            StyleId::GridAutoFlow,
            t("row dense"),
            "grid-auto-flow:row dense;",
        ),
        (StyleId::JustifyItems, t("center"), "justify-items:center;"),
    ] {
        let mut style = StyleProps::default();
        style.set_dynamic(row, &value).unwrap();
        let (text, skipped) = css_text(&style, &[]);
        assert_eq!(text, want, "{row:?}");
        assert!(skipped.is_empty(), "{row:?}: {skipped:?}");
    }
}

#[test]
fn a_3d_rotate_and_translate_are_one_declaration_each() {
    fn t(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    let text = css(
        &[
            (StyleId::Rotate, t("y 30deg")),
            (StyleId::RotateAxis, t("y 30deg")),
            (StyleId::Translate, t("1px 2px 3px")),
            (StyleId::TranslateZ, t("1px 2px 3px")),
            (StyleId::Perspective, StyleValue::Number(800.0)),
        ],
        &[],
    );
    assert!(text.contains("rotate:y 30deg;"), "{text}");
    assert!(text.contains("translate:1px 2px 3px;"), "{text}");
    assert!(text.contains("perspective:800px;"), "{text}");
    assert!(text.contains("--exact-rotate-axis:y;"), "{text}");
    assert_eq!(
        text.split(';').filter(|d| d.starts_with("rotate:")).count(),
        1,
        "{text}"
    );
    // Chess diary #4: a percentage is the browser's to resolve.
    let text = css(
        &[
            (StyleId::Translate, t("-50% 4px")),
            (StyleId::TranslatePercent, t("-50% 4px")),
            (StyleId::TranslateZ, t("-50% 4px")),
        ],
        &[],
    );
    assert!(text.contains("translate:-50% 4px;"), "{text}");
    assert_eq!(text.matches("translate").count(), 1, "{text}");
    // A `calc()` of px and a percentage is the two rows, written as one again.
    let calc = "calc(50% - 12px) calc(-100% + 4px)";
    let text = css(
        &[
            (StyleId::Translate, t(calc)),
            (StyleId::TranslatePercent, t(calc)),
            (StyleId::TranslateZ, t(calc)),
        ],
        &[],
    );
    assert!(
        text.contains("translate:calc(-12px + 50%) calc(4px + -100%);"),
        "{text}"
    );
}

#[test]
fn text_stroke_is_the_compat_standards_two_properties() {
    fn t(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    let text = css(
        &[
            (StyleId::TextStrokeWidth, t("2px #ff0000")),
            (StyleId::TextStrokeColor, t("2px #ff0000")),
        ],
        &[],
    );
    assert!(text.contains("-webkit-text-stroke-width:2px;"), "{text}");
    assert!(text.contains("-webkit-text-stroke-color:"), "{text}");
}

#[test]
fn apple_continuous_is_a_superellipse_over_a_scaled_radius() {
    fn t(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    let text = css(
        &[
            (StyleId::BorderRadiusTopLeft, StyleValue::Number(10.0)),
            (StyleId::BorderRadiusTopRight, StyleValue::Number(10.0)),
            (StyleId::CornerShape, t("-exact-continuous squircle")),
        ],
        &[],
    );
    assert!(
        text.contains("border-top-left-radius:calc(10px * 1.52);"),
        "{text}"
    );
    assert!(text.contains("border-top-right-radius:10px;"), "{text}");
    assert!(
        text.contains("corner-shape:superellipse(1.6) squircle superellipse(1.6) squircle;"),
        "{text}"
    );
}

#[test]
fn a_capsule_control_takes_no_curve() {
    fn corner(style: &str) -> String {
        css(
            &[(StyleId::ControlCornerStyle, StyleValue::Text(style.into()))],
            &[],
        )
    }
    assert!(
        corner("capsule")
            .contains("--exact-control-radius:calc(infinity * 1px);--exact-control-curve:round;"),
        "{}",
        corner("capsule")
    );
    // Any other corners leave the platform's curve to the shell (index.html).
    assert!(
        corner("medium").contains("--exact-control-radius:revert;--exact-control-curve:initial;"),
        "{}",
        corner("medium")
    );
}

#[test]
fn background_image_is_one_declaration_over_the_colour() {
    exact_kernel::style::link_all();
    fn t(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    assert_eq!(
        css(
            &[
                (StyleId::BackgroundColor, t("#102030")),
                (StyleId::BackgroundImage, t("linear-gradient(to top, transparent, light-dark(#fff, #000) 40%)")),
            ],
            &[]
        ),
        "background-color:rgba(16,32,48,1);background-image:linear-gradient(0deg, #00000000 0%, light-dark(#ffffffff, #000000ff) 40%);"
    );
    assert_eq!(
        css(&[(StyleId::BackgroundImage, t("radial-gradient(circle at 10px bottom, #000 25%, #fff)"))], &[]),
        "background-image:radial-gradient(circle farthest-corner at 10px 100%, #000000ff 25%, #ffffffff 100%);"
    );
    assert_eq!(
        css(&[(StyleId::BackgroundImage, t("none"))], &[]),
        "background-image:none;"
    );
    // LLP 1008: the admitted snap alignments are CSS's own.
    assert_eq!(
        css(&[(StyleId::ScrollSnapAlign, t("end"))], &[]),
        "scroll-snap-align:end;"
    );
    // LLP 1066 D7: the browser's own `fixed`, the gradient box the viewport.
    assert_eq!(
        css(&[(StyleId::BackgroundAttachment, t("fixed"))], &[]),
        "background-attachment:fixed;"
    );
}

/// The feedback's separate factor leaves the row's scale and
/// authored transition list intact; 1 needs no effect.
#[test]
fn a_press_scale_keeps_the_authored_scale_and_transitions() {
    exact_kernel::style::link_all();
    let n = StyleValue::Number;
    fn t(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    assert_eq!(
        css(&[(StyleId::PressScale, n(0.97))], &[]),
        "scale:calc(var(--exact-scale,1) * var(--exact-press-factor,1)) calc(var(--exact-scale-y,1) * var(--exact-press-factor,1))!important;--exact-press:0.97;"
    );
    assert_eq!(
        css(
            &[
                (StyleId::Scale, n(1.5)),
                (StyleId::Transition, t("all 200ms ease")),
                (StyleId::PressScale, n(0.994)),
            ],
            &[]
        ),
        "--exact-scale:1.5;--exact-scale-y:1.5;transition:all 0.2s ease 0s,scale 0s,--exact-scale 0.2s ease 0s,--exact-scale-y 0.2s ease 0s;scale:calc(var(--exact-scale,1) * var(--exact-press-factor,1)) calc(var(--exact-scale-y,1) * var(--exact-press-factor,1))!important;--exact-press:0.994;--exact-press-timing:{\"scale\":[200.0,0.0,\"ease\"]};"
    );
    assert_eq!(css(&[(StyleId::PressScale, n(1.0))], &[]), "");
    assert_eq!(
        css(
            &[
                (StyleId::Transition, t("opacity 1s")),
                (StyleId::PressScale, n(1.0))
            ],
            &[]
        ),
        "transition:opacity 1s ease 0s;"
    );
}
#[test]
fn press_timing_uses_the_last_covering_transition_for_each_property() {
    exact_kernel::style::link_all();
    let paint = StyleValue::Number(0.5);
    fn text(s: &str) -> StyleValue<'_> {
        StyleValue::Text(s.into())
    }
    let timing = |transition| {
        let mut rows = vec![
            (StyleId::PressOpacity, paint.clone()),
            (StyleId::PressScale, paint.clone()),
            (StyleId::PressColor, text("red")),
            (StyleId::PressBackgroundColor, text("blue")),
        ];
        if let Some(transition) = transition {
            rows.push((StyleId::Transition, text(transition)));
        }
        css(&rows, &[])
            .split_once("--exact-press-timing:")
            .map(|(_, value)| {
                serde_json::from_str::<serde_json::Value>(value.trim_end_matches(';')).unwrap()
            })
    };
    assert!(timing(None).is_none());
    for transition in ["none", "all 0s", "rotate 1s"] {
        assert_eq!(timing(Some(transition)), Some(serde_json::json!({})));
    }
    let items = timing(Some("all 400ms linear -100ms, color 100ms steps(2, end) 40ms, opacity 50ms linear -50ms, scale -exact-spring()")).unwrap();
    assert_eq!(
        items["background-color"],
        serde_json::json!([400.0, -100.0, "linear"])
    );
    assert_eq!(
        items["color"],
        serde_json::json!([100.0, 40.0, "steps(2,jump-end)"])
    );
    assert!(items.get("opacity").is_none());
    let (duration, easing) = exact_motion::SpringConfig::default().easing();
    assert_eq!(
        items["scale"],
        serde_json::json!([duration * 1000.0, 0.0, easing_css(&easing)])
    );
}

/// Only a pressable node's scale animation also animates
/// `--exact-scale`, under a rule of its own: an animated custom property
/// keeps Chrome from compositing the animation (a pan/zoom re-rastered
/// its picture every frame).
#[test]
fn only_a_pressable_node_animates_the_scale_custom_property() {
    exact_motion::link_animations();
    use exact_motion::animation::{Animations, Keyframes};
    let mut list = Animations::parse("grow 1s linear infinite, fade 2s").unwrap();
    list.0[0].keyframes = Keyframes::parse("from{scale:1;translate:0px 0px}to{scale:1.6}").unwrap();
    list.0[1].keyframes = Keyframes::parse("to{opacity:0}").unwrap();
    let (grow, fade) = (&list.0[0], &list.0[1]);
    assert_eq!(keyframes_name(grow, false), "grow");
    assert!(
        !keyframes_css(grow, false).contains("--exact"),
        "{}",
        keyframes_css(grow, false)
    );
    assert_eq!(keyframes_name(grow, true), "grow-exact-press");
    assert!(keyframes_css(grow, true).contains("scale:1.6;--exact-scale:1.6;--exact-scale-y:1.6;"));
    assert_eq!(
        press_keyframes_css("0%{scale:1 0.5;}100%{scale:2 0;}"),
        "0%{scale:1 0.5;--exact-scale:1;--exact-scale-y:0.5;}100%{scale:2 0;--exact-scale:2;--exact-scale-y:0;}"
    );
    // A pressable node's animation that leaves `scale` alone keeps its rule.
    assert_eq!(keyframes_name(fade, true), "fade");
    assert_eq!(animations_css(&list, false), list.css());
    assert_eq!(
        animations_css(&list, true),
        list.css().replace(" grow,", " grow-exact-press,")
    );
}

/// `-exact-hit-slop` (Charlie, 2026-11-10) reaches the page only as the
/// custom properties index.html's pseudo-element insets itself by.
#[test]
fn a_hit_slop_is_its_four_custom_properties() {
    let rows = [
        (StyleId::HitSlopTop, StyleValue::Number(12.0)),
        (StyleId::HitSlopRight, StyleValue::Number(8.0)),
        (StyleId::HitSlopBottom, StyleValue::Number(12.0)),
        (StyleId::HitSlopLeft, StyleValue::Text("0.5rem".into())),
    ];
    assert_eq!(
        css(&rows, &[]),
        "--exact-hit-slop-top:12px;--exact-hit-slop-right:8px;\
         --exact-hit-slop-bottom:12px;--exact-hit-slop-left:8px;"
    );
}

#[test]
fn scroll_snap_emits_both_axes_and_center() {
    for axis in ["x", "y"] {
        assert_eq!(
            css(
                &[
                    (
                        StyleId::ScrollSnapType,
                        StyleValue::Text(format!("{axis} mandatory").into())
                    ),
                    (StyleId::ScrollSnapAlign, StyleValue::Text("center".into()))
                ],
                &[]
            ),
            format!("scroll-snap-type:{axis} mandatory;scroll-snap-align:center;")
        );
    }
}

#[test]
fn press_translate_is_a_host_offset_beside_the_authored_translation() {
    let mut s = StyleProps::default();
    for row in [StyleId::PressTranslate, StyleId::PressTranslatePercent] {
        s.set_dynamic(row, &exact_kernel::StyleValue::Text("10% 4px".into()))
            .unwrap();
    }
    s.set_dynamic(
        StyleId::Translate,
        &exact_kernel::StyleValue::Text("10px 20px".into()),
    )
    .unwrap();
    let (text, skipped) = super::css_text(&s, &[]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(
        text.contains("--exact-translate-x:10px;--exact-translate-y:20px;"),
        "{text}"
    );
    assert!(
        text.contains("--exact-press-x:10%;--exact-press-y:4px;"),
        "{text}"
    );
    assert!(text.contains("--exact-press-translate:10% 4px;"), "{text}");
}

#[test]
fn cleared_press_translation_does_not_create_a_containing_block() {
    let mut style = StyleProps::default();
    style.written.set(StyleId::PressTranslate);
    let (text, skipped) = super::css_text(&style, &[]);
    assert!(skipped.is_empty());
    assert!(
        !text.split(';').any(|d| d.starts_with("translate:")),
        "{text}"
    );
    assert!(super::press_animations(&style));
}

#[test]
fn press_keyframes_copy_all_translation_axes() {
    assert_eq!(
        press_keyframes_css("0%{translate:0px 0px 40px;}100%{translate:10% 20px;}"),
        "0%{translate:0px 0px 40px;--exact-translate-x:0px;--exact-translate-y:0px;--exact-translate-z:40px;}100%{translate:10% 20px;--exact-translate-x:10%;--exact-translate-y:20px;--exact-translate-z:0px;}"
    );
}

#[test]
fn anchor_insets_emit_position_anchor_auto_and_clear_without_clobbering_plain_insets() {
    let mut both = StyleProps::default();
    both.set_dynamic(
        StyleId::AnchorTop,
        &exact_kernel::StyleValue::Text("anchor(bottom)".into()),
    )
    .unwrap();
    both.set_dynamic(
        StyleId::AnchorBottom,
        &exact_kernel::StyleValue::Text("anchor(top)".into()),
    )
    .unwrap();
    let (text, skipped) = super::css_text(&both, &[]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(text.contains("top:anchor(bottom);"), "{text}");
    assert!(text.contains("bottom:anchor(top);"), "{text}");
    assert_eq!(text.matches("position-anchor:auto;").count(), 1, "{text}");

    let mut cleared_over_plain = StyleProps::default();
    cleared_over_plain
        .set_dynamic(StyleId::Top, &exact_kernel::StyleValue::Number(14.0))
        .unwrap();
    cleared_over_plain.written.set(StyleId::Top);
    cleared_over_plain.written.set(StyleId::AnchorTop);
    let (text, skipped) = super::css_text(&cleared_over_plain, &[]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(text.contains("top:14px;"), "{text}");
    assert!(!text.contains("top:unset;"), "{text}");
    assert!(text.contains("position-anchor:unset;"), "{text}");

    let mut cleared_only = StyleProps::default();
    cleared_only.written.set(StyleId::AnchorTop);
    let (text, skipped) = super::css_text(&cleared_only, &[]);
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(text.contains("top:unset;"), "{text}");
    assert!(text.contains("position-anchor:unset;"), "{text}");
}
