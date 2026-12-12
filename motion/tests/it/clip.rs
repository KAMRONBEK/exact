//! A box's `clip-path` under `transition` (LLP 1003.003): two `path()` clips
//! with the same fill rule and commands, and two basic shapes of one kind,
//! move number by number; any other pair changes at once, and a clip the
//! kernel stops sending stops.

use exact_motion::{ClipValue, Engine, PathCommand, PathValue, Property, Transitions};

const NODE: u64 = 7;

fn clip(even_odd: bool, cmds: &[(u8, &[f64])]) -> ClipValue {
    let path = PathValue(
        cmds.iter()
            .map(|(verb, args)| {
                let mut a = [0.0; 7];
                a[..args.len()].copy_from_slice(args);
                PathCommand {
                    verb: *verb,
                    args: a,
                }
            })
            .collect(),
    );
    ClipValue::Path { even_odd, path }
}

/// A balloon's body and tail, the tail grown (`tip` 48) or collapsed to its
/// origin (`tip` 40).
fn balloon(tip: f64) -> ClipValue {
    clip(
        false,
        &[
            (b'M', &[0.0, 0.0]),
            (b'H', &[120.0]),
            (b'V', &[40.0]),
            (b'H', &[0.0]),
            (b'Z', &[]),
            (b'M', &[104.0, 40.0]),
            (b'L', &[120.0, 40.0]),
            (b'L', &[120.0, tip]),
            (b'Z', &[]),
        ],
    )
}

fn engine(transition: &str) -> Engine {
    let mut e = Engine::new();
    e.set_transitions(NODE, Transitions::parse(transition).unwrap())
        .unwrap();
    e.observe_clip(NODE, Some(balloon(48.0)), true);
    e
}

fn shown(e: &Engine) -> Option<String> {
    e.presented_clip(NODE).map(|c| c.to_css())
}

#[test]
fn a_matched_clip_moves_under_clip_path_and_all_and_settles_on_the_row() {
    exact_motion::link_transitions();
    for transition in ["clip-path 400ms linear", "all 400ms linear"] {
        let mut e = engine(transition);
        assert_eq!(shown(&e), None, "first seen: no transition");
        e.observe_clip(NODE, Some(balloon(40.0)), false);
        e.advance(0.2).unwrap();
        assert_eq!(
            shown(&e).as_deref(),
            Some("path('M0 0H120V40H0ZM104 40L120 40L120 44Z')"),
            "the tail half way to its origin"
        );
        assert!(e.frame().iter().any(|p| p.property == Property::ClipPath));
        e.advance(0.4).unwrap();
        assert_eq!(shown(&e), None, "settled: the row shows");
        assert!(e.quiescent());
    }
}

#[test]
fn a_clip_that_does_not_interpolate_changes_at_once() {
    exact_motion::link_transitions();
    let lines = clip(
        false,
        &[
            (b'M', &[0.0, 0.0]),
            (b'L', &[120.0, 0.0]),
            (b'L', &[120.0, 40.0]),
            (b'Z', &[]),
        ],
    );
    let horizontal = clip(
        false,
        &[
            (b'M', &[0.0, 0.0]),
            (b'H', &[120.0]),
            (b'L', &[120.0, 40.0]),
            (b'Z', &[]),
        ],
    );
    let even_odd = match lines.clone() {
        ClipValue::Path { path, .. } => ClipValue::Path {
            even_odd: true,
            path,
        },
        _ => unreachable!(),
    };
    for next in [horizontal, even_odd] {
        let mut e = Engine::new();
        e.set_transitions(NODE, Transitions::parse("clip-path 400ms linear").unwrap())
            .unwrap();
        e.observe_clip(NODE, Some(lines.clone()), true);
        e.observe_clip(NODE, Some(next), false);
        assert_eq!(
            shown(&e),
            None,
            "`H` against `L`, or another fill rule: at once"
        );
        assert!(!e.is_active(NODE, Property::ClipPath));
    }
}

#[test]
fn a_clip_the_kernel_stops_sending_stops_its_transition() {
    exact_motion::link_transitions();
    let mut e = engine("clip-path 400ms linear");
    e.observe_clip(NODE, Some(balloon(40.0)), false);
    e.advance(0.1).unwrap();
    assert!(e.is_active(NODE, Property::ClipPath));
    e.frame();
    // Unrendered / SVG / `url()` stops the transition (D6)
    e.observe_clip(NODE, None, false);
    assert!(!e.is_active(NODE, Property::ClipPath));
    assert!(
        e.frame().iter().any(|p| p.property == Property::ClipPath),
        "the cancellation presents the row, so a host that drew the run draws the row"
    );
    assert_eq!(shown(&e), None);
    // Its next clip is first seen: at once
    e.observe_clip(NODE, Some(balloon(48.0)), false);
    assert_eq!(shown(&e), None);
}

#[test]
fn a_change_back_reverses_from_where_the_clip_is() {
    exact_motion::link_transitions();
    let mut e = engine("clip-path 400ms linear");
    e.observe_clip(NODE, Some(balloon(40.0)), false);
    e.advance(0.1).unwrap();
    e.observe_clip(NODE, Some(balloon(48.0)), false);
    assert_eq!(
        shown(&e).as_deref(),
        Some("path('M0 0H120V40H0ZM104 40L120 40L120 46Z')"),
        "from a quarter of the way"
    );
    // CSS's shortening: a quarter of the way back takes a quarter of the time
    assert_eq!(e.settle_time(), Some(0.2));
}

/// CSS Shapes 1, "Interpolation of Basic Shapes": two basic shapes of one
/// kind interpolate value by value, each length's pixels and percentage
/// apart (a `calc()`); two polygons with as many vertices and one fill rule;
/// a circle or an ellipse whose radii name no side. Any other pair, `none`
/// with a shape included, does not.
#[test]
fn basic_shapes_of_one_kind_interpolate() {
    let parse = |css: &str| ClipValue::parse(css).unwrap_or_else(|| panic!("{css}"));
    for (from, to, half) in [
        ("inset(0 100% 0 0)", "inset(0 0 0 0)", "inset(0px 50% 0px 0px)"),
        (
            "inset(10px round 4px)",
            "inset(20% round 0 / 8px)",
            "inset(calc(5px + 10%) calc(5px + 10%) calc(5px + 10%) calc(5px + 10%) round 2px 2px 2px 2px / 6px 6px 6px 6px)",
        ),
        (
            "polygon(evenodd, 0 0, 100% 0, 50% 100%)",
            "polygon(evenodd, 0 0, 100% 0, 50% 50%)",
            "polygon(evenodd, 0px 0px, 100% 0px, 50% 75%)",
        ),
        ("circle(10px at left top)", "circle(30px at 100% 50%)", "circle(20px at 50% 25%)"),
        ("ellipse(10px 20% at center)", "ellipse(30px 40%)", "ellipse(20px 30% at 50% 50%)"),
        ("path('M0 0H10V10Z')", "path('m0 0h20v20z')", "path('M0 0H15V15Z')"),
        ("none", "none", "none"),
    ] {
        let (a, b) = (parse(from), parse(to));
        assert!(a.interpolable(&b), "{from} {to}");
        assert_eq!(a.lerp(&b, 0.5).to_css(), half);
    }
    for (from, to) in [
        ("inset(10px)", "circle(10px)"),
        ("none", "inset(0)"),
        (
            "polygon(0 0, 1px 0, 0 1px)",
            "polygon(0 0, 1px 0, 1px 1px, 0 1px)",
        ),
        (
            "polygon(0 0, 1px 0, 0 1px)",
            "polygon(evenodd, 0 0, 1px 0, 0 1px)",
        ),
        ("circle(closest-side)", "circle(10px)"),
        ("ellipse(1px farthest-side)", "ellipse(1px 2px)"),
        ("path('M0 0H10')", "path('M0 0L10 0')"),
    ] {
        assert!(!parse(from).interpolable(&parse(to)), "{from} {to}");
    }
    // A radius that overshoots below zero holds at zero, as CSS clamps it.
    let r = parse("circle(10px)").lerp(&parse("circle(20px)"), -2.0);
    assert_eq!(r.to_css(), "circle(0px at 50% 50%)");
}

/// A moving length keeps its pixel and percentage parts whole: they can
/// cancel at the box's size, which only resolution knows.
#[test]
fn a_moving_length_keeps_both_parts_until_it_resolves() {
    let parse = |css: &str| ClipValue::parse(css).unwrap_or_else(|| panic!("{css}"));
    let half = parse("inset(0 60000000% 0 0)").lerp(&parse("inset(0 -29999960px 0 0)"), 0.5);
    let ClipValue::Inset { edges, .. } = half else {
        panic!("an inset: {half:?}");
    };
    assert_eq!(edges[1].resolve(50.0), 20.0, "the rightmost 20px of 50");
}
