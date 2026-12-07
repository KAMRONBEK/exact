use super::{set_plan_style, set_style};
use exact_kernel::{Color, StyleId, StyleProps};
use exact_plan::Value;

/// #3188: the issue's three values, which every native host refused, plus
/// `box-shadow` and `fill` with `color-mix(` inside `url()`.
#[test]
fn a_mix_of_two_colours_built_at_run_time_is_its_colour() {
    exact_kernel::style::link_all();
    let plan = exact_plan::Plan::default();
    let light = Color::rgba(206, 210, 212, 255);
    let dark = Color::rgba(27, 32, 33, 255);
    for (row, text, want) in [
        (
            StyleId::BackgroundColor,
            "color-mix(in srgb, #5a6a6f 30%, #ffffff)",
            [light, light],
        ),
        (
            StyleId::BackgroundColor,
            "light-dark(color-mix(in srgb, #5a6a6f 30%, #ffffff), color-mix(in srgb, #5a6a6f 30%, #000000))",
            [light, dark],
        ),
        (
            StyleId::BackgroundImage,
            "linear-gradient(90deg, color-mix(in srgb, #5a6a6f 30%, #ffffff), #ffffff)",
            [light, light],
        ),
    ] {
        let mut style = StyleProps::default();
        let value = Value::str(text);
        assert!(
            set_style(&mut style, row as u16, &value, 0).is_err(),
            "{text}"
        );
        set_plan_style(&mut style, row as u16, &value, &plan).unwrap();
        let colour = match row {
            StyleId::BackgroundColor => style.background_color.unwrap(),
            _ => style.background_image.layers()[0].stops[0].color,
        };
        for (scheme, expected) in [false, true].into_iter().zip(want) {
            assert_eq!(colour.resolve(scheme), expected, "{text} dark={scheme}");
        }
    }
    // `color-mix(` inside `url()` is left verbatim while an outer mix resolves.
    for (url, read) in [
        ("url('#color-mix(x')", "url(#color-mix(x)"),
        ("url(#a\\()", "url(#a\\()"),
    ] {
        let mut style = StyleProps::default();
        let paint = Value::str(&format!("{url} color-mix(in srgb, #5a6a6f 30%, #ffffff)"));
        set_plan_style(&mut style, StyleId::Fill as u16, &paint, &plan).unwrap();
        let exact_kernel::svg::Paint::Url(id, exact_kernel::svg::PaintFallback::Color(c)) =
            &style.fill
        else {
            panic!("expected url + fallback colour: {:?}", style.fill);
        };
        assert_eq!(format!("url(#{id})"), read);
        assert_eq!(c.resolve(false), light);
    }
    // Non-background colour rows also resolve through `set_plan_style`.
    let mut style = StyleProps::default();
    let shadow = Value::str("0 2px 4px color-mix(in srgb, #5a6a6f 30%, #ffffff)");
    set_plan_style(&mut style, StyleId::BoxShadow as u16, &shadow, &plan).unwrap();
    assert!(style.mask.has(StyleId::BoxShadow));
    assert_eq!(style.box_shadow.0[0].color.unwrap().resolve(false), light);

    // Solid mixes store as fixed/paired sRGB colours without taking a wide slot;
    // gradient stops emit unrounded `rgb()` and keep `in oklab` on the gradient.
    let mut half = StyleProps::default();
    set_plan_style(
        &mut half,
        StyleId::BackgroundColor as u16,
        &Value::str("color-mix(in srgb, red, blue)"),
        &plan,
    )
    .unwrap();
    assert_eq!(
        half.background_color,
        Some(exact_kernel::style::ColorValue::Fixed(Color::rgba(
            128, 0, 128, 255
        )))
    );
    let mut half_grad = StyleProps::default();
    set_plan_style(
        &mut half_grad,
        StyleId::BackgroundImage as u16,
        &Value::str("linear-gradient(90deg, color-mix(in srgb, red, blue), white)"),
        &plan,
    )
    .unwrap();
    let hg = &half_grad.background_image.layers()[0];
    assert_eq!(
        hg.interpolation(false).map(|i| i.css()).as_deref(),
        Some("in oklab")
    );
    let mut css = String::new();
    exact_kernel::gradient::color_css(&mut css, hg.stops[0].color);
    assert_eq!(css, "rgb(127.5 0 127.5)");

    // Exact-byte mixed gradient stops store as `Fixed` (no wide slot) while
    // keeping Oklab interpolation on the gradient (matching Chromium); explicit
    // `in srgb` is preserved.
    let mut grad = StyleProps::default();
    set_plan_style(
        &mut grad,
        StyleId::BackgroundImage as u16,
        &Value::str("linear-gradient(90deg, color-mix(in srgb, red, #fd0000), blue)"),
        &plan,
    )
    .unwrap();
    let g = &grad.background_image.layers()[0];
    assert_eq!(
        g.stops[0].color,
        exact_kernel::style::ColorValue::Fixed(Color::rgba(254, 0, 0, 255))
    );
    assert_eq!(
        g.interpolation(false).map(|i| i.css()).as_deref(),
        Some("in oklab")
    );
    let mid = g
        .resolved(false)
        .into_iter()
        .find(|(at, _)| (*at - 0.5).abs() < 1e-4)
        .expect("sampled Oklab midpoint")
        .1;
    assert!(
        mid.r().abs_diff(140) <= 1 && mid.g().abs_diff(83) <= 1 && mid.b().abs_diff(162) <= 1,
        "Oklab midpoint {mid:?}, want ~(140, 83, 162)"
    );

    let mut srgb_grad = StyleProps::default();
    set_plan_style(
        &mut srgb_grad,
        StyleId::BackgroundImage as u16,
        &Value::str("linear-gradient(90deg in srgb, color-mix(in srgb, red, #fd0000), blue)"),
        &plan,
    )
    .unwrap();
    let sg = &srgb_grad.background_image.layers()[0];
    assert_eq!(
        sg.interpolation(false).map(|i| i.css()).as_deref(),
        Some("in srgb")
    );
    let srgb_mid = sg
        .resolved(false)
        .into_iter()
        .find(|(at, _)| (*at - 0.5).abs() < 1e-4)
        .expect("sampled sRGB midpoint")
        .1;
    assert!(
        srgb_mid.r().abs_diff(127) <= 1 && srgb_mid.g() == 0 && srgb_mid.b().abs_diff(128) <= 1,
        "sRGB midpoint {srgb_mid:?}, want ~(127, 0, 128)"
    );

    // Radial and conic gradients with and without preludes also keep `in oklab`.
    for grad_text in [
        "radial-gradient(circle 40px at left top, color-mix(in srgb, red, #fd0000), blue)",
        "radial-gradient(color-mix(in srgb, red, #fd0000), blue)",
        "conic-gradient(from 90deg at 50% 50%, color-mix(in srgb, red, #fd0000), blue)",
        "conic-gradient(color-mix(in srgb, red, #fd0000), blue)",
        "repeating-linear-gradient(45deg, color-mix(in srgb, red, #fd0000) 0px, blue 20px)",
    ] {
        let mut style = StyleProps::default();
        set_plan_style(
            &mut style,
            StyleId::BackgroundImage as u16,
            &Value::str(grad_text),
            &plan,
        )
        .unwrap_or_else(|e| panic!("{grad_text}: {e:?}"));
        let layer = &style.background_image.layers()[0];
        assert_eq!(
            layer.interpolation(false).map(|i| i.css()).as_deref(),
            Some("in oklab"),
            "{grad_text}"
        );
        assert_eq!(
            layer.stops[0].color,
            exact_kernel::style::ColorValue::Fixed(Color::rgba(254, 0, 0, 255)),
            "{grad_text}"
        );
    }

    // Mix arithmetic operates over the operands' 8-bit RGB values from
    // `Parsed::Legacy`: `rgb(0.6 0 0)` rounds to red 1, so an equal mix with
    // `black` is `rgb(0.5 0 0)` -> `#010000`.
    let mut frac = StyleProps::default();
    set_plan_style(
        &mut frac,
        StyleId::BackgroundColor as u16,
        &Value::str("color-mix(in srgb, rgb(0.6 0 0), black)"),
        &plan,
    )
    .unwrap();
    assert_eq!(
        frac.background_color,
        Some(exact_kernel::style::ColorValue::Fixed(Color::rgba(
            1, 0, 0, 255
        )))
    );

    // An equal gradient mix of `#000000` and `#0f0000` emits `rgb(7.5 0 0)`,
    // which resolves to red byte 8 (not 7 from a `color(srgb …)` round-trip).
    let mut half_dark = StyleProps::default();
    set_plan_style(
        &mut half_dark,
        StyleId::BackgroundImage as u16,
        &Value::str("linear-gradient(color-mix(in srgb, #000000, #0f0000), white)"),
        &plan,
    )
    .unwrap();
    let hdg = &half_dark.background_image.layers()[0];
    assert_eq!(
        hdg.interpolation(false).map(|i| i.css()).as_deref(),
        Some("in oklab")
    );
    assert_eq!(hdg.stops[0].color.resolve(false), Color::rgba(8, 0, 0, 255));
    assert_eq!(hdg.resolved(false)[0].1, Color::rgba(8, 0, 0, 255));

    // Exact decimal arithmetic keeps `0.2%` of `#030000` and `#fd0000` at
    // exact `252.5` -> red byte `253`, equal weights symmetric, and omitted
    // complements identical to explicit complements.
    for (text, want) in [
        (
            "color-mix(in srgb, #030000 0.2%, #fd0000)",
            Color::rgba(253, 0, 0, 255),
        ),
        // Exact decimal weights keep equal weights symmetric and omitted
        // complements identical to explicit complements (matching Chromium 159).
        (
            "color-mix(in srgb, red 50.2%, blue 50.2%)",
            Color::rgba(128, 0, 128, 255),
        ),
        (
            "color-mix(in srgb, black 64.4%, #7d0000)",
            Color::rgba(45, 0, 0, 255),
        ),
        (
            "color-mix(in srgb, black 64.4%, #7d0000 35.6%)",
            Color::rgba(45, 0, 0, 255),
        ),
        (
            "color-mix(in srgb, black 64.39999999999999999999%, #7d0000)",
            Color::rgba(45, 0, 0, 255),
        ),
        (
            "color-mix(in srgb, black 64.39999999999999999999%, #7d0000 35.60000000000000000001%)",
            Color::rgba(45, 0, 0, 255),
        ),
        (
            "color-mix(in srgb, #060000 25.4000000000000000001%, black 76.2000000000000000003%)",
            Color::rgba(2, 0, 0, 255),
        ),
    ] {
        let mut style = StyleProps::default();
        set_plan_style(
            &mut style,
            StyleId::BackgroundColor as u16,
            &Value::str(text),
            &plan,
        )
        .unwrap();
        assert_eq!(
            style.background_color,
            Some(exact_kernel::style::ColorValue::Fixed(want)),
            "{text}"
        );
    }

    // Long fractional digit count (655,360 zeros) resolves without overflow.
    let long = format!("color-mix(in srgb, red 50.{}1%, blue)", "0".repeat(655_360));
    let mut long_style = StyleProps::default();
    set_plan_style(
        &mut long_style,
        StyleId::BackgroundColor as u16,
        &Value::str(&long),
        &plan,
    )
    .unwrap();
    assert_eq!(
        long_style.background_color,
        Some(exact_kernel::style::ColorValue::Fixed(Color::rgba(
            128, 0, 127, 255
        )))
    );

    // Unrounded single-arm mix beside a role stop (and two-position stop) marks
    // the stop before interning and round-trips wire with Oklab light / legacy dark.
    for role_grad in [
        "linear-gradient(light-dark(color-mix(in srgb, black, #0f0000), red), -exact-label)",
        "linear-gradient(light-dark(color-mix(in srgb, black, #0f0000), red) 0% 50%, -exact-label)",
    ] {
        let mut s = StyleProps::default();
        set_plan_style(
            &mut s,
            StyleId::BackgroundImage as u16,
            &Value::str(role_grad),
            &plan,
        )
        .unwrap();
        let g = s.background_image.gradient().unwrap();
        assert_eq!(
            g.interpolation(false).map(|i| i.css()).as_deref(),
            Some("in oklab"),
            "{role_grad}"
        );
        assert_eq!(g.interpolation(true), None, "{role_grad}");
        assert_eq!(
            exact_kernel::gradient::BackgroundImage::parse(&s.background_image.wire()).as_ref(),
            Some(&s.background_image),
            "{role_grad}"
        );
    }

    // Explicit `in srgb` preserves authored modern `color(srgb …)` on wire.
    let mut explicit_srgb = StyleProps::default();
    set_plan_style(
        &mut explicit_srgb,
        StyleId::BackgroundImage as u16,
        &Value::str("linear-gradient(in srgb, light-dark(color(srgb 1 0 0), red), blue)"),
        &plan,
    )
    .unwrap();
    assert_eq!(
        explicit_srgb.background_image.wire(),
        "linear-gradient(180deg in srgb, light-dark(color(srgb 1 0 0), #ff0000ff) 0%, #0000ffff 100%)"
    );

    // Single-arm `light-dark()` gradient mixes keep per-scheme default
    // interpolation: Oklab for the arm with the mix, legacy sRGB for the
    // arm with only legacy stops (matching Chromium 159).
    for (text, light_oklab, dark_oklab) in [
        (
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), blue)",
            true,
            false,
        ),
        (
            "linear-gradient(90deg, light-dark(red, color-mix(in srgb, red, red)), blue)",
            false,
            true,
        ),
        (
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), light-dark(blue, color-mix(in srgb, blue, blue)))",
            true,
            true,
        ),
    ] {
        let mut style = StyleProps::default();
        set_plan_style(
            &mut style,
            StyleId::BackgroundImage as u16,
            &Value::str(text),
            &plan,
        )
        .unwrap();
        let layer = &style.background_image.layers()[0];
        assert!(
            matches!(
                layer.stops[0].color,
                exact_kernel::style::ColorValue::LightDark(..)
            ),
            "{text}: exact-byte single-arm light-dark stop must stay LightDark, got {:?}",
            layer.stops[0].color
        );
        // Wire serialization uses standard `light-dark(color(srgb …), …)` CSS
        // grammar compatible with pre-change readers, and compacts back to
        // `ColorValue::LightDark` with zero wide slots on decode.
        let wire = layer.wire();
        assert!(!wire.contains("-exact-oklab"), "{text}: {wire}");
        assert_eq!(layer.css(), wire, "{text}");
        if light_oklab != dark_oklab {
            assert!(wire.contains("color(srgb "), "{text}: {wire}");
        }
        let checked = exact_kernel::gradient::BackgroundImage::check(&wire).unwrap();
        let reparsed = exact_kernel::gradient::BackgroundImage::parse(&wire).unwrap();
        assert_eq!(checked, reparsed, "{text}");
        let relayer = &reparsed.layers()[0];
        assert_eq!(relayer, layer, "{text}: wire round-trip must preserve Gradient");
        assert!(
            matches!(
                relayer.stops[0].color,
                exact_kernel::style::ColorValue::LightDark(..)
            ),
            "{text}: wire-decoded stop must stay LightDark, got {:?}",
            relayer.stops[0].color
        );
        for (dark, want_oklab) in [(false, light_oklab), (true, dark_oklab)] {
            assert_eq!(
                layer.interpolation(dark).map(|i| i.css()).as_deref(),
                want_oklab.then_some("in oklab"),
                "{text} dark={dark}"
            );
            assert_eq!(
                relayer.interpolation(dark).map(|i| i.css()).as_deref(),
                want_oklab.then_some("in oklab"),
                "{text} wire round-trip dark={dark}"
            );
            if want_oklab {
                let mid = layer
                    .resolved(dark)
                    .into_iter()
                    .find(|(at, _)| (*at - 0.5).abs() < 1e-4)
                    .expect("sampled Oklab midpoint")
                    .1;
                assert!(
                    mid.r().abs_diff(140) <= 1
                        && mid.g().abs_diff(83) <= 1
                        && mid.b().abs_diff(162) <= 1,
                    "{text} dark={dark} Oklab midpoint {mid:?}, want ~(140, 83, 162)"
                );
            } else {
                assert_eq!(
                    layer.resolved(dark),
                    vec![
                        (0.0, Color::rgba(255, 0, 0, 255)),
                        (1.0, Color::rgba(0, 0, 255, 255)),
                    ],
                    "{text} dark={dark} must stay legacy sRGB"
                );
            }
        }
    }

    // Half-byte single-arm `light-dark()` stop keeps red byte `8` and
    // per-scheme interpolation both in memory and across `wire()` round-trip.
    let mut ld_half = StyleProps::default();
    set_plan_style(
        &mut ld_half,
        StyleId::BackgroundImage as u16,
        &Value::str(
            "linear-gradient(90deg, light-dark(color-mix(in srgb, #000000, #0f0000), red) 10px, white 90px)",
        ),
        &plan,
    )
    .unwrap();
    let lhg = &ld_half.background_image.layers()[0];
    assert_eq!(lhg.stops[0].color.resolve(false), Color::rgba(8, 0, 0, 255));
    assert_eq!(
        lhg.interpolation(false).map(|i| i.css()).as_deref(),
        Some("in oklab")
    );
    assert_eq!(lhg.interpolation(true), None);
    let reparsed_lh = exact_kernel::gradient::BackgroundImage::parse(&lhg.wire()).unwrap();
    assert_eq!(&reparsed_lh.layers()[0], lhg);
    assert_eq!(
        reparsed_lh.layers()[0].stops[0].color.resolve(false),
        Color::rgba(8, 0, 0, 255)
    );
    assert_eq!(
        reparsed_lh.layers()[0]
            .interpolation(false)
            .map(|i| i.css())
            .as_deref(),
        Some("in oklab")
    );
    assert_eq!(reparsed_lh.layers()[0].interpolation(true), None);

    // Multi-layer `background-image` and `mask-image` track per-layer schemes independently.
    let mut multi = StyleProps::default();
    set_plan_style(
        &mut multi,
        StyleId::BackgroundImage as u16,
        &Value::str(
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), blue), linear-gradient(90deg, light-dark(red, color-mix(in srgb, blue, blue)), white)",
        ),
        &plan,
    )
    .unwrap();
    let layers = multi.background_image.layers();
    assert_eq!(
        layers[0].interpolation(false).map(|i| i.css()).as_deref(),
        Some("in oklab")
    );
    assert_eq!(layers[0].interpolation(true), None);
    assert_eq!(layers[1].interpolation(false), None);
    assert_eq!(
        layers[1].interpolation(true).map(|i| i.css()).as_deref(),
        Some("in oklab")
    );
    let mut mask = StyleProps::default();
    set_plan_style(
        &mut mask,
        StyleId::MaskImage as u16,
        &Value::str("linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), blue)"),
        &plan,
    )
    .unwrap();
    let ml = &mask.rare.mask_image.layers()[0];
    assert!(matches!(
        ml.stops[0].color,
        exact_kernel::style::ColorValue::LightDark(..)
    ));
    assert_eq!(
        ml.interpolation(false).map(|i| i.css()).as_deref(),
        Some("in oklab")
    );
    assert_eq!(ml.interpolation(true), None);

    // Explicit `in srgb` on a single-arm `light-dark()` gradient stays
    // `LightDark` (no wide slot) and preserves `in srgb` for both schemes.
    let mut ld_srgb = StyleProps::default();
    set_plan_style(
        &mut ld_srgb,
        StyleId::BackgroundImage as u16,
        &Value::str(
            "linear-gradient(90deg in srgb, light-dark(color-mix(in srgb, red, red), red), blue)",
        ),
        &plan,
    )
    .unwrap();
    let lsg = &ld_srgb.background_image.layers()[0];
    assert_eq!(
        lsg.stops[0].color,
        exact_kernel::style::ColorValue::LightDark(
            Color::rgba(255, 0, 0, 255),
            Color::rgba(255, 0, 0, 255),
        )
    );
    assert_eq!(
        lsg.interpolation(false).map(|i| i.css()).as_deref(),
        Some("in srgb")
    );
    assert_eq!(
        lsg.interpolation(true).map(|i| i.css()).as_deref(),
        Some("in srgb")
    );

    // Theme tokens whose names contain `-exact-oklab-light`/`-dark` pass cleanly,
    // while unknown `in` interpolation keywords are still refused by the prelude parser.
    let mut tb = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    tb.theme_entry("brand-exact-oklab-light", "", "#123456");
    tb.theme_entry("brand-exact-oklab-dark", "", "#654321");
    let platform_multi = "linear-gradient(-exact-platform-color(web color-mix(in srgb, red, blue), red), blue), linear-gradient(color-mix(in srgb, white, black), white)";
    tb.str(platform_multi);
    let themed_plan = tb.finish().unwrap();
    for (token, want) in [
        (
            "brand-exact-oklab-light",
            Color::rgba(0x12, 0x34, 0x56, 255),
        ),
        ("brand-exact-oklab-dark", Color::rgba(0x65, 0x43, 0x21, 255)),
    ] {
        let mut style = StyleProps::default();
        set_plan_style(
            &mut style,
            StyleId::BackgroundImage as u16,
            &Value::str(&format!("linear-gradient({token}, white)")),
            &themed_plan,
        )
        .unwrap();
        assert_eq!(
            style.background_image.layers()[0].stops[0]
                .color
                .resolve(false),
            want,
            "{token}"
        );
    }
    for bad_in in [
        "linear-gradient(in -exact-oklab-light, red, white)",
        "linear-gradient(in -exact-oklab-dark, red, white)",
    ] {
        let mut style = StyleProps::default();
        assert!(
            set_plan_style(
                &mut style,
                StyleId::BackgroundImage as u16,
                &Value::str(bad_in),
                &themed_plan
            )
            .is_err(),
            "{bad_in}"
        );
    }

    // A mix inside `-exact-platform-color(web …)` or `var(--exact-*, …)` on layer 0
    // is not a native stop: appending a mixed layer 1 keeps layer 0 on legacy sRGB
    // and preserves the web colour text verbatim.
    let mut plat_style = StyleProps::default();
    set_plan_style(
        &mut plat_style,
        StyleId::BackgroundImage as u16,
        &Value::str(platform_multi),
        &themed_plan,
    )
    .unwrap();
    let plat_layers = plat_style.background_image.layers();
    assert_eq!(plat_layers.len(), 2);
    assert_eq!(plat_layers[0].interpolation(false), None);
    assert_eq!(plat_layers[0].interpolation(true), None);
    assert_eq!(
        plat_layers[0].resolved(false),
        vec![
            (0.0, Color::rgba(255, 0, 0, 255)),
            (1.0, Color::rgba(0, 0, 255, 255)),
        ]
    );
    let exact_kernel::style::ColorValue::Platform(pid) = plat_layers[0].stops[0].color else {
        panic!(
            "expected Platform stop: {:?}",
            plat_layers[0].stops[0].color
        );
    };
    assert_eq!(
        exact_kernel::style::roles::platform(pid)
            .unwrap()
            .web
            .as_deref(),
        Some("color-mix(in srgb, red, blue)")
    );
    assert_eq!(
        plat_layers[1]
            .interpolation(false)
            .map(|i| i.css())
            .as_deref(),
        Some("in oklab")
    );

    let mut var_style = StyleProps::default();
    set_plan_style(
        &mut var_style,
        StyleId::BackgroundImage as u16,
        &Value::str(
            "linear-gradient(var(--exact-label, color-mix(in srgb, red, blue)), blue), linear-gradient(color-mix(in srgb, white, black), white)",
        ),
        &plan,
    )
    .unwrap();
    assert_eq!(
        var_style.background_image.layers()[0].interpolation(false),
        None
    );
    assert_eq!(
        var_style.background_image.layers()[1]
            .interpolation(false)
            .map(|i| i.css())
            .as_deref(),
        Some("in oklab")
    );
}

/// Solid mixes and exact-byte gradient mixes store as fixed/paired sRGB
/// colours without consuming slots in the 4,096-slot wide-colour table.
#[test]
fn solid_and_exact_gradient_mixes_do_not_exhaust_the_wide_colour_table() {
    exact_kernel::style::link_all();
    let plan = exact_plan::Plan::default();
    let mut held = Vec::with_capacity(4096);
    for i in 0..4096u32 {
        let mut style = StyleProps::default();
        let text = format!("color-mix(in srgb, #{i:06x} 9%, white)");
        set_plan_style(
            &mut style,
            StyleId::BackgroundColor as u16,
            &Value::str(&text),
            &plan,
        )
        .unwrap();
        assert!(
            matches!(
                style.background_color,
                Some(exact_kernel::style::ColorValue::Fixed(_))
            ),
            "solid mix {text} must not allocate a wide slot: {:?}",
            style.background_color
        );
        held.push(style);
    }
    let mut held_grads = Vec::with_capacity(4096);
    for i in 0..4096u32 {
        let mut style = StyleProps::default();
        // Fractional weight `9.1%` over identical endpoints (`r = 0x03`, varying
        // green/blue) must stay an exact byte and allocate no wide slot.
        let hex = 0x03_0000 | i;
        let text =
            format!("linear-gradient(color-mix(in srgb, #{hex:06x} 9.1%, #{hex:06x}), white)");
        set_plan_style(
            &mut style,
            StyleId::BackgroundImage as u16,
            &Value::str(&text),
            &plan,
        )
        .unwrap();
        let stop = style.background_image.layers()[0].stops[0].color;
        assert!(
            matches!(stop, exact_kernel::style::ColorValue::Fixed(_)),
            "exact gradient mix {text} must not allocate a wide slot: {stop:?}"
        );
        held_grads.push(style);
    }
    let mut held_ld_grads = Vec::with_capacity(4096);
    for i in 0..4096u32 {
        let mut style = StyleProps::default();
        let hex = 0x03_0000 | i;
        let text = format!(
            "linear-gradient(light-dark(color-mix(in srgb, #{hex:06x} 9.1%, #{hex:06x}), red) 10px, white)"
        );
        set_plan_style(
            &mut style,
            StyleId::BackgroundImage as u16,
            &Value::str(&text),
            &plan,
        )
        .unwrap();
        let stop = style.background_image.layers()[0].stops[0].color;
        assert!(
            matches!(stop, exact_kernel::style::ColorValue::LightDark(..)),
            "single-arm light-dark exact gradient mix {text} must not allocate a wide slot: {stop:?}"
        );
        let mut writer = exact_kernel::wire::codec::Writer::new();
        style.encode_patch(&mut writer);
        let decoded = StyleProps::decode_patch(&mut exact_kernel::wire::codec::Reader::new(
            writer.as_slice(),
        ))
        .unwrap_or_else(|e| panic!("wire decode failed for {text}: {e:?}"));
        assert_eq!(decoded, style, "wire round-trip mismatch for {text}");
        let decoded_stop = decoded.background_image.layers()[0].stops[0].color;
        assert!(
            matches!(decoded_stop, exact_kernel::style::ColorValue::LightDark(..)),
            "wire-decoded single-arm light-dark stop must stay LightDark: {decoded_stop:?}"
        );
        held_ld_grads.push(decoded);
    }
    let _keep = exact_kernel::style::wide::Keep::of(|mark| {
        for s in &held {
            if let Some(c) = s.background_color {
                mark.color(c);
            }
        }
        for s in held_grads.iter().chain(&held_ld_grads) {
            for g in s.background_image.layers() {
                for stop in &g.stops {
                    mark.color(stop.color);
                }
            }
        }
    });
    let mut pair = StyleProps::default();
    set_plan_style(
        &mut pair,
        StyleId::BackgroundColor as u16,
        &Value::str("light-dark(color-mix(in srgb, #5a6a6f 30%, #ffffff), color-mix(in srgb, #5a6a6f 30%, #000000))"),
        &plan,
    )
    .unwrap();
    assert!(
        matches!(
            pair.background_color,
            Some(exact_kernel::style::ColorValue::LightDark(..))
        ),
        "paired solid mix must not allocate a wide slot: {:?}",
        pair.background_color
    );
    let mut wide = StyleProps::default();
    set_plan_style(
        &mut wide,
        StyleId::BackgroundColor as u16,
        &Value::str("oklab(0.5 0 0)"),
        &plan,
    )
    .expect("unrelated oklab() must not be refused after 4,096 solid and gradient mixes");
    assert!(matches!(
        wide.background_color,
        Some(exact_kernel::style::ColorValue::Wide(_))
    ));
}

/// Canonical representation: `linear-gradient(color-mix(in srgb, red, red), blue)`
/// and `linear-gradient(in oklab, red, blue)`, single-arm `light-dark()` mixes vs
/// `light-dark(color(srgb 1 0 0), red)`, and unrounded single-arm mixes vs marked
/// sibling stops all share one in-memory representation and wire key across `Kernel::trim()`.
#[test]
fn mixed_and_explicit_oklab_gradients_share_representation_across_kernel_trim() {
    use exact_kernel::{Kernel, NodeType, Op};
    exact_kernel::style::link_all();
    let plan = exact_plan::Plan::default();
    let make = |bg: &str, deg: &str| {
        let mut s = StyleProps::default();
        set_plan_style(
            &mut s,
            StyleId::BackgroundImage as u16,
            &Value::str(bg),
            &plan,
        )
        .unwrap();
        set_plan_style(&mut s, StyleId::Rotate as u16, &Value::str(deg), &plan).unwrap();
        Box::new(s)
    };
    let mut k = Kernel::with_monospace();
    let ops = vec![
        Op::CreateView {
            id: 1,
            node_type: NodeType::View,
        },
        Op::CreateView {
            id: 2,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 2,
            patch: make(
                "linear-gradient(color-mix(in srgb, red, red), blue)",
                "10deg",
            ),
        },
        Op::CreateView {
            id: 3,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 3,
            patch: make("linear-gradient(in oklab, red, blue)", "20deg"),
        },
        Op::CreateView {
            id: 4,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 4,
            patch: make(
                "linear-gradient(light-dark(color-mix(in srgb, red, red), red), blue)",
                "10deg",
            ),
        },
        Op::CreateView {
            id: 5,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 5,
            patch: make(
                "linear-gradient(light-dark(color(srgb 1 0 0), red), blue)",
                "20deg",
            ),
        },
        Op::CreateView {
            id: 6,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 6,
            patch: make(
                "linear-gradient(light-dark(color-mix(in srgb, #000000, #0f0000), red), white)",
                "10deg",
            ),
        },
        Op::CreateView {
            id: 7,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 7,
            patch: make(
                "linear-gradient(light-dark(rgb(7.5 0 0), red), light-dark(color(srgb 1 1 1), white))",
                "20deg",
            ),
        },
        Op::SetChildren {
            id: 1,
            children: vec![2, 3, 4, 5, 6, 7],
        },
        Op::AttachRoot { id: 1 },
    ];
    k.apply(0, 1, &ops).unwrap();
    let mut rotate10 = StyleProps::default();
    set_plan_style(
        &mut rotate10,
        StyleId::Rotate as u16,
        &Value::str("10deg"),
        &plan,
    )
    .unwrap();
    k.apply(
        0,
        2,
        &[
            Op::SetStyle {
                id: 3,
                patch: Box::new(rotate10.clone()),
            },
            Op::SetStyle {
                id: 5,
                patch: Box::new(rotate10.clone()),
            },
            Op::SetStyle {
                id: 7,
                patch: Box::new(rotate10),
            },
        ],
    )
    .unwrap();
    k.trim();
    assert_eq!(
        k.node(2).unwrap().style.background_image,
        k.node(3).unwrap().style.background_image
    );
    assert_eq!(
        k.node(4).unwrap().style.background_image,
        k.node(5).unwrap().style.background_image
    );
    assert_eq!(
        k.node(6).unwrap().style.background_image,
        k.node(7).unwrap().style.background_image
    );
}

/// Theme tokens resolving to single-arm `light-dark(color(srgb …), …)` compact
/// identically to literals, and `Wide` stops with fractional alpha keep distinct
/// wire keys from `#rrggbbaa`, so neither collides in `Kernel::trim()`.
#[test]
fn theme_tokens_and_fractional_alpha_wide_stops_survive_kernel_trim() {
    use exact_kernel::{Kernel, NodeType, Op};
    exact_kernel::style::link_all();
    let mut tb = exact_plan::builder::PlanBuilder::new(exact_kernel::SCHEMA_DIGEST, 1);
    tb.theme_entry("brand", "", "light-dark(color(srgb 1 0 0), red)");
    tb.theme_entry("surface", "", "light-dark(color(srgb 1 1 1), #161e27)");
    let plan = tb.finish().unwrap();
    let make = |bg: &str, deg: &str| {
        let mut s = StyleProps::default();
        set_plan_style(
            &mut s,
            StyleId::BackgroundImage as u16,
            &Value::str(bg),
            &plan,
        )
        .unwrap();
        set_plan_style(&mut s, StyleId::Rotate as u16, &Value::str(deg), &plan).unwrap();
        Box::new(s)
    };
    // Pre-intern `light-dark(color(srgb 1 0 0), #00000080)` via an explicit
    // `in srgb` gradient before placing `#00000080` and `rgb(0 0 0 / 0.5)`
    // non-explicit gradients on boxes; the wide-table key must not alias them.
    let _pre = make(
        "linear-gradient(in srgb, light-dark(color(srgb 1 0 0), #00000080), blue)",
        "0deg",
    );
    let mut k = Kernel::with_monospace();
    let ops = vec![
        Op::CreateView {
            id: 1,
            node_type: NodeType::View,
        },
        Op::CreateView {
            id: 2,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 2,
            patch: make("linear-gradient(brand, blue)", "10deg"),
        },
        Op::CreateView {
            id: 3,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 3,
            patch: make(
                "linear-gradient(light-dark(color(srgb 1 0 0), red), blue)",
                "20deg",
            ),
        },
        Op::CreateView {
            id: 4,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 4,
            patch: make("linear-gradient(in oklab, surface, blue)", "10deg"),
        },
        Op::CreateView {
            id: 5,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 5,
            patch: make(
                "linear-gradient(in oklab, light-dark(color(srgb 1 1 1), #161e27), blue)",
                "20deg",
            ),
        },
        Op::CreateView {
            id: 6,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 6,
            patch: make(
                "linear-gradient(light-dark(color(srgb 1 0 0), rgb(0 0 0 / 0.5)), blue)",
                "10deg",
            ),
        },
        Op::CreateView {
            id: 7,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 7,
            patch: make(
                "linear-gradient(light-dark(color(srgb 1 0 0), #00000080), blue)",
                "20deg",
            ),
        },
        Op::CreateView {
            id: 8,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 8,
            patch: make(
                "linear-gradient(in srgb, light-dark(color-mix(in srgb, red, red), rgb(0 0 0 / 0.001)), white)",
                "10deg",
            ),
        },
        Op::CreateView {
            id: 9,
            node_type: NodeType::View,
        },
        Op::SetStyle {
            id: 9,
            patch: make(
                "linear-gradient(in srgb, light-dark(color(srgb 1 0 0), rgb(0 0 0 / 0.001)), white)",
                "20deg",
            ),
        },
        Op::SetChildren {
            id: 1,
            children: vec![2, 3, 4, 5, 6, 7, 8, 9],
        },
        Op::AttachRoot { id: 1 },
    ];
    k.apply(0, 1, &ops).unwrap();
    let mut rotate10 = StyleProps::default();
    set_plan_style(
        &mut rotate10,
        StyleId::Rotate as u16,
        &Value::str("10deg"),
        &plan,
    )
    .unwrap();
    k.apply(
        0,
        2,
        &[
            Op::SetStyle {
                id: 3,
                patch: Box::new(rotate10.clone()),
            },
            Op::SetStyle {
                id: 5,
                patch: Box::new(rotate10.clone()),
            },
            Op::SetStyle {
                id: 7,
                patch: Box::new(rotate10.clone()),
            },
            Op::SetStyle {
                id: 9,
                patch: Box::new(rotate10),
            },
        ],
    )
    .unwrap();
    k.trim();
    assert_eq!(
        k.node(2).unwrap().style.background_image,
        k.node(3).unwrap().style.background_image
    );
    assert_eq!(
        k.node(4).unwrap().style.background_image,
        k.node(5).unwrap().style.background_image
    );
    assert_ne!(
        k.node(6).unwrap().style.background_image,
        k.node(7).unwrap().style.background_image
    );
    assert_eq!(
        k.node(8).unwrap().style.background_image,
        k.node(9).unwrap().style.background_image
    );
    // Rewritten `color-mix()` beside a sub-byte fractional alpha retains full alpha precision
    // for both explicit `in srgb` (light or dark arm, exact or unrounded mix) and default
    // interpolation, and non-gradient wide `light-dark()` pairs keep distinct `0.5` vs `#00000080`.
    let dark_ramp = k
        .node(8)
        .unwrap()
        .style
        .background_image
        .gradient()
        .unwrap()
        .interpolated(true)
        .expect("in srgb gradient must sample dark ramp");
    assert!(
        (dark_ramp[0].2 - 0.001).abs() < 1e-12,
        "dark alpha lost: {:?}",
        dark_ramp[0]
    );
    for (css, check_dark) in [
        (
            "linear-gradient(in srgb, light-dark(rgb(0 0 0 / 0.001), color-mix(in srgb, red, red)), white)",
            false,
        ),
        (
            "linear-gradient(in srgb, light-dark(color-mix(in srgb, #000000, #0f0000), rgb(0 0 0 / 0.001)), white)",
            true,
        ),
    ] {
        let s = make(css, "0deg");
        let g = s.background_image.gradient().unwrap();
        let ramp = g.interpolated(check_dark).expect("in srgb must sample");
        assert!(
            (ramp[0].2 - 0.001).abs() < 1e-12,
            "{css}: alpha lost: {:?}",
            ramp[0]
        );
        assert_eq!(
            exact_kernel::gradient::BackgroundImage::parse(&s.background_image.wire()).as_ref(),
            Some(&s.background_image),
            "{css}"
        );
    }
    let default_mix = make(
        "linear-gradient(light-dark(color-mix(in srgb, red, red), rgb(0 0 0 / 0.001)), white)",
        "0deg",
    );
    let default_lit = make(
        "linear-gradient(light-dark(color(srgb 1 0 0), rgb(0 0 0 / 0.001)), white)",
        "0deg",
    );
    assert_eq!(default_mix.background_image, default_lit.background_image);
    assert_eq!(
        default_mix
            .background_image
            .gradient()
            .unwrap()
            .interpolation(false)
            .map(|i| i.css())
            .as_deref(),
        Some("in oklab")
    );
    assert_eq!(
        default_mix
            .background_image
            .gradient()
            .unwrap()
            .interpolation(true),
        None
    );
    let exact_kernel::style::ColorValue::Wide(hex_bg) =
        exact_kernel::style::ColorValue::parse_light_dark(
            "light-dark(color(srgb 1 0 0), #00000080)",
        )
        .unwrap()
    else {
        panic!("expected Wide for #00000080")
    };
    let exact_kernel::style::ColorValue::Wide(frac_bg) =
        exact_kernel::style::ColorValue::parse_light_dark(
            "light-dark(color(srgb 1 0 0), rgb(0 0 0 / 0.5))",
        )
        .unwrap()
    else {
        panic!("expected Wide for rgb(0 0 0 / 0.5)")
    };
    assert_ne!(hex_bg, frac_bg);
    assert_eq!(
        exact_kernel::style::wide::wide(frac_bg)
            .unwrap()
            .half(true)
            .alpha,
        0.5
    );
    for id in [2, 3, 4, 5, 6, 7, 8, 9] {
        let img = &k.node(id).unwrap().style.background_image;
        assert_eq!(
            exact_kernel::gradient::BackgroundImage::parse(&img.wire()).as_ref(),
            Some(img),
            "node {id}"
        );
    }
}

/// LLP 1095 D10: every mix outside `in srgb` over two opaque hex, named or
/// `rgb()` colours summing to at least 100% stays refused with `origin/main`'s
/// error and journal line.
#[test]
fn a_mix_the_runner_cannot_make_is_refused_as_before() {
    exact_kernel::style::link_all();
    let plan = exact_plan::Plan::default();
    let refused = [
        "color-mix(#5a6a6f, #ffffff)",
        "color-mix(in oklab, #5a6a6f, #ffffff)",
        "color-mix(in srgb-linear, #5a6a6f, #ffffff)",
        "color-mix(in hsl, #5a6a6f, #ffffff)",
        "color-mix(in srgb shorter hue, #5a6a6f, #ffffff)",
        "color-mix(in hsl longer hue, #5a6a6f, #ffffff)",
        "color-mix(in srgb, #5a6a6f80, #ffffff)",
        "color-mix(in srgb, rgb(0 0 0 / 50%), #ffffff)",
        "color-mix(in srgb, #5a6a6f, transparent)",
        "color-mix(in srgb, hsl(0 100% 50%), #ffffff)",
        "color-mix(in srgb, hwb(0 0% 0%), #ffffff)",
        "color-mix(in srgb, color(srgb 1 0 0), #ffffff)",
        "color-mix(in srgb, rgb(none 0 0), #ffffff)",
        "color-mix(in srgb, rgb(255 0 0 / none), #ffffff)",
        "color-mix(in srgb, color-mix(in srgb, #5a6a6f, #ffffff), #000000)",
        "color-mix(in srgb, #5a6a6f 9%, surface)",
        "color-mix(in srgb, #5a6a6f 9%, -exact-label)",
        "color-mix(in srgb, #5a6a6f 9%, AccentColor)",
        "color-mix(in srgb, #5a6a6f 9%, currentcolor)",
        "color-mix(in srgb, #5a6a6f 9%, light-dark(#ffffff, #000000))",
        "color-mix(in srgb, #5a6a6f calc(30%), #ffffff)",
        "color-mix(in srgb, #5a6a6f /* tint */ 30%, #ffffff)",
        "color-mix(in srgb, #5a6a6f, #ffffff, #000000)",
        "color-mix(in srgb, #5a6a6f 101%, #ffffff)",
        "color-mix(in srgb, #5a6a6f 100.000000000000001%, #ffffff)",
        "color-mix(in srgb, #5a6a6f -1%, #ffffff)",
        "color-mix(in srgb, #5a6a6f -1e-350%, #ffffff 100%)",
        "color-mix(in srgb, #5a6a6f 30%, #ffffff 30%)",
        "color-mix(in srgb, #5a6a6f 49.9999999999999999999%, #ffffff 50%)",
        "color-mix(in srgb, #5a6a6f 0%, #ffffff 0%)",
        "color-mix(in srgb, #5a6a6f 0%, #ffffff 25%)",
        "color-mix(in s\\72 gb, #5a6a6f, #ffffff)",
        "color-mix(in srgb, r\\65 d, #ffffff)",
        "\"color-mix(in srgb, #5a6a6f, #ffffff)\"",
        "url(color-mix(in srgb, #5a6a6f, #ffffff))",
        "url(\"a\" color-mix(in srgb, #5a6a6f, #ffffff))",
    ];
    for text in refused {
        let value = Value::str(text);
        let (mut base, mut ours) = (StyleProps::default(), StyleProps::default());
        let base_err =
            set_style(&mut base, StyleId::BackgroundColor as u16, &value, 0).expect_err(text);
        let ours_err = set_plan_style(&mut ours, StyleId::BackgroundColor as u16, &value, &plan)
            .expect_err(text);
        assert_eq!(ours_err, base_err, "{text}");
        assert_eq!(ours, base, "{text}");
    }
    let mut source =
        "component App\n  state tint = \"#5a6a6f\"\n  state white = \"#ffffff\"\n  view\n    column\n"
            .to_string();
    for (i, text) in refused.iter().enumerate() {
        let bound = text
            .replace('\\', "\\\\")
            .replace("#5a6a6f", "${tint}")
            .replace("#ffffff", "${white}");
        source += &format!("      box testId=\"r{i}\" background-color=`{bound}`\n");
    }
    let app_plan = contract::compile(&source).unwrap();
    let r = crate::Runner::boot(
        app_plan,
        (),
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let k = r.kernel();
    let lines: Vec<&str> = r.journal().filter(|l| l.contains("invalid")).collect();
    let want: Vec<String> = (0..refused.len())
        .map(|i| {
            let id = k
                .node_by_key(k.find_by_test_id(&format!("r{i}"))[0])
                .unwrap()
                .id;
            let mut shown = String::new();
            crate::json::untyped_json(&Value::str(refused[i]), &mut shown);
            format!("t=0 view {id}: invalid background-color value {shown}; unset")
        })
        .collect();
    assert_eq!(lines, want);
}

/// Differential against `origin/main`'s `set_style`: every value `set_style`
/// accepts or refuses without a resolvable `color-mix()` produces the exact
/// same `StyleProps` and `Result` through `set_plan_style`.
#[test]
fn non_mix_values_match_set_style_identically() {
    exact_kernel::style::link_all();
    let plan = exact_plan::Plan::default();
    for (row, text) in [
        (StyleId::BackgroundColor, "#5a6a6f"),
        (StyleId::BackgroundColor, "rgb(90 106 111 / 50%)"),
        (StyleId::BackgroundColor, "light-dark(#5a6a6f, #222222)"),
        (StyleId::BackgroundColor, "oklch(0.6 0.1 210)"),
        (StyleId::BackgroundColor, "hsl(none 50% 50%)"),
        (StyleId::BackgroundColor, "hsl(none 200% 50%)"),
        (StyleId::BackgroundColor, "hsl(200 150% 50%)"),
        (StyleId::BackgroundColor, "light-dark(hsl(none 200% 50%), #000)"),
        (StyleId::BackgroundColor, "not-a-colour"),
        (
            StyleId::BackgroundImage,
            "linear-gradient(90deg, #5a6a6f, #ffffff)",
        ),
        (
            StyleId::BackgroundImage,
            "linear-gradient(90deg, light-dark(#5a6a6f, #222222), #ffffff)",
        ),
        (
            StyleId::BackgroundImage,
            "linear-gradient(90deg in hsl, light-dark(hsl(200 150% 50%), hsl(none 50% 50%)), hsl(120 50% 50%))",
        ),
        (
            StyleId::BackgroundImage,
            "linear-gradient(rgb(none 0 0), white)",
        ),
        (StyleId::Fill, "url('#a') #ff0000"),
        (StyleId::Fill, "url('#color-mix(x') #ff0000"),
        (StyleId::FontFamily, "\"color-mix(in srgb, red, blue)\""),
        (StyleId::BoxShadow, "0 2px 4px rgba(0, 0, 0, 0.2)"),
    ] {
        let value = Value::str(text);
        let (mut base, mut ours) = (StyleProps::default(), StyleProps::default());
        let base_res = set_style(&mut base, row as u16, &value, 0);
        let ours_res = set_plan_style(&mut ours, row as u16, &value, &plan);
        assert_eq!(ours_res, base_res, "{text}");
        assert_eq!(ours, base, "{text}");
    }
}
