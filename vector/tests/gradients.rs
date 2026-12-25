use exact_vector::{
    bake_uikit,
    lower::{lower_plan, Lowered},
    record::{Dynamic, Paint},
};

const DRAWING: &str = include_str!("gradients/app.contract");

fn compile(source: &str) -> exact_plan::Plan {
    contract::compile(source).unwrap()
}

fn app(svg: &str, body: &str) -> String {
    format!("component App:\n  state hot = false\n  view:\n    svg {svg}:\n{body}")
}

/// One 40 by 20 rectangle at (10, 20), painted by `gradient`, in a drawing 200 wide and 100 high.
fn rect(gradient: &str, paint: &str) -> String {
    let body = format!(
        "      rect x=10 y=20 width=40 height=20 {paint}\n      {gradient}:\n        stop stop-color=\"red\"\n        stop offset=1 stop-color=\"blue\" stop-opacity=0.5\n"
    );
    app(r#"width=200 height=100 viewBox="0 0 200 100""#, &body)
}

fn lower(source: &str) -> Lowered {
    let (mut records, issues) = lower_plan(&compile(source), None);
    assert!(issues.is_empty(), "{source}\n{issues:?}");
    records.remove(0)
}

const FILL: &str = "fill=\"url(#g)\"";

#[test]
fn only_uikit_bakes_gradients() {
    let plan = compile(DRAWING);
    let bytes = bake_uikit(&plan).unwrap();
    assert_eq!(bytes[12] & 16, 16);
    assert!(!bytes.windows(6).any(|w| w == b"shared"), "no id reaches the host");
    assert!(exact_vector::record::decode_runtime(&bytes[12..]).is_err());
    for bake in [exact_vector::bake, exact_vector::bake_android, exact_vector::bake_appkit] {
        assert!(bake(&plan).unwrap_err().contains("radient"));
    }
    let solid = compile(include_str!("../../apps/apple-vectors/app.contract"));
    assert_eq!(bake_uikit(&solid).unwrap(), exact_vector::bake_appkit(&solid).unwrap());
}

#[test]
fn units_and_percentages_resolve_to_the_shape() {
    let cases = [
        // The box is x 10, y 20, w 40, h 20; the first column is the gradient's end minus its start.
        ("linearGradient id=\"g\"", [40.0, 0.0, 0.0, 20.0, 10.0, 20.0]),
        ("linearGradient id=\"g\" x2=0 y2=\"100%\"", [0.0, 20.0, -40.0, 0.0, 10.0, 20.0]),
        ("linearGradient id=\"g\" x1=0.25 x2=\"75%\"", [20.0, 0.0, 0.0, 10.0, 20.0, 20.0]),
        ("linearGradient id=\"g\" gradientUnits=\"userSpaceOnUse\" x2=\"50%\"", [100.0, 0.0, 0.0, 100.0, 0.0, 0.0]),
        ("linearGradient id=\"g\" gradientUnits=\"userSpaceOnUse\" x1=5 x2=9 y2=0", [4.0, 0.0, 0.0, 4.0, 5.0, 0.0]),
        ("linearGradient id=\"g\" gradientTransform=\"translate(0.5 0)\"", [40.0, 0.0, 0.0, 20.0, 30.0, 20.0]),
        ("radialGradient id=\"g\"", [20.0, 0.0, 0.0, 10.0, 30.0, 30.0]),
        ("radialGradient id=\"g\" cx=0 cy=\"100%\" r=1", [40.0, 0.0, 0.0, 20.0, 10.0, 40.0]),
        (
            "radialGradient id=\"g\" gradientUnits=\"userSpaceOnUse\" cx=7 cy=\"10%\" r=3",
            [3.0, 0.0, 0.0, 3.0, 7.0, 10.0],
        ),
    ];
    for (gradient, matrix) in cases {
        let drawing = lower(&rect(gradient, FILL));
        let [g] = &drawing.gradients[..] else { panic!("{gradient}") };
        let near = g.matrix.iter().zip(matrix).all(|(a, b)| (a - b).abs() < 1e-4);
        assert!(near, "{gradient}: {:?}", g.matrix);
        assert_eq!(g.radial, gradient.starts_with("radial"));
        assert_eq!(g.stops.iter().map(|s| (s.offset, s.opacity)).collect::<Vec<_>>(), [(0.0, 1.0), (1.0, 0.5)]);
        assert_eq!(g.stops[0].paint, Paint::Color { light: 0xff00_00ff, dark: 0xff00_00ff });
    }
    // A radius percentage measures the viewport's diagonal.
    let g = &lower(&rect("radialGradient id=\"g\" gradientUnits=\"userSpaceOnUse\" r=\"10%\"", FILL)).gradients[0];
    assert!((g.matrix[0] - 0.1 * (25_000f32).sqrt()).abs() < 1e-3);
}

#[test]
fn a_gradient_without_length_is_its_last_colour() {
    let blue = Paint::Color { light: 0x0000_ffff, dark: 0x0000_ffff };
    for gradient in ["linearGradient id=\"g\" x2=0", "radialGradient id=\"g\" r=0"] {
        let drawing = lower(&rect(gradient, FILL));
        let shape = drawing.record.nodes[0].shape.as_ref().unwrap();
        assert!(drawing.gradients.is_empty());
        assert_eq!((shape.fill, shape.fill_opacity), (blue, 0.5), "{gradient}");
    }
    let one = rect("linearGradient id=\"g\"", "stroke=\"url(#g)\" fill=\"none\" stroke-opacity=0.5")
        .replace("        stop stop-color=\"red\"\n", "");
    let shape = lower(&one).record.nodes[0].shape.clone().unwrap();
    assert_eq!((shape.fill, shape.stroke, shape.stroke_opacity), (Paint::None, blue, 0.25));
    let none = app("width=8 height=8", "      linearGradient id=\"g\"\n      rect width=4 height=4 fill=\"url(#g)\"\n");
    let flat = rect("linearGradient id=\"g\"", FILL).replace("height=20 fill", "height=0 fill");
    let singular = rect("linearGradient id=\"g\" gradientTransform=\"scale(0 1)\"", FILL);
    for source in [none, flat, singular] {
        let drawing = lower(&source);
        assert!(drawing.gradients.is_empty(), "{source}");
        assert!(drawing.record.nodes.iter().all(|n| n.shape.as_ref().is_none_or(|s| s.fill == Paint::None)));
    }
}

#[test]
fn a_second_paint_or_a_clip_takes_a_layer_of_its_own() {
    let gradient = "linearGradient id=\"g\"";
    for (paint, painted) in [
        (FILL, &[(None, 0)][..]),
        ("fill=\"none\" stroke=\"url(#g)\"", &[(None, 0)]),
        ("fill=\"url(#g)\" stroke=\"red\"", &[(Some(0), 1)]),
        ("fill=\"red\" stroke=\"url(#g)\"", &[(Some(0), 2)]),
        ("fill=\"url(#g)\" stroke=\"url(#g)\"", &[(Some(0), 1), (Some(0), 2)]),
        ("fill=\"url(#g)\" opacity=0.5 stroke=\"red\" transform=\"scale(2)\"", &[(Some(0), 1)]),
    ] {
        let drawing = lower(&rect(gradient, paint));
        let nodes = &drawing.record.nodes;
        let seen: Vec<_> =
            drawing.gradients.iter().map(|g| (nodes[usize::from(g.node)].parent, usize::from(g.node))).collect();
        assert_eq!(seen, painted, "{paint}");
        // The opacity and transform apply to both paints together.
        assert!(nodes[1..].iter().all(|n| n.opacity == 1.0 && n.transform.is_none()));
        if paint.contains("opacity") {
            assert_eq!((nodes[0].opacity, nodes[0].transform.is_some()), (0.5, true));
        }
    }
    let clip = "      clipPath id=\"c\":\n        circle r=9\n";
    let drawing = lower(&(rect(gradient, "fill=\"url(#g)\" clip-path=\"url(#c)\"") + clip));
    assert!(drawing.clips.contains_key(&0));
    assert_eq!(drawing.gradients[0].node, 1);

    let bound = lower(&rect(gradient, "fill=\"url(#g)\" stroke=\"red\" stroke-width=(hot ? 2 : 1)"));
    assert_eq!(bound.record.rows[0].what, Dynamic::StrokeWidth(2));
}

#[test]
fn stops_keep_their_order_and_colours() {
    let source = app(
        "width=8 height=8 color=(hot ? \"red\" : \"blue\")",
        r##"      linearGradient id="g" color="lime":
        stop offset=0.6 stop-color="light-dark(#111111, #eeeeee)"
        stop offset=0.2 stop-color="currentColor"
        stop offset=7 stop-color="currentColor" color="aqua"
      linearGradient id="h":
        stop stop-color="currentColor"
        stop offset=1
      g fill="url(#g)":
        rect width=4 height=4
        rect width=4 height=4 fill="url(#h)"
"##,
    );
    let drawing = lower(&source);
    let [g, h] = &drawing.gradients[..] else { panic!() };
    let solid = |c| Paint::Color { light: c, dark: c };
    assert_eq!(
        g.stops.iter().map(|s| (s.offset, s.paint)).collect::<Vec<_>>(),
        [
            (0.6, Paint::Color { light: 0x1111_11ff, dark: 0xeeee_eeff }),
            (0.6, solid(0x00ff_00ff)),
            (1.0, solid(0x00ff_ffff))
        ]
    );
    assert_eq!(h.stops[0].paint, Paint::Row(0), "a live colour stays live");
    assert_eq!(h.stops[1].paint, solid(0xff));
}

#[test]
fn what_a_gradient_cannot_draw_is_refused_by_name() {
    let linear = "linearGradient id=\"g\"";
    let radial = "radialGradient id=\"g\"";
    let cases = [
        (linear.into(), "fill=\"url(#other)\"", "missing gradient \"other\""),
        (linear.into(), "fill=\"url(#g) red\"", "fallback colour"),
        (linear.into(), "fill=\"url(#g) rgb(255, 0, 0)\"", "fallback colour"),
        (linear.into(), "fill=\"red\"", "unused"),
        ("linearGradient".into(), "fill=\"red\"", "without a literal id"),
        (format!("{linear} spreadMethod=\"reflect\""), FILL, "spread-method"),
        (format!("{linear} gradientTransform=\"turn(4)\""), FILL, "gradient-transform"),
        (format!("{linear} x1=(hot ? 1 : 0)"), FILL, "x1"),
        (format!("{linear} x1=\"50px%\""), FILL, "x1"),
        (format!("{radial} fx=0.2"), FILL, "fx"),
        (format!("{radial} fr=0.2"), FILL, "fr"),
        (format!("{radial} cx=(hot ? 1 : 0)"), FILL, "cx"),
        (format!("{linear} gradientTransform=\"scale(1000000)\""), FILL, "coordinate range"),
        (linear.into(), "fill=\"url(#g)\" rx=2 stroke=\"url(#g)\" stroke-width=(hot ? 2 : 1)", "bound stroke"),
    ];
    let check = |source: &str, expected: &str, drawn: usize| {
        let plan = compile(source);
        let (records, issues) = lower_plan(&plan, None);
        assert_eq!(records.len(), drawn, "{source}");
        assert!(issues.iter().any(|r| r.what.contains(expected) && !r.fix.is_empty()), "{source}\n{issues:?}");
        assert!(bake_uikit(&plan).is_err());
    };
    for (gradient, paint, expected) in cases {
        check(&rect(&gradient, paint), expected, 0);
    }
    let good = rect(linear, FILL);
    for (from, to, expected) in [
        ("stop-color=\"red\"", "stop-color=(hot ? \"red\" : \"blue\")", "stop-color"),
        ("stop-opacity=0.5", "stop-opacity=(hot ? 1 : 0)", "stop-opacity"),
        ("offset=1", "offset=(hot ? 1 : 0)", "offset"),
        ("viewBox=\"0 0 200 100\"", "", "without a viewBox"),
    ] {
        let source = if from.starts_with("viewBox") {
            good.replace("id=\"g\"", "id=\"g\" gradientUnits=\"userSpaceOnUse\"")
        } else {
            good.clone()
        };
        assert!(source.contains(from));
        check(&source.replace(from, to), expected, 0);
    }
    check(&(good + "      radialGradient id=\"g\"\n"), "duplicate id", 0);
    // An id belongs to the svg that holds it.
    let two = "component App:
  view:
    column:
      svg:
        linearGradient id=\"g\"
        circle r=1 fill=\"url(#g)\"
      svg:
        circle r=1 fill=\"url(#g)\"
";
    check(two, "missing gradient", 1);
    let circle = "      circle r=(hot ? 1 : 2) fill=\"url(#g)\"\n      linearGradient id=\"g\"\n";
    check(&app("width=8 height=8", circle), "bound geometry", 0);
}
