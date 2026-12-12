//! @ref LLP 1003.003 D1, D4 — `transition` and `@keyframes` move a box's
//! `clip-path`; lowering refuses them on SVG elements, whose scene draws the
//! authored clip, and keyframes that move it where only a picture or a
//! timeline's paint rows play: `::view-transition-*` and
//! `animation-timeline`.

fn compile(view: &str) -> Result<(), String> {
    contract::compile(&format!(
        "component App\n  state open = true\n  view\n{view}"
    ))
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[test]
fn a_box_takes_a_clip_path_transition_and_an_svg_element_does_not() {
    for transition in [
        "clip-path 300ms ease",
        "all 300ms ease",
        "opacity 1s, clip-path 2s linear",
    ] {
        compile(&format!(
            "    box clip-path=(open ? \"path('M0 0H20V20Z')\" : \"path('M0 0H10V20Z')\") transition=\"{transition}\"\n"
        ))
        .unwrap_or_else(|e| panic!("{transition}: {e}"));
    }
    for view in [
        "    svg transition=\"clip-path 300ms\"\n",
        "    svg\n      rect width=20 height=20 transition=\"clip-path 300ms\"\n",
    ] {
        let message = compile(view).expect_err(view);
        assert!(
            message.contains("names `clip-path`") && message.contains("surrounding box"),
            "{message}"
        );
    }
    compile("    svg\n      rect width=20 height=20 transition=\"all 300ms\"\n")
        .expect("`all` covers what an SVG element moves");
}

const REVEAL: &str =
    "keyframes reveal\n  from clip-path=\"inset(0 100% 0 0)\"\n  to clip-path=\"inset(0 0 0 0)\"\n";

/// expo/exact#3616: a box takes keyframes that move its `clip-path`, a basic
/// shape or a `path()`, and an SVG element does not.
#[test]
fn a_box_takes_clip_path_keyframes_and_an_svg_element_does_not() {
    let issue = format!("{REVEAL}\ncomponent App\n  view\n    main\n      view animation=\"reveal 600ms ease-out\" width=200 height=100 background-color=\"AccentColor\"\n");
    contract::compile(&issue).unwrap_or_else(|e| panic!("the issue's app: {e}"));
    let shrink = "keyframes shrink\n  to clip-path=\"path('M0 0H10V20Z')\"\ncomponent App\n  view\n    box clip-path=\"path('M0 0H20V20Z')\" animation=\"shrink 1s\"\n";
    contract::compile(shrink).unwrap_or_else(|e| panic!("a path: {e}"));
    for view in [
        "    svg animation=\"reveal 1s\"\n",
        "    svg\n      rect width=20 height=20 animation=\"reveal 1s\"\n",
    ] {
        let e =
            contract::compile(&format!("{REVEAL}component App\n  view\n{view}")).expect_err(view);
        assert_eq!(e.id, "lower-animation-target", "{view}: {e}");
        assert!(e.message.contains("surrounding box"), "{e}");
    }
    let e = contract::compile(
        "keyframes k\n  to clip-path=\"url(#c)\"\ncomponent App\n  view\n    box animation=\"k 1s\"\n",
    )
    .expect_err("a keyframe moves no `url()`");
    assert!(e.message.contains("clip-path"), "{e}");
}

/// A route's `::view-transition-*` keyframes move a picture of it, and an
/// `animation-timeline` drives paint rows: neither takes `clip-path`.
#[test]
fn clip_path_keyframes_are_refused_on_a_route_picture_and_a_timeline() {
    let route = format!("{REVEAL}routes nav\n  home \"/\"\ncomponent App\n  view\n    main navigationKey=`${{top(nav).id}}` navigationBack=\"back\"\n      for e in stack(nav) key=e.id\n        column navigationKey=`${{e.id}}`\n          ::view-transition-new\n            animation=\"reveal 1s\"\n");
    let e = contract::compile(&route).unwrap_err();
    assert_eq!(e.id, "lower-route-part", "{e}");
    assert!(e.message.contains("animates `clip-path`"), "{e}");
    let timeline = format!("{REVEAL}component App\n  view\n    column\n      box animation=\"reveal 1s both\" animation-timeline=\"--pull\" animation-range=\"0px 100px\"\n");
    let e = contract::compile(&timeline).unwrap_err();
    assert_eq!(e.id, "lower-timeline-row", "{e}");
    assert!(e.message.contains("animates `clip-path`"), "{e}");
}

/// A computed `animation` may name any declared keyframes, so where a
/// literal naming one that moves `clip-path` is refused, so is it; a box
/// takes it.
#[test]
fn a_computed_animation_is_refused_where_a_clip_rule_would_be() {
    let app = |view: &str| {
        format!("{REVEAL}component App\n  state anim = \"reveal 600ms ease-out\"\n  view\n{view}")
    };
    contract::compile(&app("    box animation=anim\n")).unwrap_or_else(|e| panic!("{e}"));
    let timeline = "    column\n      box animation=anim animation-timeline=\"--pull\" animation-range=\"0px 100px\"\n";
    for (view, id) in [
        ("    svg animation=anim\n", "lower-animation-target"),
        (
            "    svg\n      rect width=20 height=20 animation=anim\n",
            "lower-animation-target",
        ),
        (timeline, "lower-timeline-row"),
    ] {
        let e = contract::compile(&app(view)).expect_err(view);
        assert_eq!(e.id, id, "{view}: {e}");
        assert!(e.message.contains("is computed"), "{e}");
    }
}

/// A literal name beside a computed timing part is checked as a literal: the
/// longhands compose into a computed `animation`, and its name is still
/// known.
#[test]
fn a_literal_name_beside_a_computed_part_names_its_keyframes() {
    let app = |view: &str| {
        format!("{REVEAL}keyframes fade\n  to opacity=0\nkeyframes spin\n  to rotate=\"90deg\"\ncomponent App\n  state on = true\n  view\n{view}")
    };
    for view in [
        "    svg\n      circle cx=20 cy=20 r=10 animation=\"spin 1s linear infinite\" animation-play-state=(on ? \"paused\" : \"running\")\n",
        "    svg\n      rect width=10 height=10 animation-name=\"fade\" animation-duration=(on ? \"1s\" : \"2s\")\n",
        "    svg\n      rect width=10 height=10 animation-name=(on ? \"fade\" : \"spin\") animation-delay=(on ? \"0s\" : \"1s\")\n",
        "    column\n      box animation=\"fade 1s both\" animation-play-state=(on ? \"paused\" : \"running\") animation-timeline=\"--s\"\n",
    ] {
        contract::compile(&app(view)).unwrap_or_else(|e| panic!("{view}: {e}"));
    }
    let view = "    svg\n      rect width=10 height=10 animation-name=(on ? \"fade\" : \"reveal\") animation-duration=(on ? \"1s\" : \"2s\")\n";
    let e = contract::compile(&app(view)).expect_err(view);
    assert_eq!(e.id, "lower-animation-target", "{e}");
}

/// An `animation-name` item is a name, even a word that the shorthand reads
/// as a keyword (CSS Animations 1 §2), and `none` keeps its place.
#[test]
fn an_animation_name_item_is_a_name_whatever_the_word() {
    let rule = |name: &str, frame: &str| format!("keyframes {name}\n  to {frame}\n");
    let clip = "clip-path=\"inset(0 0 0 0)\"";
    let app = |rules: &str, view: &str| format!("{rules}component App\n  view\n{view}");
    let rect = |name: &str| {
        format!("    svg\n      rect width=10 height=10 animation-name=\"{name}\" animation-duration=\"1s\"\n")
    };
    for (name, rules, view, id) in [
        ("reverse", rule("reverse", clip), rect("reverse"), "lower-animation-target"),
        ("linear", rule("linear", clip), rect("linear"), "lower-animation-target"),
        ("none, 'fill'", rule("fill", clip), rect("none, 'fill'"), "lower-animation-target"),
        (
            "normal",
            rule("normal", "rotate=\"x 90deg\""),
            rect("normal"),
            "lower-animation-target",
        ),
        (
            "normal",
            rule("normal", clip),
            "    column\n      box animation-name=\"normal\" animation-duration=\"1s\" animation-timeline=\"--pull\"\n".into(),
            "lower-timeline-row",
        ),
        (
            "reverse",
            rule("fade", "opacity=0"),
            "    box animation-name=\"reverse\" animation-duration=\"1s\"\n".into(),
            "lower-animation-name",
        ),
    ] {
        let e = contract::compile(&app(&rules, &view)).expect_err(name);
        assert_eq!(e.id, id, "{name}: {e}");
    }
    let view = "    box animation-name=\"reverse\" animation-duration=\"1s\"\n";
    contract::compile(&app(&rule("reverse", clip), view)).unwrap_or_else(|e| panic!("{e}"));
}

/// A `@media` block's rows are checked where they apply: with the base rows
/// they leave in place, at each width the blocks tell apart.
#[test]
fn media_animation_rows_are_checked_with_the_rows_they_join() {
    let app = |view: &str| {
        format!("{REVEAL}keyframes fade\n  to opacity=0\ncomponent App\n  view\n    column\n{view}")
    };
    for (view, id) in [
        (
            "      svg animation=\"fade 1s\"\n        @media (min-width: 100px)\n          animation=\"reveal 600ms ease-out\"\n",
            "lower-animation-target",
        ),
        (
            "      box animation=\"reveal 1s both\"\n        @media (min-width: 100px)\n          animation-timeline=\"--s\"\n",
            "lower-timeline-row",
        ),
        (
            "      box animation=\"fade 1s\"\n        @media (min-width: 100px)\n          animation=\"nope 1s\"\n",
            "lower-animation-name",
        ),
        // At a width between 599px and 600px no block matches.
        (
            "      box animation=\"reveal 1s both\"\n        @media (max-width: 599px)\n          animation=\"fade 1s both\"\n        @media (min-width: 600px)\n          animation=\"fade 1s both\"\n        @media (min-width: 0px)\n          animation-timeline=\"--s\"\n",
            "lower-timeline-row",
        ),
    ] {
        let e = contract::compile(&app(view)).expect_err(view);
        assert_eq!(e.id, id, "{view}: {e}");
    }
    // A block that sets both replaces the clip keyframes where the timeline applies.
    let view = "      box animation=\"reveal 1s both\"\n        @media (min-width: 600px)\n          animation=\"fade 1s both\"\n          animation-timeline=\"--s\"\n";
    contract::compile(&app(view)).unwrap_or_else(|e| panic!("{e}"));
}

/// Composing computed animation longhands emits `animation-name` last so a
/// keyword name (`linear`) lands in the name slot instead of stealing the
/// timing-function slot and letting the default `ease` become the name.
#[test]
fn computed_animation_longhands_play_the_exact_name_validated() {
    use crate::source::{boxed, NoData};
    use exact_kernel::Kernel;
    use exact_plan::Plan;
    use exact_runner::Runner;

    let app = "keyframes linear\n  from opacity=0\n  to opacity=1\nkeyframes ease\n  from clip-path=\"inset(0 100% 0 0)\"\n  to clip-path=\"inset(0 0 0 0)\"\ncomponent App\n  state on = true\n  view\n    svg width=40 height=40\n      rect testId=\"r\" width=10 height=10 animation-name=\"linear\" animation-duration=(on ? \"1s\" : \"2s\")\n";
    let plan = contract::compile(app).unwrap_or_else(|e| panic!("{e}"));
    let runner = Runner::boot(
        Plan::decode(&plan.encode()).unwrap(),
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let k = runner.kernel();
    let style = k.node_by_key(k.find_by_test_id("r")[0]).unwrap().style;
    assert_eq!(style.animation.0.len(), 1);
    assert_eq!(style.animation.0[0].name, "linear");
    assert_eq!(
        style.animation.0[0].keyframes.properties(),
        vec![exact_motion::Property::Opacity]
    );

    // An invalid computed timing-function whose runtime text names clip-path
    // keyframes must never steal the name slot from a keyword `animation-name`.
    let smuggle = "keyframes linear\n  from opacity=0\n  to opacity=1\nkeyframes reveal\n  from clip-path=\"inset(0 100% 0 0)\"\n  to clip-path=\"inset(0 0 0 0)\"\ncomponent App\n  state timing = \"reveal\"\n  view\n    svg width=40 height=40\n      rect testId=\"r\" width=10 height=10 animation-name=\"linear\" animation-timing-function=timing\n";
    let plan = contract::compile(smuggle).unwrap_or_else(|e| panic!("{e}"));
    let runner = Runner::boot(
        Plan::decode(&plan.encode()).unwrap(),
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let k = runner.kernel();
    let style = k.node_by_key(k.find_by_test_id("r")[0]).unwrap().style;
    assert!(
        style.animation.0.is_empty(),
        "smuggled name must be refused, not played: {:?}",
        style.animation.0
    );

    // Every computed longhand is validated against its own grammar before
    // composing the shorthand, so a duration like `"1s reveal, 1s"` cannot
    // inject `reveal` (or play `fade`) on an SVG element.
    for (attr, bad_val) in [
        ("animation-duration", "1s reveal, 1s"),
        ("animation-delay", "0s reveal, 0s"),
        ("animation-timing-function", "ease, 1s reveal"),
        ("animation-iteration-count", "1 reveal, 1"),
        ("animation-direction", "normal, 1s reveal"),
        ("animation-fill-mode", "none, 1s reveal"),
        ("animation-play-state", "running, 1s reveal"),
        ("animation-duration", "1s\x1freveal"),
    ] {
        let escaped = bad_val.replace('\x1f', "\\u{1f}");
        let src = format!(
            "keyframes fade\n  from opacity=0\n  to opacity=1\n{REVEAL}component App\n  state v = \"{escaped}\"\n  view\n    svg width=40 height=40\n      rect testId=\"r\" width=10 height=10 animation-name=\"fade\" {attr}=v\n"
        );
        let plan = contract::compile(&src).unwrap_or_else(|e| panic!("{attr}={bad_val:?}: {e}"));
        let runner = Runner::boot(
            Plan::decode(&plan.encode()).unwrap(),
            boxed(NoData),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let k = runner.kernel();
        let style = k.node_by_key(k.find_by_test_id("r")[0]).unwrap().style;
        assert!(
            style.animation.0.is_empty(),
            "{attr}={bad_val:?}: malformed longhand must not play any animation: {:?}",
            style.animation.0
        );
    }
}

/// Correlated branches between `animation`/`animation-name` and
/// `animation-timeline` check timeline-permitted properties per branch, so a
/// clip animation on the `"auto"` branch is not refused beside a paint
/// animation on the `"--s"` branch.
#[test]
fn timeline_rows_preserve_correlated_branches() {
    let app = |view: &str| {
        format!(
            "{REVEAL}keyframes fade\n  from opacity=0\n  to opacity=1\ncomponent App\n  state scroll = true\n  state anim = \"fade 1s\"\n  view\n    column\n{view}"
        )
    };
    for allowed in [
        "      box animation=(scroll ? \"fade 1s\" : \"reveal 1s\") animation-timeline=(scroll ? \"--s\" : \"auto\")\n",
        "      box animation=(scroll ? \"fade 1s\" : \"reveal 1s\") animation-timeline=(!scroll ? \"auto\" : \"--s\")\n",
        "      box animation-name=(scroll ? \"fade\" : \"reveal\") animation-duration=\"1s\" animation-timeline=(scroll ? \"--s\" : \"auto\")\n",
        "      box animation=(scroll ? anim : \"fade 1s\") animation-timeline=(scroll ? \"auto\" : \"--s\")\n",
    ] {
        contract::compile(&app(allowed)).unwrap_or_else(|e| panic!("{allowed}: {e}"));
    }
    for refused in [
        "      box animation=(scroll ? \"reveal 1s\" : \"fade 1s\") animation-timeline=(scroll ? \"--s\" : \"auto\")\n",
        "      box animation-name=(scroll ? \"reveal\" : \"fade\") animation-duration=\"1s\" animation-timeline=(scroll ? \"--s\" : \"auto\")\n",
        "      box animation=(scroll ? anim : \"fade 1s\") animation-timeline=(scroll ? \"--s\" : \"auto\")\n",
    ] {
        let e = contract::compile(&app(refused)).expect_err(refused);
        assert_eq!(e.id, "lower-timeline-row", "{refused}: {e}");
    }
}

/// `@media` animation longhands are validated against their own CSS grammar
/// and composed into the same `animation` row for both target checking and
/// lowering, so `animation-duration="reveal 1s linear"` inside `@media` on an
/// outer `svg` cannot bypass target checks and emit `reveal`.
#[test]
fn media_animation_longhands_validate_and_compose_for_targets_and_emission() {
    use crate::source::{boxed, NoData};
    use exact_kernel::Kernel;
    use exact_plan::Plan;
    use exact_runner::Runner;
    let app = |view: &str| {
        format!(
            "{REVEAL}keyframes fade\n  from opacity=0\n  to opacity=1\ncomponent App\n  view\n    column\n{view}"
        )
    };
    for (view, want_id) in [
        (
            "      svg width=100 height=100\n        @media (min-width: 1px)\n          animation-duration=\"reveal 1s linear\"\n",
            "lower-animation-longhand",
        ),
        (
            "      svg width=100 height=100\n        @media (min-width: 1px)\n          animation-name=\"reveal\"\n          animation-duration=\"1s\"\n",
            "lower-animation-target",
        ),
        (
            "      box width=100 height=100 animation-timeline=\"--s\"\n        @media (min-width: 1px)\n          animation-name=\"reveal\"\n          animation-duration=\"1s\"\n",
            "lower-timeline-row",
        ),
        (
            "      box width=100 height=100 animation-timeline=\"--s\"\n        @media (min-width: 1px)\n          animation-name=\"fade\"\n          animation-duration=\"1s\"\n          animation-iteration-count=\"infinite\"\n",
            "lower-timeline-endless",
        ),
        (
            "      box width=100 height=100 animation=\"fade 1s\"\n        @media (min-width: 600px)\n          animation-duration=\"2s\"\n",
            "lower-animation-longhand",
        ),
    ] {
        let e = contract::compile(&app(view)).expect_err(view);
        assert_eq!(e.id, want_id, "{view}: {e}");
    }
    let valid = "      box testId=\"b\" width=100 height=100\n        @media (min-width: 1px)\n          animation-name=\"reveal\"\n          animation-duration=\"600ms\"\n          animation-timing-function=\"ease-out\"\n";
    let plan = contract::compile(&app(valid)).unwrap_or_else(|e| panic!("{e}"));
    let runner = Runner::boot(
        Plan::decode(&plan.encode()).unwrap(),
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let k = runner.kernel();
    let style = k.node_by_key(k.find_by_test_id("b")[0]).unwrap().style;
    assert_eq!(style.animation.0.len(), 1);
    assert_eq!(style.animation.0[0].name, "reveal");
    assert!((style.animation.0[0].duration - 0.6).abs() < 1e-6);
}

/// Independent `match` expressions that reuse the same binder name (`some(flag)`)
/// must not be correlated as sharing one boolean, while matching the same
/// subject with equal or distinct binder names correlates cleanly.
#[test]
fn timeline_branch_correlation_distinguishes_shadowed_match_binders() {
    let app = |body: &str| {
        format!(
            "{REVEAL}keyframes fade\n  from opacity=0\n  to opacity=1\ncomponent App\n  state a = some(false)\n  state b = some(true)\n  state flag = true\n  view\n    column\n{body}"
        )
    };
    // Independent `a` and `b` both binding `some(flag)`: `a = some(false)` picks
    // `reveal` while `b = some(true)` picks `--s`, so this MUST be refused.
    let independent = "      box animation=(match a { case some(flag) => (flag ? \"fade 1s\" : \"reveal 1s\"), case none => \"none\" }) animation-timeline=(match b { case some(flag) => (flag ? \"--s\" : \"auto\"), case none => \"auto\" })\n";
    let e = contract::compile(&app(independent)).expect_err("independent match binders must fail");
    assert_eq!(e.id, "lower-timeline-row", "{e}");

    // Shadowing outer `state flag` inside `match a { case some(flag) => ... }`:
    // inner `flag` is `a`'s payload, not outer `state flag`.
    let shadowed_outer = "      box animation=(match a { case some(flag) => (flag ? \"fade 1s\" : \"reveal 1s\"), case none => \"none\" }) animation-timeline=(flag ? \"--s\" : \"auto\")\n";
    let e = contract::compile(&app(shadowed_outer)).expect_err("shadowed outer state must fail");
    assert_eq!(e.id, "lower-timeline-row", "{e}");

    // Matching the SAME `a` with either the same or renamed binder correlates:
    // `x == true` selects `fade` & `--s`; `x == false` selects `reveal` & `auto`.
    let same_subject = "      box animation=(match a { case some(x) => (x ? \"fade 1s\" : \"reveal 1s\"), case none => \"none\" }) animation-timeline=(match a { case some(y) => (y ? \"--s\" : \"auto\"), case none => \"auto\" })\n";
    contract::compile(&app(same_subject)).unwrap_or_else(|e| panic!("{e}"));
}
