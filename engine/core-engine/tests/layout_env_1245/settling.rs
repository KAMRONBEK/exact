use super::*;

/// The elements of a page, and a button whose press changes only its own word.
fn page_of(elements: &str) -> Plan {
    compile(&format!(
        r#"
component App
  state on = true
  action flip:
    on = !on
  view
    main viewport-fit="cover" interactive-widget="overlays-content" width="100%"
{elements}      button (on ? "a" : "b") press=flip position="absolute" top=0 left=0 width=40 height=20 testId="other"
"#
    ))
}

fn page(before: &str, style: &str) -> Plan {
    page_of(&format!(
        "{before}      view {style} testId=\"box\"\n        text \"wwww\"\n"
    ))
}

/// The box at the last of these sizes, on a page opened at the first. Where a box moves by a part
/// of its inset, several insets hold after rounding, so its lengths are rounded to 1/8 px.
fn shown(plan: &Plan, sizes: &[ViewportSample]) -> [f32; 4] {
    let mut engine = CoreEngine::new(plan, 1, host(sizes[0].viewport())).unwrap();
    engine.resize_with_sample(sizes[0]);
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    for &size in &sizes[1..] {
        assert_eq!(engine.resize_with_sample(size), Verdict::Accepted);
        sync_snapshot(&mut engine, &mut scene);
    }
    let frame = node_frame(&mut engine, &scene, "box");
    // Another word in a text of its own place moves nothing else.
    let node = node_id(&mut engine, "other");
    engine.post(exact_engine_api::Event::Press { node });
    assert_eq!(engine.run(), Verdict::Accepted);
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(node_frame(&mut engine, &scene, "box"), frame);
    let (x, y, width, height) = frame;
    [x, y, width, height].map(|v| (v * 8.).round() / 8.)
}

/// Padding makes a box without `box-sizing="border-box"` larger, so its edge moves further into
/// the band that the padding reads. Each pass alone adds as little as the box was in the band at
/// first: here, more than eight passes.
#[test]
fn a_box_that_grows_into_a_safe_area_settles() {
    let inset = |side: &str| format!("var(--exact-safe-area-inset-{side}, 0px)");
    let right = |factor: &str| {
        let inset = inset("right");
        format!("width=230 padding-right=\"calc({factor} * {inset})\"")
    };
    let sized = |width, height, [side, bottom]: [f32; 2]| {
        let mut sample = sample_at(width, height);
        (sample.safe_area.left, sample.safe_area.right) = (side, side);
        sample.safe_area.bottom = bottom;
        sample
    };
    let sides = ["left", "right"].map(|side| format!("padding-{side}=\"{}\"", inset(side)));
    let column = format!("max-width=760 margin=\"0 auto\" {}", sides.concat());
    let one_side = format!("max-width=760 margin=\"0 auto\" {}", sides[1]);
    let footer = format!("padding-bottom=\"{}\"", inset("bottom"));
    let upright = sized(402., 874., [0., 34.]);
    let turned = sized(874., 402., [62., 21.]);
    let small = [sized(300., 300., [0.; 2]), sized(267., 300., [40., 0.])];
    let spacer = "      view height=200\n";
    for (before, style, sizes, expected) in [
        ("", column, [upright, turned], [0., 0., 874., 16.]),
        // It is centered, so that its edge moves by half of what it grows: 62 - (874 - 770) / 2.
        ("", one_side, [upright, turned], [52., 0., 770., 16.]),
        ("", right("1"), small, [0., 0., 270., 16.]),
        ("", right("2"), small, [0., 0., 310., 16.]),
        // 3 / (1 - 0.7), of which the padding is 0.7.
        ("", right("0.7"), small, [0., 0., 237., 16.]),
        (
            spacer,
            footer,
            [sized(300., 400., [0., 34.]), sized(300., 249., [0., 34.])],
            [0., 200., 300., 50.],
        ),
    ] {
        let plan = page(before, &style);
        assert_eq!(shown(&plan, &sizes), expected, "turned: {style}");
        assert_eq!(shown(&plan, &sizes[1..]), expected, "opened: {style}");
        // The way back, where it shrinks out of the band again.
        let back = shown(&plan, &[sizes[1], sizes[0]]);
        assert_eq!(back, shown(&plan, &sizes[..1]), "turned back: {style}");
    }
}

/// The band ends just beyond the box, so the padding it has from a narrower page goes in steps too.
#[test]
fn a_box_that_shrinks_out_of_a_safe_area_settles() {
    let plan = page(
        "",
        "width=230 padding-right=\"var(--exact-safe-area-inset-right, 0px)\"",
    );
    let sized = |width| {
        let mut sample = sample_at(width, 300.);
        sample.safe_area.right = 40.;
        sample
    };
    for width in [271., 273., 275.] {
        assert_eq!(
            shown(&plan, &[sized(240.), sized(width)])[2],
            230.,
            "{width}"
        );
        assert_eq!(shown(&plan, &[sized(width)])[2], 230., "{width}");
    }
}

/// The steps of these boxes end within eight passes, though two of them alone lead elsewhere.
#[test]
fn a_box_whose_steps_end_in_time_keeps_its_place() {
    let sized = |width, [left, right]: [f32; 2]| {
        let mut sample = sample_at(width, 300.);
        (sample.safe_area.left, sample.safe_area.right) = (left, right);
        sample
    };
    // The last two steps are 1/64 px each, as if the padding grew by all that the box moves.
    let plan = page(
        "",
        "width=300 padding-right=\"calc(0.3 * var(--exact-safe-area-inset-right, 0px))\"",
    );
    assert_eq!(shown(&plan, &[sized(333.75, [0., 62.])])[2], 312.125);
    // The padding shrinks by all that the box moves, but only down to 16 px.
    let plan = page(
        "",
        "width=208 padding-left=\"calc(0.5 * var(--exact-safe-area-inset-left, 0px))\" padding-right=\"max(16px, var(--exact-safe-area-inset-right, 0px))\"",
    );
    let sizes = [sized(419.125, [40., 40.]), sized(259.625, [20., 40.])];
    assert_eq!(shown(&plan, &sizes)[2], 234.);
}

/// Each step is nine tenths of the last, and rounding hides where they lead. So that a turn has few
/// layouts, the box takes the whole band where more than eleven would be needed.
#[test]
fn a_box_whose_steps_hardly_get_smaller_takes_the_whole_band() {
    let inset = "calc(0.9 * var(--exact-safe-area-inset-bottom, 0px))";
    let plan = page(
        "      view height=150\n",
        &format!("padding-bottom=\"{inset}\""),
    );
    let mut sample = sample_at(291., 185.);
    sample.safe_area.bottom = 20.;
    assert_eq!(shown(&plan, &[sample]), [0., 150., 291., 34.]);
}

/// Each step is 0.87 of the last. The end that the first three show is so far from the right one
/// that the box would still grow at the limit, and take the whole band of 47 px.
#[test]
fn a_box_does_not_go_where_rounded_steps_seem_to_lead() {
    let plan = page(
        "      view height=150\n",
        "padding-bottom=\"calc(0.87 * var(--exact-safe-area-inset-bottom, 0px))\"",
    );
    let mut sample = sample_at(291., 211.);
    sample.safe_area.bottom = 47.;
    // 2 / (1 - 0.87), of which the padding is 0.87.
    assert_eq!(shown(&plan, &[sample]), [0., 150., 291., 29.375]);
}

/// The outer box hands its own overlap on, which grows with it by a tenth of a pixel in each layout.
/// The inner one takes the most that this can become.
#[test]
fn a_box_in_a_reserving_box_that_grows_settles() {
    let plan = page_of(
        r#"      view height=346.1
      view -exact-safe-area-padding="0 0 4px"
        view padding-bottom="var(--exact-safe-area-inset-bottom, 0px)" testId="box"
          text "wwww"
"#,
    );
    let mut sample = sample_at(300., 400.);
    sample.safe_area.bottom = 34.;
    assert_eq!(shown(&plan, &[sample]), [0., 0., 300., 54.]);
}

/// Each second box lies on the lower edge of a box that grows into the band.
#[test]
fn a_box_beside_a_growing_one_settles() {
    let [top, bottom] = ["top", "bottom"].map(|e| format!("var(--exact-safe-area-inset-{e}, 0px)"));
    let beside = |spacer: i32, at: i32, style: String| {
        page_of(&format!(
            r#"      view height={spacer}
      view position="relative" padding-bottom="{bottom}"
        text "wwww"
        view position="absolute" left=0 bottom={at} {style} testId="box"
          text "ww"
"#
        ))
    };
    let sized = |height, [top, bottom]: [f32; 2]| {
        let mut sample = sample_at(300., height);
        (sample.safe_area.top, sample.safe_area.bottom) = (top, bottom);
        sample
    };
    // The first box takes eight passes. The inset of the second still changes in the last of them,
    // but neither side of its padding shows that.
    let sides =
        format!("padding-left=\"max(25px, {bottom})\" padding-right=\"min(12px, {bottom})\"");
    let sample = sized(245., [0., 34.]);
    assert_eq!(
        shown(&beside(200, 15, sides), &[sample]),
        [0., 19., 53., 16.]
    );
    // Two insets of the second box change against each other, and the first box moves it by equal
    // steps, so that it takes the whole band.
    let larger = format!("padding-top=\"max({bottom}, {top})\"");
    let sample = sized(78.625, [44., 44.]);
    assert_eq!(
        shown(&beside(20, 12, larger), &[sample]),
        [0., -12., 16., 60.]
    );
}

/// A box that its own inset moves out of the band, and back without it, keeps the inset that clears
/// the band.
#[test]
fn a_box_that_swings_stays_clear_of_the_band() {
    let [top, left] = ["top", "left"].map(|e| format!("var(--exact-safe-area-inset-{e}, 0px)"));
    let one = |style: String| format!("      view {style} testId=\"box\"\n        text \"wwww\"\n");
    // Each page has a band at one side only, so that nothing else shows the box that it is gone.
    for (elements, expected) in [
        (one(format!("margin-left=\"{left}\"")), [40., 0., 260., 16.]),
        (one(format!("position=\"relative\" top=\"{top}\"")), [0., 40., 300., 16.]),
        // The margin of the box around it has cleared the band.
        (
            format!(
                "      view margin-left=\"{left}\"\n        view margin-left=\"{left}\" testId=\"box\"\n          text \"wwww\"\n"
            ),
            [0., 0., 260., 16.],
        ),
    ] {
        let sized = |width, height, band| {
            let mut sample = sample_at(width, height);
            let area = &mut sample.safe_area;
            let side = if elements.contains(&top) { &mut area.top } else { &mut area.left };
            *side = band;
            sample
        };
        let [banded, wide] = [300., 320.].map(|width| sized(width, 400., 40.));
        let [bare, lower] = [sized(300., 400., 0.), sized(300., 500., 40.)];
        // In a higher window the page starts below the top band.
        let start = "      view height=\"calc(100vh - 400px)\"\n";
        let plan = page_of(&format!("{start}{elements}"));
        assert_eq!(shown(&plan, &[banded]), expected, "{elements}");
        assert_eq!(shown(&plan, &[bare, banded]), expected, "{elements}");
        assert_eq!(shown(&plan, &[wide, banded]), expected, "{elements}");
        // It is measured again where the band ends, and where something else moves it.
        for other in [bare, lower] {
            let there = shown(&plan, &[other]);
            assert_eq!(shown(&plan, &[banded, other]), there, "{elements}");
        }
        assert_ne!(shown(&plan, &[bare]), expected, "{elements}");
    }
}

/// A box that its margin moves clear of the band ends where the page opens, whatever the window was
/// before.
#[test]
fn a_box_moved_by_its_margin_does_not_depend_on_the_window_before() {
    let plan = page(
        "",
        "width=348 margin-left=\"calc(var(--exact-safe-area-inset-left, 0px) + 3%)\"",
    );
    let sized = |width, left| {
        let mut sample = sample_at(width, 402.);
        sample.safe_area.left = left;
        sample
    };
    let turned = sized(228., 62.);
    // 3% of the page is 6.84.
    let opened = shown(&plan, &[turned]);
    assert_eq!(opened[0], 68.875);
    for before in [
        sized(402., 0.),
        sized(874., 62.),
        sized(874., 30.),
        sized(500., 44.),
    ] {
        assert_eq!(shown(&plan, &[before, turned]), opened);
        assert_eq!(shown(&plan, &[turned, before, turned]), opened);
    }
}

/// From the insets of the window before, these boxes come to rest wider than on a page that opens.
#[test]
fn nested_boxes_do_not_keep_the_insets_of_the_window_before() {
    let inset = "padding-right=\"var(--exact-safe-area-inset-right, 0px)\"";
    let plan = page_of(&format!(
        "      view display=\"flex\"\n        view {inset} testId=\"box\"\n          view {inset}\n            view {inset}\n              view width=120 height=10\n"
    ));
    let sized = |left, right| {
        let mut sample = sample_at(200., 200.);
        (sample.safe_area.left, sample.safe_area.right) = (left, right);
        sample
    };
    let turned = sized(100., 60.);
    let opened = shown(&plan, &[turned]);
    assert_eq!(shown(&plan, &[sized(60., 100.), turned]), opened);
}

/// A margin or relative offset that reads an inset is measured at the edge where the box would be
/// without it (LLP 1123 D9). Every other length leaves the edge where it is.
#[test]
fn a_margin_is_measured_where_it_starts() {
    let [top, right, bottom, left] = ["top", "right", "bottom", "left"]
        .map(|edge| format!("var(--exact-safe-area-inset-{edge}, 0px)"));
    let least = |inset: &str| format!("max(16px, {inset})");
    let negative = |inset: &str| format!("calc(0px - max(16px, {inset}))");
    for (style, expected) in [
        (
            format!("margin-left=\"{}\"", least(&left)),
            [40., 0., 260., 16.],
        ),
        (
            format!("margin-right=\"{}\"", least(&right)),
            [0., 0., 270., 16.],
        ),
        (
            format!("margin-top=\"{}\"", least(&top)),
            [0., 50., 300., 16.],
        ),
        (
            format!("margin-top=\"auto\" margin-bottom=\"{}\"", least(&bottom)),
            [0., 364., 300., 16.],
        ),
        (
            format!("margin-left=\"calc({left} + 16px)\""),
            [56., 0., 244., 16.],
        ),
        // A percentage has its basis.
        (
            format!("margin-left=\"max(5%, {left})\""),
            [40., 0., 260., 16.],
        ),
        (
            format!("position=\"relative\" left=\"{}\"", least(&left)),
            [40., 0., 300., 16.],
        ),
        (
            format!("position=\"relative\" top=\"max(5%, {top})\""),
            [0., 50., 300., 16.],
        ),
        // One inset moves the box clear of the opposite edge.
        (
            format!("position=\"relative\" right=\"{}\"", negative(&left)),
            [40., 0., 300., 16.],
        ),
        // The start edge wins, which is the right one here.
        (
            format!(
                "position=\"relative\" left=\"{}\" right=\"{}\"",
                least(&left),
                least(&right)
            ),
            [-30., 0., 300., 16.],
        ),
        // The padding takes what the margin leaves.
        (
            format!("margin-left=\"{}\" padding-left=\"{left}\"", least(&left)),
            [40., 0., 260., 16.],
        ),
        (
            format!("margin-left=20 padding-left=\"{left}\""),
            [20., 0., 280., 16.],
        ),
        (
            format!("margin-left=-16 padding-left=\"{}\"", least(&left)),
            [-16., 0., 316., 16.],
        ),
        // Only the margin that reads an inset is left out, and not an offset beside it.
        (
            format!("margin-right=20 margin-left=\"{right}\""),
            [10., 0., 270., 16.],
        ),
        (
            format!(
                "position=\"relative\" left=20 margin-left=\"{}\"",
                least(&left)
            ),
            [40., 0., 280., 16.],
        ),
    ] {
        let direction = if expected[0] == -30. { "rtl" } else { "ltr" };
        let plan = page_of(&format!(
            "      view direction=\"{direction}\" display=\"flex\" flex-direction=\"column\" height=400\n        view {style} testId=\"box\"\n          text \"wwww\"\n"
        ));
        let mut sample = sample_at(300., 400.);
        sample.safe_area = SafeAreaInsets {
            top: 50.,
            right: 30.,
            bottom: 20.,
            left: 40.,
        };
        assert_eq!(
            shown(&plan, &[sample_at(300., 400.), sample]),
            expected,
            "{style}"
        );
        assert_eq!(shown(&plan, &[sample]), expected, "{style}");
    }
    // A negative margin takes back the padding around the box, and its own reaches the edge.
    let bleed = page_of(&format!(
        "      view padding-left=\"{0}\"\n        view margin-left=\"{1}\" padding-left=\"{0}\" testId=\"box\"\n          text \"wwww\"\n",
        least(&left),
        negative(&left)
    ));
    let mut sample = sample_at(300., 400.);
    sample.safe_area.left = 40.;
    assert_eq!(shown(&bleed, &[sample]), [0., 0., 300., 16.]);
}

/// The same for what a box reads of its controller's margins and readable content. Its padding
/// takes what its margin leaves of them.
#[test]
fn a_margin_that_reads_the_controllers_is_measured_where_it_starts() {
    let [start, end] =
        ["start", "end"].map(|edge| format!("var(--exact-container-margins-inset-{edge}, 0px)"));
    let [left, right] =
        ["left", "right"].map(|edge| format!("var(--exact-readable-content-inset-{edge}, 0px)"));
    let least = |inset: &str| format!("\"max(16px, {inset})\"");
    let [from_start, from_end, from_left, from_right] =
        [&start, &end, &left, &right].map(|i| least(i));
    let page_wide = "flex-shrink=0 height=16 width=\"100%\"";
    // The child shows the padding of its box.
    for (style, expected, of_child) in [
        (
            format!("margin-left={from_start}"),
            [40., 0., 260., 16.],
            [0., 0., 260., 16.],
        ),
        (
            format!("margin-right={from_end}"),
            [0., 0., 270., 16.],
            [0., 0., 270., 16.],
        ),
        (
            format!("margin-left=\"calc({start} + 16px)\""),
            [56., 0., 244., 16.],
            [0., 0., 244., 16.],
        ),
        (
            format!("position=\"relative\" left={from_start}"),
            [40., 0., 300., 16.],
            [0., 0., 300., 16.],
        ),
        (
            format!("position=\"absolute\" width=50 left={from_start}"),
            [40., 0., 50., 16.],
            [0., 0., 50., 16.],
        ),
        (
            format!("padding-left={from_start}"),
            [0., 0., 300., 16.],
            [40., 0., 260., 16.],
        ),
        (
            format!("margin-left=20 padding-left=\"{start}\""),
            [20., 0., 280., 16.],
            [20., 0., 260., 16.],
        ),
        (
            format!("margin-left={from_start} padding-left=\"{start}\""),
            [40., 0., 260., 16.],
            [0., 0., 260., 16.],
        ),
        // A page of a horizontal scroll view is between the view's own sides, its margin aside.
        (
            format!("{page_wide} margin-left={from_start}"),
            [40., 0., 300., 16.],
            [0., 0., 300., 16.],
        ),
        (
            format!("margin-left={from_left}"),
            [40., 0., 260., 16.],
            [0., 0., 260., 16.],
        ),
        (
            format!("margin-right={from_right}"),
            [0., 0., 270., 16.],
            [0., 0., 270., 16.],
        ),
        (
            format!("position=\"absolute\" width=50 left={from_left}"),
            [40., 0., 50., 16.],
            [0., 0., 50., 16.],
        ),
        (
            format!("padding-left={from_left}"),
            [0., 0., 300., 16.],
            [40., 0., 260., 16.],
        ),
        (
            format!("margin-left={from_left} padding-left=\"{left}\""),
            [40., 0., 260., 16.],
            [0., 0., 260., 16.],
        ),
    ] {
        let around = if style.contains(page_wide) {
            "scroll overflow-x=\"auto\" overflow-y=\"hidden\" display=\"flex\" width=\"100%\" height=100"
        } else {
            "view position=\"relative\" height=100"
        };
        for (ids, expected) in [(["box", "child"], expected), (["child", "box"], of_child)] {
            let plan = page_of(&format!(
                "      {around}\n        view {style} testId=\"{}\"\n          view height=16 testId=\"{}\"\n",
                ids[0], ids[1]
            ));
            let mut sample = sample_at(300., 400.);
            sample.regions = LayoutRegions::some([[0., 30., 0., 40.]; 5]);
            assert_eq!(
                shown(&plan, &[sample_at(300., 400.), sample]),
                expected,
                "{style}"
            );
            assert_eq!(shown(&plan, &[sample]), expected, "{style}");
        }
    }
}

/// The same for boxes that run from right to left, and for margins that reach into the band.
#[test]
fn a_margin_is_measured_alike_from_right_to_left_and_outwards() {
    // The left and right inset as a box reads them that runs from left to right, then one that runs
    // from right to left.
    let names = |left: &str, right: &str| [left, right].map(|n| format!("var(--exact-{n}, 0px)"));
    let physical = |kind: &str| {
        let pair = || {
            names(
                &format!("{kind}-inset-left"),
                &format!("{kind}-inset-right"),
            )
        };
        [pair(), pair()]
    };
    let [start, end] = [
        "container-margins-inset-start",
        "container-margins-inset-end",
    ];
    for [ltr, rtl] in [
        physical("safe-area"),
        physical("readable-content"),
        [names(start, end), names(end, start)],
    ] {
        // `+L` is at least 16px and the left inset, and `-L` takes the same away.
        for (around, style, expected, of_child) in [
            ("rtl", "margin-right=+R", [0., 270.], [0., 270.]),
            ("rtl", "margin-left=+L", [40., 260.], [0., 260.]),
            (
                "rtl",
                "margin-left=+L margin-right=+R",
                [40., 230.],
                [0., 230.],
            ),
            (
                "rtl",
                "margin-right=+R padding-right=+R",
                [0., 270.],
                [0., 254.],
            ),
            (
                "rtl",
                "margin-right=20 padding-right=+R",
                [0., 280.],
                [0., 264.],
            ),
            (
                "rtl",
                "position=\"relative\" right=+R",
                [-30., 300.],
                [0., 300.],
            ),
            (
                "rtl",
                "position=\"relative\" left=+L",
                [40., 300.],
                [0., 300.],
            ),
            ("rtl", "width=100 margin-right=+R", [170., 100.], [0., 100.]),
            ("ltr", "margin-left=-L", [-40., 340.], [0., 340.]),
            ("ltr", "margin-right=-R", [0., 330.], [0., 330.]),
            (
                "ltr",
                "margin-left=-L padding-left=+L",
                [-40., 340.],
                [40., 300.],
            ),
            (
                "ltr padding-left=+L",
                "margin-left=-L",
                [0., 300.],
                [0., 300.],
            ),
            (
                "ltr padding-left=+L",
                "margin-left=-L padding-left=+L",
                [0., 300.],
                [40., 260.],
            ),
            (
                "ltr padding-right=+R",
                "margin-right=-R padding-right=+R",
                [0., 300.],
                [0., 270.],
            ),
            (
                "rtl padding-right=+R",
                "margin-right=-R padding-right=+R",
                [0., 300.],
                [0., 270.],
            ),
            (
                "rtl padding-left=+L",
                "margin-left=-L margin-right=+R",
                [0., 270.],
                [0., 270.],
            ),
            (
                "ltr",
                "position=\"relative\" left=-L",
                [-40., 300.],
                [0., 300.],
            ),
        ] {
            let (direction, padding) = around.split_once(' ').unwrap_or((around, ""));
            let [left, right] = if direction == "rtl" { &rtl } else { &ltr };
            let lengths = |text: &str| {
                let least = |inset| format!("\"max(16px, {inset})\"");
                let taken = |inset| format!("\"calc(0px - max(16px, {inset}))\"");
                text.replace("+L", &least(left))
                    .replace("+R", &least(right))
                    .replace("-L", &taken(left))
                    .replace("-R", &taken(right))
            };
            for (ids, [x, width]) in [(["box", "child"], expected), (["child", "box"], of_child)] {
                let plan = page_of(&format!(
                    "      view direction=\"{direction}\" {}\n        view {} testId=\"{}\"\n          view height=16 testId=\"{}\"\n",
                    lengths(padding),
                    lengths(style),
                    ids[0],
                    ids[1]
                ));
                let mut sample = sample_at(300., 400.);
                (sample.safe_area.left, sample.safe_area.right) = (40., 30.);
                sample.regions = LayoutRegions::some([[0., 30., 0., 40.]; 5]);
                let expected = [x, 0., width, 16.];
                let name = format!("{left}: {around}, {style}, {}", ids[0]);
                assert_eq!(
                    shown(&plan, &[sample_at(320., 400.), sample]),
                    expected,
                    "{name}"
                );
                assert_eq!(shown(&plan, &[sample]), expected, "{name}");
            }
        }
    }
}

/// The layout margins that the host measures for a view itself count for its margin as they are.
#[test]
fn a_margin_takes_what_its_view_reports() {
    let plan = compile(
        r#"
component App
  view
    scroll height=180
      view testId="box" height=16 margin-left="max(16px, var(--exact-layout-margins-inset-left, 0px))"
"#,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(300., 400.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    sync_snapshot(&mut engine, &mut scene);
    let id = mounted(&mut engine, &scene, "box");
    let mut regions = LayoutRegions::some([[0.; 4]; 5]);
    regions.edges[1][3] = 30.;
    let revision = scene.header.revision;
    assert_eq!(
        engine.update_view_geometry(revision, id, regions, None, None, 0),
        Verdict::Accepted
    );
    sync_snapshot(&mut engine, &mut scene);
    assert_eq!(node_frame(&mut engine, &scene, "box"), (30., 0., 270., 16.));
}

/// A centered box moves its own sides as the controller's margins that it reads make it wider.
#[test]
fn a_box_that_its_margins_widen_settles() {
    let side = |side: &str| format!("var(--exact-container-margins-inset-{side}, 16px)");
    for (widest, margin, expected) in [
        // The steps lead out of the margins, or up to the controller's sides.
        (832, 20., [21., 0., 832., 16.]),
        (714, 84., [0., 0., 874., 16.]),
    ] {
        let plan = page(
            "",
            &format!(
                "max-width={widest} margin=\"0 auto\" padding-left=\"{}\" padding-right=\"{}\"",
                side("start"),
                side("end")
            ),
        );
        let mut sample = sample_at(874., 402.);
        (sample.safe_area.left, sample.safe_area.right) = (62., 62.);
        sample.regions = LayoutRegions::some([[0., margin, 0., margin]; 5]);
        assert_eq!(shown(&plan, &[sample]), expected);
    }
}

/// The keyboard's inset steps like a side's.
#[test]
fn a_box_that_grows_under_the_keyboard_settles() {
    let plan = page(
        "      view height=200\n",
        "padding-bottom=\"var(--exact-keyboard-inset-bottom, 0px)\"",
    );
    let sized = |keyboard| {
        let mut sample = sample_at(300., 543.);
        sample.keyboard_height = keyboard;
        sample
    };
    // One pixel of it is under the keyboard at first.
    let grown = [0., 200., 300., 16. + 328.];
    assert_eq!(shown(&plan, &[sized(328.)]), grown);
    assert_eq!(shown(&plan, &[sized(0.), sized(328.)]), grown);
    assert_eq!(
        shown(&plan, &[sized(328.), sized(0.)]),
        [0., 200., 300., 16.]
    );
}
