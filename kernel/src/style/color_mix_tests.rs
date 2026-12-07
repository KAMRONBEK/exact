use super::{resolve, resolve_layers};
use exact_color::{Parsed, Space};

// Rows of `color_mix_chromium.tsv` that match `in srgb` over two opaque sRGB
// colours summing to at least 100%.
// Browser: Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/159.0.8154.6 Safari/537.36
const CHROMIUM_SRGB_ROWS: [(&str, &str); 16] = [
    (
        "color-mix(in srgb, #5a6a6f 30%, #ffffff)",
        "color(srgb 0.805882 0.824706 0.830588)",
    ),
    (
        "color-mix(in srgb, #5a6a6f 30%, #000000)",
        "color(srgb 0.105882 0.124706 0.130588)",
    ),
    ("color-mix(in srgb, red, blue)", "color(srgb 0.5 0 0.5)"),
    (
        "color-mix(in srgb, 30% #5a6a6f, #ffffff 70%)",
        "color(srgb 0.805882 0.824706 0.830588)",
    ),
    (
        "color-mix(in srgb, #5a6a6f, #ffffff 70%)",
        "color(srgb 0.805882 0.824706 0.830588)",
    ),
    (
        "color-mix(in srgb, #5a6a6f+30%, #ffffff)",
        "color(srgb 0.805882 0.824706 0.830588)",
    ),
    (
        "color-mix(in srgb, #5a6a6f 3e1%, #ffffff)",
        "color(srgb 0.805882 0.824706 0.830588)",
    ),
    (
        "color-mix(in srgb, red+.5%, blue)",
        "color(srgb 0.005 0 0.995)",
    ),
    (
        "color-mix(in srgb, rgb(255 0 0)50%, blue)",
        "color(srgb 0.5 0 0.5)",
    ),
    ("color-mix(in srgb, red 0%, blue)", "color(srgb 0 0 1)"),
    ("color-mix(in srgb, red 100%, blue)", "color(srgb 1 0 0)"),
    ("color-mix(in srgb, red, blue 0%)", "color(srgb 1 0 0)"),
    ("color-mix(in srgb, red, blue 100%)", "color(srgb 0 0 1)"),
    (
        "color-mix(in srgb, red 80%, blue 40%)",
        "color(srgb 0.666667 0 0.333333)",
    ),
    (
        "color-mix(in srgb, red 80%, blue 80%)",
        "color(srgb 0.5 0 0.5)",
    ),
    (
        "color-mix(in srgb, red 100%, blue 100%)",
        "color(srgb 0.5 0 0.5)",
    ),
];

#[test]
fn chromium_srgb_rows_match_within_one_step() {
    let mut failures = Vec::new();
    for (expr, want_str) in CHROMIUM_SRGB_ROWS {
        let Some(Parsed::Wide(want_wide)) = exact_color::parse(want_str) else {
            panic!("invalid fixture colour: {want_str}");
        };
        let want = want_wide.srgb8();
        let Some(solid) = resolve(expr) else {
            failures.push(format!("{expr}: resolve returned None ({want_str})"));
            continue;
        };
        match exact_color::parse(&solid) {
            Some(Parsed::Legacy(got, got_wide)) => {
                let channel_diff = (0..3)
                    .map(|i| (got_wide.c[i] - want_wide.c[i]).abs())
                    .fold(0.0_f64, f64::max);
                if got_wide.space != Space::Srgb
                    || got_wide.alpha != 1.0
                    || got_wide.missing != [false; 4]
                    || channel_diff > 1e-6
                    || got.a != 1.0
                    || got.r.abs_diff(want.r) > 1
                    || got.g.abs_diff(want.g) > 1
                    || got.b.abs_diff(want.b) > 1
                {
                    failures.push(format!(
                        "{expr}: got {solid} ({got:?}), want {want_str} ({want:?})"
                    ));
                }
            }
            other => failures.push(format!(
                "{expr}: {solid:?} did not parse as legacy rgb(): {other:?}"
            )),
        }
        // In a gradient, the stop stays `rgb()` and the layer mask records both schemes.
        let grad_expr = format!("linear-gradient({expr}, white)");
        let want_grad = format!("linear-gradient({solid}, white)");
        if resolve_layers(&grad_expr) != Some((want_grad.clone(), [3, 0, 0, 0])) {
            failures.push(format!(
                "{grad_expr}: got {:?}, want Some(({want_grad:?}, [3, 0, 0, 0]))",
                resolve_layers(&grad_expr)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} Chromium rows failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn a_mix_of_two_opaque_srgb_colours_writes_unrounded_rgb() {
    for (text, want, bytes) in [
        (
            "color-mix(in srgb, #5a6a6f 30%, #ffffff)",
            "rgb(205.5 210.3 211.8)",
            [206, 210, 212],
        ),
        (
            "color-mix(in srgb, #5a6a6f 30%, #000000)",
            "rgb(27 31.8 33.3)",
            [27, 32, 33],
        ),
        (
            "COLOR-MIX(IN SRGB,#5A6A6F 30%,#FFFFFF)",
            "rgb(205.5 210.3 211.8)",
            [206, 210, 212],
        ),
        (
            "color-mix(\tin\nsrgb ,\x0c30%#5a6a6f ,\r\n#ffffff )",
            "rgb(205.5 210.3 211.8)",
            [206, 210, 212],
        ),
        (
            "color-mix(in srgb, red 80%, blue 40%)",
            "rgb(170 0 85)",
            [170, 0, 85],
        ),
        (
            "color-mix(in srgb, rgba(255, 0, 0, 1), rgb(0, 0, 255))",
            "rgb(127.5 0 127.5)",
            [128, 0, 128],
        ),
        (
            "color-mix(in srgb, #ff0000ff, #0000ffff)",
            "rgb(127.5 0 127.5)",
            [128, 0, 128],
        ),
        (
            "color-mix(in srgb, rgb(100% 0% 0% / 100%), blue)",
            "rgb(127.5 0 127.5)",
            [128, 0, 128],
        ),
        // Equal mix of `#000000` and `#0f0000` writes `rgb(7.5 0 0)` -> byte 8.
        (
            "color-mix(in srgb, #000000, #0f0000)",
            "rgb(7.5 0 0)",
            [8, 0, 0],
        ),
        // Identical endpoints stay exact bytes under fractional weights, and
        // exact decimal arithmetic keeps `252.5` -> byte 253.
        (
            "color-mix(in srgb, #030000 9.1%, #030000)",
            "rgb(3 0 0)",
            [3, 0, 0],
        ),
        (
            "color-mix(in srgb, #030000 0.2%, #fd0000)",
            "rgb(252.5 0 0)",
            [253, 0, 0],
        ),
        (
            "color-mix(in srgb, #fd0000 99.8%, #030000)",
            "rgb(252.5 0 0)",
            [253, 0, 0],
        ),
        (
            "color-mix(in srgb, #960000 14%, #000000)",
            "rgb(21 0 0)",
            [21, 0, 0],
        ),
        // Operands mix over their 8-bit `Parsed::Legacy` RGB bytes.
        (
            "color-mix(in srgb, rgb(0.6 0 0), black)",
            "rgb(0.5 0 0)",
            [1, 0, 0],
        ),
        (
            "color-mix(in srgb, rgb(50% 0% 0%) 50%, black)",
            "rgb(64 0 0)",
            [64, 0, 0],
        ),
        // Exact decimal weights keep equal weights symmetric and omitted
        // complements identical to explicit complements (matching Chromium 159).
        (
            "color-mix(in srgb, red 50.2%, blue 50.2%)",
            "rgb(127.5 0 127.5)",
            [128, 0, 128],
        ),
        (
            "color-mix(in srgb, black 64.4%, #7d0000)",
            "rgb(44.5 0 0)",
            [45, 0, 0],
        ),
        (
            "color-mix(in srgb, black 64.4%, #7d0000 35.6%)",
            "rgb(44.5 0 0)",
            [45, 0, 0],
        ),
        (
            "color-mix(in srgb, #7d0000, black 64.4%)",
            "rgb(44.5 0 0)",
            [45, 0, 0],
        ),
        (
            "color-mix(in srgb, #000000 90.3%, #1a0000 30.1%)",
            "rgb(6.5 0 0)",
            [7, 0, 0],
        ),
        (
            "color-mix(in srgb, red 50.20000000000000000000%, blue 50.20000000000000000000%)",
            "rgb(127.5 0 127.5)",
            [128, 0, 128],
        ),
        // Tiny weights serialize concisely and parse back cleanly.
        (
            "color-mix(in srgb, #010000 1e-300%, #000000 100%)",
            "rgb(1e-302 0 0)",
            [0, 0, 0],
        ),
        // High-precision weights that are exact boundary multiples or sum to >= 100%.
        (
            "color-mix(in srgb, red 100.000000000000000000000%, blue)",
            "rgb(255 0 0)",
            [255, 0, 0],
        ),
        (
            "color-mix(in srgb, red -0%, blue 100%)",
            "rgb(0 0 255)",
            [0, 0, 255],
        ),
        (
            "color-mix(in srgb, red 0e999999999999999999999%, blue 100%)",
            "rgb(0 0 255)",
            [0, 0, 255],
        ),
        (
            "color-mix(in srgb, red 1e-350%, blue 100%)",
            "rgb(0 0 255)",
            [0, 0, 255],
        ),
        (
            "color-mix(in srgb, red 99.9999999999999999999%, blue 1e-19%)",
            "rgb(255 0 2.55e-19)",
            [255, 0, 0],
        ),
        // High-precision omitted complements derive from exact decimal digits
        // before `f64` conversion, matching explicit complements.
        (
            "color-mix(in srgb, black 64.39999999999999999999%, #7d0000)",
            "rgb(44.5 0 0)",
            [45, 0, 0],
        ),
        (
            "color-mix(in srgb, black 64.39999999999999999999%, #7d0000 35.60000000000000000001%)",
            "rgb(44.5 0 0)",
            [45, 0, 0],
        ),
        (
            "color-mix(in srgb, #7d0000, black 64.39999999999999999999%)",
            "rgb(44.5 0 0)",
            [45, 0, 0],
        ),
        (
            "color-mix(in srgb, #7d0000 35.60000000000000000001%, black)",
            "rgb(44.5 0 0)",
            [45, 0, 0],
        ),
        (
            "color-mix(in srgb, black 99.9999999999999999999%, red)",
            "rgb(2.55e-19 0 0)",
            [0, 0, 0],
        ),
        (
            "color-mix(in srgb, black 1e-350%, red)",
            "rgb(255 0 0)",
            [255, 0, 0],
        ),
    ] {
        let got = resolve(text).unwrap_or_else(|| panic!("{text}: returned None"));
        assert_eq!(got, want, "{text}");
        let Some(Parsed::Legacy(c, w)) = exact_color::parse(&got) else {
            panic!("{text}: {got:?} did not parse as legacy rgb()");
        };
        assert_eq!(w.space, Space::Srgb, "{text}");
        assert_eq!([c.r, c.g, c.b], bytes, "{text}");
        assert_eq!(c.a, 1.0, "{text}");
    }
    // High-precision decimal weights stay on the exact side of half-byte boundaries.
    for (text, want_bytes) in [
        (
            "color-mix(in srgb, red 49.99999999999999%, blue 50.00000000000001%)",
            [127, 0, 128],
        ),
        (
            "color-mix(in srgb, red 49.9999999999999999999%, blue 50.0000000000000000001%)",
            [127, 0, 128],
        ),
        (
            "color-mix(in srgb, red 49.9999999999999999999%, blue)",
            [127, 0, 128],
        ),
        (
            "color-mix(in srgb, #010000 49.9999999999999999%, #000000)",
            [0, 0, 0],
        ),
        (
            "color-mix(in srgb, #000000 49.9999999999999999%, #010000)",
            [1, 0, 0],
        ),
    ] {
        let got = resolve(text).unwrap_or_else(|| panic!("{text}: returned None"));
        let Some(Parsed::Legacy(c, _)) = exact_color::parse(&got) else {
            panic!("{text}: {got:?} did not parse as legacy rgb()");
        };
        assert_eq!([c.r, c.g, c.b], want_bytes, "{text} -> {got}");
    }
    // EOF closes an open CSS function ("consume a function").
    assert_eq!(
        resolve("color-mix(in srgb, red, blue"),
        Some("rgb(127.5 0 127.5)".into())
    );
}

#[test]
fn exact_decimal_ratios_and_long_complements_round_accurately() {
    // Exact 1:3 ratio beyond 18 fractional digits (and beyond u128) evaluates to exact 1.5 -> byte 2.
    let exact_21 =
        "color-mix(in srgb, #060000 25.4000000000000000001%, black 76.2000000000000000003%)";
    assert_eq!(resolve(exact_21), Some("rgb(1.5 0 0)".into()));
    let exact_50 = format!(
        "color-mix(in srgb, #060000 25.4{}1%, black 76.2{}3%)",
        "0".repeat(48),
        "0".repeat(48)
    );
    assert_eq!(resolve(&exact_50), Some("rgb(1.5 0 0)".into()));
    // Slightly under 1:3 stays strictly below 1.5 -> byte 1.
    let under = resolve(
        "color-mix(in srgb, #060000 25.4000000000000000001%, black 76.2000000000000000004%)",
    )
    .unwrap();
    let Some(Parsed::Legacy(c, _)) = exact_color::parse(&under) else {
        panic!("invalid rgb: {under}");
    };
    assert_eq!([c.r, c.g, c.b], [1, 0, 0], "{under}");

    // Huge fractional digit count (655,360 zeros) never overflows exponent parsing.
    let long = format!("color-mix(in srgb, red 50.{}1%, blue)", "0".repeat(655_360));
    let got = resolve(&long).expect("long omitted complement must resolve");
    let Some(Parsed::Legacy(c, _)) = exact_color::parse(&got) else {
        panic!("invalid rgb: {got}");
    };
    assert_eq!([c.r, c.g, c.b], [128, 0, 127], "{got}");

    let long_eq = format!(
        "color-mix(in srgb, red 50.{z}1%, blue 50.{z}1%)",
        z = "0".repeat(655_360)
    );
    assert_eq!(resolve(&long_eq), Some("rgb(127.5 0 127.5)".into()));

    // Huge integer/fractional mantissa cancelled by an opposite exponent stays
    // valid without failing an intermediate `f64` parse; >100% and negative stay refused.
    let z = "0".repeat(655_360);
    assert_eq!(
        resolve(&format!("color-mix(in srgb, red 50{z}e-655360%, blue)")),
        Some("rgb(127.5 0 127.5)".into())
    );
    assert_eq!(
        resolve(&format!("color-mix(in srgb, red 0.{z}5e655362%, blue)")),
        Some("rgb(127.5 0 127.5)".into())
    );
    assert_eq!(
        resolve(&format!("color-mix(in srgb, red 100{z}e-655360%, blue)")),
        Some("rgb(255 0 0)".into())
    );
    assert_eq!(
        resolve("color-mix(in srgb, red 0e+99999999999999999999%, blue 100%)"),
        Some("rgb(0 0 255)".into())
    );
    assert_eq!(
        resolve(&format!(
            "color-mix(in srgb, red 100{}1e-655360%, blue)",
            "0".repeat(655_359)
        )),
        None
    );
    assert_eq!(
        resolve(&format!("color-mix(in srgb, red -50{z}e-655360%, blue)")),
        None
    );
    for bad in [
        "color-mix(in srgb, red 5.%, blue)",
        "color-mix(in srgb, red .%, blue)",
        "color-mix(in srgb, red ..5%, blue)",
        "color-mix(in srgb, red 5.e5%, blue)",
        "color-mix(in srgb, red .e5%, blue)",
        "color-mix(in srgb, red e5%, blue)",
        "color-mix(in srgb, red 1e%, blue)",
        "color-mix(in srgb, red 1e+%, blue)",
        "color-mix(in srgb, red 1.2.3%, blue)",
        "color-mix(in srgb, red 1e2e3%, blue)",
        "color-mix(in srgb, red +-50%, blue)",
    ] {
        assert_eq!(resolve(bad), None, "{bad}");
    }
}

#[test]
fn each_call_in_a_value_is_written_in_its_place() {
    let rgb = "rgb(127.5 0 127.5)";
    let unread = "color-mix(in srgb, surface 9%, red)";
    for (text, want, layers) in [
        (
            "light-dark(color-mix(in srgb, red, blue), #000)".to_string(),
            format!("light-dark({rgb}, #000)"),
            [1, 0, 0, 0],
        ),
        (
            "drop-shadow(0 2px 4px color-mix(in srgb, red, blue))".to_string(),
            format!("drop-shadow(0 2px 4px {rgb})"),
            [3, 0, 0, 0],
        ),
        (
            format!("linear-gradient({unread}, color-mix(in srgb, red, blue) 40%)"),
            format!("linear-gradient({unread}, {rgb} 40%)"),
            [3, 0, 0, 0],
        ),
        (
            "LINEAR-GRADIENT(90deg, light-dark(color-mix(in srgb, red, blue), #000), white)"
                .to_string(),
            format!("LINEAR-GRADIENT(90deg, light-dark({rgb}, #000), white)"),
            [1, 0, 0, 0],
        ),
        (
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), blue)"
                .to_string(),
            "linear-gradient(90deg, light-dark(rgb(255 0 0), red), blue)".to_string(),
            [1, 0, 0, 0],
        ),
        (
            "linear-gradient(90deg, light-dark(red, color-mix(in srgb, red, red)), blue)"
                .to_string(),
            "linear-gradient(90deg, light-dark(red, rgb(255 0 0)), blue)".to_string(),
            [2, 0, 0, 0],
        ),
        (
            "linear-gradient(90deg, light-dark(rgb(255, 0, 0), color-mix(in srgb, red, red)), blue)"
                .to_string(),
            "linear-gradient(90deg, light-dark(rgb(255, 0, 0), rgb(255 0 0)), blue)".to_string(),
            [2, 0, 0, 0],
        ),
        (
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), color-mix(in srgb, blue, blue)), white)"
                .to_string(),
            "linear-gradient(90deg, light-dark(rgb(255 0 0), rgb(0 0 255)), white)".to_string(),
            [3, 0, 0, 0],
        ),
        (
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), light-dark(blue, color-mix(in srgb, blue, blue)))"
                .to_string(),
            "linear-gradient(90deg, light-dark(rgb(255 0 0), red), light-dark(blue, rgb(0 0 255)))"
                .to_string(),
            [3, 0, 0, 0],
        ),
        (
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), blue), linear-gradient(color-mix(in srgb, red, blue), white)"
                .to_string(),
            format!(
                "linear-gradient(90deg, light-dark(rgb(255 0 0), red), blue), linear-gradient({rgb}, white)"
            ),
            [1, 3, 0, 0],
        ),
        (
            "linear-gradient(90deg, light-dark(color-mix(in srgb, red, red), red), blue), linear-gradient(90deg, light-dark(red, color-mix(in srgb, blue, blue)), white)"
                .to_string(),
            "linear-gradient(90deg, light-dark(rgb(255 0 0), red), blue), linear-gradient(90deg, light-dark(red, rgb(0 0 255)), white)"
                .to_string(),
            [1, 2, 0, 0],
        ),
        (
            "linear-gradient(red, blue), linear-gradient(color-mix(in srgb, red, blue), white)"
                .to_string(),
            format!("linear-gradient(red, blue), linear-gradient({rgb}, white)"),
            [0, 3, 0, 0],
        ),
        (
            "repeating-linear-gradient(45deg, color-mix(in srgb, red, blue) 0px, white 20px)"
                .to_string(),
            format!("repeating-linear-gradient(45deg, {rgb} 0px, white 20px)"),
            [3, 0, 0, 0],
        ),
        (
            "radial-gradient(circle 40px at left top, color-mix(in srgb, red, blue), white)"
                .to_string(),
            format!("radial-gradient(circle 40px at left top, {rgb}, white)"),
            [3, 0, 0, 0],
        ),
        (
            "conic-gradient(from 90deg at 50% 50%, color-mix(in srgb, red, blue), white)"
                .to_string(),
            format!("conic-gradient(from 90deg at 50% 50%, {rgb}, white)"),
            [3, 0, 0, 0],
        ),
        (
            "url(\"color-mix(\") 'color-mix(' color-mix(in srgb, red, blue)".to_string(),
            format!("url(\"color-mix(\") 'color-mix(' {rgb}"),
            [3, 0, 0, 0],
        ),
        (
            "\"color-mix(in srgb, red, blue)\" color-mix(in srgb, red, blue)".to_string(),
            format!("\"color-mix(in srgb, red, blue)\" {rgb}"),
            [3, 0, 0, 0],
        ),
        (
            "url(#absent\\() color-mix(in srgb, red, blue)".to_string(),
            format!("url(#absent\\() {rgb}"),
            [3, 0, 0, 0],
        ),
        // An escaped newline continues a string (CSS Syntax 3 §4.3.5).
        (
            "url(\"#a\\\r\n)\") color-mix(in srgb, red, blue)".to_string(),
            format!("url(\"#a\\\r\n)\") {rgb}"),
            [3, 0, 0, 0],
        ),
        (
            "url(\"a\" color-mix(in srgb, red, blue)) color-mix(in srgb, red, blue)".to_string(),
            format!("url(\"a\" color-mix(in srgb, red, blue)) {rgb}"),
            [3, 0, 0, 0],
        ),
        // Web-only `-exact-platform-color()` and `var()` role fallbacks are skipped
        // verbatim and do not mark their layer as modern.
        (
            "linear-gradient(-exact-platform-color(web color-mix(in srgb, red, blue), red), blue), linear-gradient(color-mix(in srgb, white, black), white)".to_string(),
            "linear-gradient(-exact-platform-color(web color-mix(in srgb, red, blue), red), blue), linear-gradient(rgb(127.5 127.5 127.5), white)".to_string(),
            [0, 3, 0, 0],
        ),
        (
            "linear-gradient(var(--exact-label, color-mix(in srgb, red, blue)), blue), linear-gradient(color-mix(in srgb, white, black), white)".to_string(),
            "linear-gradient(var(--exact-label, color-mix(in srgb, red, blue)), blue), linear-gradient(rgb(127.5 127.5 127.5), white)".to_string(),
            [0, 3, 0, 0],
        ),
    ] {
        assert_eq!(resolve_layers(&text), Some((want, layers)), "{text}");
    }
}

#[test]
fn a_call_outside_the_form_is_left_as_written() {
    for text in [
        "#5a6a6f",
        "color-mix(red, blue)",
        "color-mix(in oklab, red, blue)",
        "color-mix(in srgb-linear, red, blue)",
        "color-mix(in hsl, red, blue)",
        "color-mix(in srgb shorter hue, red, blue)",
        "color-mix(in srgb longer hue, red, blue)",
        "color-mix(in nowhere, red, blue)",
        "color-mix(in srgb, #5a6a6f80, #ffffff)",
        "color-mix(in srgb, rgb(0 0 0 / 50%), #ffffff)",
        "color-mix(in srgb, red, transparent)",
        "color-mix(in srgb, hsl(0 100% 50%), blue)",
        "color-mix(in srgb, hwb(0 0% 0%), blue)",
        "color-mix(in srgb, color(srgb 1 0 0), blue)",
        "color-mix(in srgb, color(display-p3 1 0 0), blue)",
        "color-mix(in srgb, rgb(none 0 0), blue)",
        "color-mix(in srgb, rgb(255 0 0 / none), blue)",
        "color-mix(in srgb, color-mix(in srgb, red, blue), white)",
        "color-mix(in srgb, #5a6a6f 9%, surface)",
        "color-mix(in srgb, #5a6a6f 9%, AccentColor)",
        "color-mix(in srgb, #5a6a6f 9%, -exact-label)",
        "color-mix(in srgb, #5a6a6f 9%, currentcolor)",
        "color-mix(in srgb, #5a6a6f 9%, light-dark(#ffffff, #000000))",
        "color-mix(in srgb, #5a6a6f calc(30%), #ffffff)",
        "color-mix(in srgb, #5a6a6f /* tint */ 30%, #ffffff)",
        "color-mix(in srgb, rgb(255 /* c */ 0 0), blue)",
        "color-mix(in srgb, #5a6a6f, #ffffff, #000000)",
        "color-mix(#5a6a6f)",
        "color-mix(in srgb, #5a6a6f, , #ffffff)",
        "color-mix(in srgb, #5a6a6f 101%, #ffffff)",
        "color-mix(in srgb, #5a6a6f -1%, #ffffff)",
        "color-mix(in srgb, #5a6a6f 30% 30%, #ffffff)",
        "color-mix(in srgb, red 30%, blue 30%)",
        "color-mix(in srgb, red 0%, blue 0%)",
        "color-mix(in srgb, red -0%, blue -0%)",
        "color-mix(in srgb, red 49.9%, blue 50%)",
        "color-mix(in srgb, red 49.99999999999999%, blue 50%)",
        "color-mix(in srgb, red 49.9999999999999999999%, blue 50%)",
        "color-mix(in srgb, red 49.9999999999999999999%, blue 50.00000000000000000009%)",
        "color-mix(in srgb, red 100.000000000000001%, blue)",
        "color-mix(in srgb, red 100.000000000000000000001%, blue)",
        "color-mix(in srgb, red 1.00000000000000000001e2%, blue)",
        "color-mix(in srgb, red -1e-350%, blue 100%)",
        "color-mix(in srgb, red -0.000000000000000000001%, blue)",
        "color-mix(in srgb, red 99.9999999999999999999%, blue 0%)",
        "color-mix(in srgb, red 99.9999999999999999999%, blue 1e-20%)",
        "color-mix(in srgb, red 99.9999999999999999999%, blue 1e-350%)",
        "color-mix(in srgb, red 1e1000%, blue)",
        "color-mix(in srgb, red 0%, blue 25%)",
        "color-mix(in s\\72 gb, red, blue)",
        "color-mix(i\\6e  srgb, red, blue)",
        "color-mix(in srgb, r\\65 d, blue)",
        "color-mix(in srgb, r\\67 b(255 0 0), blue)",
        "color-mix(in srgb, #5a6a6f30%, #ffffff)",
        "color-mix(in srgb, red-30%, blue)",
        "color-mix(in srgb, red, rgb(0 0 255",
        "color-mix (in srgb, red, blue)",
        "-exact-color-mix(in srgb, red, blue)",
        "linear-gradient(color-mix(in oklab, red, blue), white)",
        "\"color-mix(in srgb, red, blue)\"",
        "'color-mix(in srgb, red, blue)'",
        "\"a\\\r\ncolor-mix(in srgb, red, blue)\"",
        "/* color-mix(in srgb, red, blue) */",
        "url(color-mix(in srgb, red, blue))",
        "url('color-mix(in srgb, red, blue)')",
        "url(\"a\" color-mix(in srgb, red, blue))",
        "URL(\"a\" color-mix(in srgb, red, blue))",
        "url(#a\\) color-mix(in srgb, red, blue)",
        "-exact-platform-color(web color-mix(in srgb, red, blue), red)",
        "var(--exact-label, color-mix(in srgb, red, blue))",
    ] {
        assert_eq!(resolve(text), None, "{text}");
    }
    let deep = format!(
        "{}color-mix(in srgb, red, blue){}",
        "(".repeat(64),
        ")".repeat(64)
    );
    assert_eq!(resolve(&deep), None);
    // Nested gradients inside `light-dark()` never trigger exponential rescans.
    let nested = format!(
        "{}color-mix(in srgb, red, red){}",
        "linear-gradient(light-dark(".repeat(14),
        ", red), blue)".repeat(14)
    );
    assert!(resolve(&nested).is_some());
}
