use super::*;

#[test]
fn the_shorthand_expands_as_border_radius_does_and_round_trips() {
    let s = CornerShape::check("squircle").unwrap();
    assert_eq!(s.0, [Corner::Superellipse(2.0); 4]);
    assert_eq!(s.css(), "squircle");
    let s = CornerShape::check("round -exact-continuous").unwrap();
    assert_eq!(s.0[1], Corner::AppleContinuous);
    assert_eq!(s.0[3], Corner::AppleContinuous);
    assert_eq!(s.css(), "round -exact-continuous round -exact-continuous");
    let s = CornerShape::check("superellipse(3)  bevel superellipse(-infinity)").unwrap();
    assert_eq!(s.0[2], Corner::Superellipse(f32::NEG_INFINITY));
    assert_eq!(s.css(), "superellipse(3) bevel notch bevel");
    assert_eq!(CornerShape::check(&s.css()).unwrap(), s);
    assert!(CornerShape::default().is_round());
    assert!(CornerShape::check("-Exact-Continuous")
        .unwrap()
        .is_apple_continuous());
}

#[test]
fn what_is_refused_is_named() {
    for (text, says) in [
        ("", "one to four"),
        ("round round round round round", "one to four"),
        ("circle", "squircle"),
        ("superellipse(nan)", "a number"),
        ("superellipse(2", "its )"),
    ] {
        let e = CornerShape::check(text).unwrap_err();
        assert!(e.contains(says), "{text:?}: {e}");
    }
}

fn points(path: &Path) -> Vec<(f32, f32)> {
    path.0
        .iter()
        .filter_map(|s| match *s {
            Seg::Move(x, y) | Seg::Line(x, y) => Some((x, y)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_shape_stays_in_its_box_and_meets_the_edges_at_the_radius() {
    for word in [
        "round",
        "squircle",
        "bevel",
        "scoop",
        "square",
        "notch",
        "superellipse(0.5)",
        "-exact-continuous",
    ] {
        let shape = CornerShape::check(word).unwrap();
        let path = outline((10.0, 20.0, 100.0, 60.0), [(12.0, 12.0); 4], &shape);
        let pts = points(&path);
        for &(x, y) in &pts {
            assert!(
                (10.0..=110.0).contains(&x) && (20.0..=80.0).contains(&y),
                "{word}: ({x}, {y})"
            );
        }
        let reach = if word == "-exact-continuous" {
            12.0 * APPLE_EXTENT
        } else {
            12.0
        };
        // The top-left corner starts on the left edge at the radius and ends
        // on the top edge at it.
        assert_eq!(pts[0], (10.0, 20.0 + reach), "{word}");
        assert!(pts.contains(&(10.0 + reach, 20.0)), "{word}");
        assert_eq!(path.0.last(), Some(&Seg::Close));
    }
}

#[test]
fn a_squircle_bulges_past_the_round_corner_and_a_scoop_falls_inside_it() {
    let diagonal = |word: &str| {
        let shape = CornerShape::check(word).unwrap();
        let pts = points(&outline(
            (0.0, 0.0, 100.0, 100.0),
            [(20.0, 20.0); 4],
            &shape,
        ));
        // The point of the top-left corner nearest the corner point.
        pts.iter()
            .filter(|(x, y)| *x < 20.0 && *y < 20.0)
            .map(|(x, y)| (x * x + y * y).sqrt())
            .fold(f32::INFINITY, f32::min)
    };
    let round = diagonal("round");
    // A circle of radius 20 about (20, 20) passes 20 (√2 − 1) from the corner.
    assert!((round - 20.0 * (2f32.sqrt() - 1.0)).abs() < 0.2, "{round}");
    assert!(diagonal("squircle") < round);
    assert!(diagonal("scoop") > round);
    assert!(diagonal("square") < 0.01);
}

#[test]
fn apple_continuous_takes_a_smaller_radius_in_a_small_box() {
    let shape = CornerShape::check("-exact-continuous").unwrap();
    let pts = points(&outline((0.0, 0.0, 30.0, 30.0), [(20.0, 20.0); 4], &shape));
    // 30 / 2 / 1.5287 ≈ 9.81: the corner reaches half the side, no further.
    assert!((pts[0].1 - 15.0).abs() < 0.01, "{:?}", pts[0]);
}

#[test]
fn apple_continuous_crosses_the_diagonal_where_uikit_does() {
    // UIKit's middle cubic meets the diagonal 0.291507 radii along each edge
    let shape = CornerShape::check("-exact-continuous").unwrap();
    let r = 20.0;
    let path = outline((0.0, 0.0, 200.0, 200.0), [(r, r); 4], &shape);
    let crossing: Vec<_> = points(&path)
        .into_iter()
        .filter(|&(x, y)| x < r && (x - y).abs() < 1e-3)
        .collect();
    assert_eq!(crossing.len(), 1, "{crossing:?}");
    assert!((crossing[0].0 / r - 0.291_507).abs() < 1e-4, "{crossing:?}");
}

#[test]
fn the_inner_edge_takes_the_radii_less_the_border() {
    let shape = CornerShape::check("squircle").unwrap();
    let pts = points(&inner_outline(
        (0.0, 0.0, 100.0, 50.0),
        [(16.0, 16.0); 4],
        [2.0, 4.0, 2.0, 4.0],
        &shape,
    ));
    assert_eq!(pts[0], (4.0, 2.0 + 14.0));
}

#[test]
fn a_scoop_is_the_round_corner_turned_inside_out() {
    // Chrome 157 draws `border-radius: 40px; corner-shape: scoop` as a
    // quarter circle about the corner point (CSS Borders 4 §3.7: a concave
    // quarter-ellipse); Exact's crossed the diagonal at 30 px, not 28.3.
    let top_left = |word: &str| {
        let shape = CornerShape::check(word).unwrap();
        points(&outline(
            (0.0, 0.0, 200.0, 100.0),
            [(40.0, 40.0); 4],
            &shape,
        ))
        .into_iter()
        .take_while(|&(x, y)| x <= 40.0 && y <= 40.0)
        .collect::<Vec<_>>()
    };
    for (x, y) in top_left("scoop") {
        assert!((x.hypot(y) - 40.0).abs() < 0.01, "({x}, {y})");
    }
    // Every concave curve mirrors its convex one across the chord: each
    // point (a, d) of `superellipse(-k)` is (40 - d, 40 - a) of k's.
    for k in ["0.5", "1", "2"] {
        let convex = top_left(&format!("superellipse({k})"));
        let concave = top_left(&format!("superellipse(-{k})"));
        assert_eq!(convex.len(), concave.len(), "{k}");
        for (&(x, y), &(cx, cy)) in convex.iter().zip(&concave) {
            assert!(
                (cx - (40.0 - y)).abs() < 1e-3 && (cy - (40.0 - x)).abs() < 1e-3,
                "{k}"
            );
        }
    }
}

/// Chromium 159 `CSS.supports("corner-shape", ...)`: the argument is a CSS
/// number token, so a trailing point, a bare `e` and an `inf` are refused.
#[test]
fn superellipse_reads_its_number_as_a_css_number() {
    for text in [
        "2",
        "2.5",
        ".5",
        "+.5",
        "-0",
        "1e2",
        "1E+2",
        "1e-400",
        "-.5e-3",
        "infinity",
        "-infinity",
    ] {
        assert!(
            CornerShape::check(&format!("superellipse({text})")).is_ok(),
            "{text}"
        );
    }
    for text in [
        "2.", "-2.", "1.e2", "1e", "1e+", "+", ".", "inf", "-inf", "nan", "0x10", "1_0", "5.deg",
        "2px",
    ] {
        assert!(
            CornerShape::check(&format!("superellipse({text})")).is_err(),
            "{text}"
        );
    }
}
