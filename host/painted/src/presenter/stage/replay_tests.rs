//! Removed drawings on retained backends, including a replay through Raster,
//! and blended SVG rows on the GPU painters against the CPU painter.
use super::through::SWAP;
use super::*;

fn backend(canvas: bool) -> Option<Box<dyn Backend>> {
    if canvas {
        Some(Box::new(crate::canvas::Recorder::new()))
    } else {
        Some(Box::new(crate::test_device(crate::gpu::Gpu::new())?))
    }
}

/// Away from edges `painted` is the CPU painter's frame: a pixel whose 3×3
/// neighbourhood in `cpu` is one colour is within 8 per channel of it.
/// Painters antialias an edge differently.
fn compare_interiors(cpu: &Pixmap, painted: &Pixmap, case: &str, failures: &mut Vec<String>) {
    assert_eq!(
        (cpu.width(), cpu.height()),
        (painted.width(), painted.height()),
        "{case}"
    );
    let (w, h) = (cpu.width() as usize, cpu.height() as usize);
    let cpu = cpu.data().as_chunks::<4>().0;
    let painted = painted.data().as_chunks::<4>().0;
    let mut first = None;
    let mut count = 0;
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let at = y * w + x;
            let expected = cpu[at];
            let actual = painted[at];
            if actual
                .iter()
                .zip(expected)
                .all(|(&a, e)| a.abs_diff(e) <= 8)
            {
                continue;
            }
            if [at - w, at, at + w]
                .iter()
                .all(|&mid| cpu[mid - 1..=mid + 1].iter().all(|p| *p == expected))
            {
                first.get_or_insert((x, y, actual, expected));
                count += 1;
            }
        }
    }
    if let Some((x, y, actual, expected)) = first {
        failures.push(format!("{case}: {count} interior pixels differ, first at ({x}, {y}): {actual:?}, expected {expected:?}"));
    }
}

const TRANSFORMS: [(&str, f64, f64, (f64, f64)); 5] = [
    ("", 1., 0., (0., 0.)),
    ("scale=0.8", 0.8, 0., (0., 0.)),
    ("scale=1.25", 1.25, 0., (0., 0.)),
    ("translate=\"30px 20px\"", 1., 0., (30., 20.)),
    ("scale=0.8 rotate=\"30deg\"", 0.8, 30., (0., 0.)),
];

const ROW_WIDTH: u32 = 100;
const ROW_HEIGHT: u32 = 50;

fn blended_rect(height: u32) -> String {
    format!(r##"rect width={ROW_WIDTH} height={height} fill="#ff0000" mix-blend-mode="multiply""##)
}

fn row_dimensions(source: &str) -> String {
    source
        .replace("ROW_WIDTH", &ROW_WIDTH.to_string())
        .replace("ROW_HEIGHT", &ROW_HEIGHT.to_string())
}

fn assert_black_area(frame: &Pixmap, expected: f64, case: &str) {
    let black = frame
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| **p == [0, 0, 0, 255])
        .count();
    assert!(
        expected > 0. && black as f64 >= 0.8 * expected,
        "{case}: {black} black pixels for {expected} pixels of visible rows"
    );
}

#[test]
fn a_blended_row_wider_than_a_gpu_image_matches_the_cpu_painter() {
    const SOURCE: &str = r##"component App
  view
    box width=120 height=80 background-color="#00ff00"
      scroll testId="port" width=120 height=80
        list width=5000
          svg testId="wide" width=5000 height=50
            rect width=5000 height=50 fill="#ff0000" mix-blend-mode="multiply"
          box height=80
"##;
    let plan = crate::test_plan(SOURCE);
    let mut oracle: Vec<Arc<Pixmap>> = Vec::new();
    let mut failures = Vec::new();
    for (choice, name) in [
        (PainterChoice::Cpu, "cpu"),
        (PainterChoice::Gpu, "gpu"),
        (PainterChoice::Ink, "ink"),
    ] {
        let Some((mut p, error)) = crate::test_device(Presenter::boot_with(
            &plan,
            (),
            (120., 80.),
            2.,
            PathBuf::new(),
            choice,
        )) else {
            continue;
        };
        assert!(error.is_none(), "{error:?}");
        let port = id(&p, "port");
        // The row's near end, then its far end: the recording holds both.
        for (i, x) in [0., 4800.].into_iter().enumerate() {
            assert_eq!(p.scroll_to(port, (x, 0.)), Some((x, 0.)));
            let frame = p.frame();
            assert_eq!(p.brush.backend(), name);
            if choice == PainterChoice::Cpu {
                assert_eq!(
                    frame.pixel(100, 50).unwrap().demultiply(),
                    tiny_skia::ColorU8::from_rgba(0, 0, 0, 255),
                    "scroll {x}"
                );
                oracle.push(frame);
                continue;
            }
            if choice == PainterChoice::Gpu {
                let row = p.host().kernel().node(id(&p, "wide")).unwrap().key;
                assert!(p.brush.retained_row_id(row).is_some());
            }
            compare_interiors(
                &oracle[i],
                &frame,
                &format!("{name}, scroll {x}"),
                &mut failures,
            );
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_blended_svg_element_keeps_the_antialiasing_at_its_edges() {
    const HAIRLINE: &str = r##"path d="M0 10.25 H40" fill="none" stroke="#000000" stroke-width=0.25 stroke-miterlimit=1"##;
    let paint = |element: &str| {
        let source = format!(
            r##"component App
  view
    box width=40 height=20 background-color="#ffffff"
      svg width=40 height=20
        clipPath id="above"
          rect width=40 height=10
        clipPath id="right"
          rect x=10.5 width=29.5 height=20
        {element}
"##
        );
        let (mut p, error) = Presenter::boot_with(
            &crate::test_plan(&source),
            (),
            (40., 20.),
            1.,
            PathBuf::new(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        p.frame()
    };
    // Each element, with the pixels read and whether it inks them.
    let cases = [
        // A stroke in pixel row 10 whose antialiasing reaches row 9.
        (
            HAIRLINE.to_string(),
            [(20, 9, true), (20, 10, true), (20, 11, false)],
        ),
        // Its own clip leaves only row 9 of it.
        (
            format!("{HAIRLINE} clip-path=\"url(#above)\""),
            [(20, 9, true), (20, 10, false), (20, 11, false)],
        ),
        // A fill and its clip that meet inside pixel column 10.
        (
            "rect width=10.5 height=20 fill=\"#000000\" clip-path=\"url(#right)\"".to_string(),
            [(9, 10, false), (10, 10, true), (11, 10, false)],
        ),
    ];
    for (element, pixels) in cases {
        let normal = paint(&element);
        let blended = paint(&format!("{element} mix-blend-mode=\"multiply\""));
        for (x, y, inked) in pixels {
            let expected = normal.pixel(x, y).unwrap();
            assert_eq!(expected.red() < 255, inked, "{element}, ({x}, {y})");
            assert_eq!(
                blended.pixel(x, y).unwrap(),
                expected,
                "{element}, ({x}, {y})"
            );
        }
    }
}

#[test]
fn fractional_scroll_keeps_local_blended_rows() {
    let rect = blended_rect(ROW_HEIGHT);
    let rows = format!(
        "        svg testId=\"island\" width={ROW_WIDTH} height={ROW_HEIGHT}\n          {rect}\n"
    );
    let plan = crate::test_plan(&format!(
        "component App\n  view\n    scroll testId=\"port\" width=120 height=100\n      list width=120\n{}",
        rows.repeat(4),
    ));
    let Some((mut p, error)) = crate::test_device(Presenter::boot_with(
        &plan,
        (),
        (120., 100.),
        1.,
        PathBuf::new(),
        PainterChoice::Gpu,
    )) else {
        return;
    };
    assert!(error.is_none(), "{error:?}");
    assert_eq!(p.scroll_to(id(&p, "port"), (0., 25.5)), Some((0., 25.5)));
    p.frame();
    assert_eq!(p.brush.backend(), "gpu");
    let keys = p.host().kernel().find_by_test_id("island").to_vec();
    let recordings = |p: &Presenter<()>| {
        keys.iter()
            .filter_map(|&key| p.brush.retained_row_id(key))
            .collect::<Vec<_>>()
    };
    let first = recordings(&p);
    assert!(first.len() > 1);
    p.repaint();
    p.frame();
    assert_eq!(recordings(&p), first);
}

#[test]
fn scrolling_blended_svg_rows_match_the_cpu_painter() {
    use vello::kurbo::{Affine, Point};

    const WINDOW: u32 = 300;
    const PORT: u32 = 220;
    // Off the window's edge under a quarter turn: vello loses a row of tiles
    // where a clip's edge lies on it, blended or not.
    const ROW_INSET: u32 = 16;
    const FIRST_PAINT: u32 = 35;
    let row = |paint_height| {
        let rect = blended_rect(paint_height);
        format!(
            r#"            svg width={ROW_WIDTH} height={ROW_HEIGHT} box-sizing="border-box" padding-left={ROW_INSET} padding-right={ROW_INSET}
              {rect}
"#
        )
    };
    let rows = row(FIRST_PAINT) + &row(ROW_HEIGHT).repeat(13);
    let offsets = [0., 30., 125., 260., 90.];
    let mut failures = Vec::new();
    let cases = TRANSFORMS.into_iter().map(|pose| (pose, 1.)).chain([
        (("rotate=\"90deg\"", 1., 90., (0., 0.)), 1.),
        (TRANSFORMS[2], 2.),
    ]);
    for ((attrs, zoom, degrees, shift), scale) in cases {
        let plan = crate::test_plan(&format!(
            r##"component App
  view
    box width={WINDOW} height={WINDOW} background-color="#00ff00"
      box width={WINDOW} height={WINDOW} {attrs}
        scroll testId="scroller" width={WINDOW} height={PORT}
          list width={WINDOW}
{rows}"##
        ));
        let center = f64::from(WINDOW) / 2.;
        let to_port = (Affine::scale(f64::from(scale))
            * Affine::translate((center + shift.0, center + shift.1))
            * Affine::rotate(degrees.to_radians())
            * Affine::scale(zoom)
            * Affine::translate((-center, -center)))
        .inverse();
        let mut oracle = Vec::new();
        for (choice, name) in [
            (PainterChoice::Cpu, "cpu"),
            (PainterChoice::Gpu, "gpu"),
            (PainterChoice::Ink, "ink"),
        ] {
            let Some((mut p, error)) = crate::test_device(Presenter::boot_with(
                &plan,
                (),
                (WINDOW as f32, WINDOW as f32),
                scale,
                PathBuf::new(),
                choice,
            )) else {
                continue;
            };
            assert!(error.is_none(), "{error:?}");
            let port = id(&p, "scroller");
            p.frame();
            for (i, y) in offsets.into_iter().enumerate() {
                assert_eq!(p.scroll_to(port, (0., y)), Some((0., y)));
                let frame = p.frame();
                assert_eq!(p.brush.backend(), name);
                if choice == PainterChoice::Cpu {
                    // Count pixel centers in the painted strip, cut to the scroll port
                    // in its own space and to the window in device space.
                    let visible = (0..frame.height())
                        .flat_map(|j| (0..frame.width()).map(move |i| (i, j)))
                        .filter(|&(i, j)| {
                            let at = to_port * Point::new(f64::from(i) + 0.5, f64::from(j) + 0.5);
                            (f64::from(ROW_INSET)..f64::from(ROW_WIDTH - ROW_INSET)).contains(&at.x)
                                && (0. ..f64::from(PORT)).contains(&at.y)
                                && !(f64::from(FIRST_PAINT)..f64::from(ROW_HEIGHT))
                                    .contains(&(at.y + f64::from(y)))
                        })
                        .count();
                    assert_black_area(
                        &frame,
                        visible as f64,
                        &format!("{attrs:?}, device scale {scale}, scroll {y}"),
                    );
                    let rgb = |x, y| {
                        let c = frame.pixel(x, y).unwrap();
                        [c.red(), c.green(), c.blue()]
                    };
                    if attrs.is_empty() {
                        assert_eq!(rgb(50, 25), [0, 0, 0], "offset {y}");
                        assert_eq!(rgb(150, 25), [0, 255, 0], "offset {y}");
                        if y < FIRST_PAINT as f32 {
                            let edge = FIRST_PAINT - y as u32;
                            assert_eq!(rgb(50, edge - 1), [0, 0, 0], "offset {y}");
                            assert_eq!(rgb(50, edge), [0, 255, 0], "offset {y}");
                        }
                    } else if attrs == "scale=0.8" {
                        assert_eq!(rgb(10, 50), [0, 255, 0], "offset {y}");
                    }
                    oracle.push(frame);
                } else {
                    compare_interiors(
                        &oracle[i],
                        &frame,
                        &format!("{name}, {attrs:?}, device scale {scale}, scroll {y}"),
                        &mut failures,
                    );
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A route of three blended rows that a swap removes, under an ancestor that
/// stays.
const KEPT_ROWS: &str = r##"component App
  state second = false
  action swap
    second = !second
  view
    main navigationKey=(second ? "b" : "a") viewport-fit="cover" width="100%" height="100%" background-color="OUTER"
      column position="relative" height="100%" SCALER
        if !second
          column role="tabpanel" id="panel-a" position="absolute" inset=0
            column navigationKey="a" testId="leaving" position="absolute" inset=0 INNER
              button press=swap testId="swap" height=40 aria-label="Swap"
              list width=300 margin-left=LIST_LEFT margin-top=90 appearance="none"
                svg width=ROW_WIDTH height=ROW_HEIGHT
                  BLENDED_RECT
                svg width=ROW_WIDTH height=ROW_HEIGHT
                  BLENDED_RECT
                svg width=ROW_WIDTH height=ROW_HEIGHT
                  BLENDED_RECT
        if second
          column role="tabpanel" id="panel-b" position="absolute" inset=0
            column navigationKey="b" position="absolute" inset=0
      row role="tablist" position="absolute" bottom=0
        button role="tab" aria-controls="panel-a" aria-selected=(!second) press=swap aria-label="First" width=40 height=40
        button role="tab" aria-controls="panel-b" aria-selected=second press=swap aria-label="Second" width=40 height=40
"##;

/// [`KEPT_ROWS`] with the ancestor's `pose`, the list `left` of the route's
/// edge, and the green on `main` behind the route or on the route.
fn kept_rows(pose: &str, left: u32, green_on_route: bool) -> String {
    let (outer, inner) = match green_on_route {
        true => ("#0000ff", "background-color=\"#00ff00\""),
        false => ("#00ff00", ""),
    };
    row_dimensions(
        &KEPT_ROWS
            .replace("SCALER", pose)
            .replace("OUTER", outer)
            .replace("INNER", inner)
            .replace("LIST_LEFT", &left.to_string())
            .replace("BLENDED_RECT", &blended_rect(ROW_HEIGHT)),
    )
}

/// The frames before the swap, at it and 40 ms into the fade, on `backend`
/// or the CPU painter.
fn swap_frames(source: &str, backend: Option<Box<dyn Backend>>) -> [Arc<Pixmap>; 3] {
    let mut p = phone_source(source);
    let name = backend.as_deref().map_or("cpu", Backend::name);
    if let Some(backend) = backend {
        p.brush.replace_backend(backend);
        p.dirty = true;
    }
    let route = p.host().kernel().node(id(&p, "leaving")).unwrap().key;
    after(&mut p, 0.);
    let live = p.frame();
    assert_eq!(p.brush.backend(), name);
    tap(&mut p, "swap");
    [
        live,
        after_swap(&mut p, route, name, 0.),
        after_swap(&mut p, route, name, 40.),
    ]
}

/// `source`'s swap on vello and Ink against the CPU painter's `cpu` frames.
fn compare_swaps(source: &str, cpu: &[Arc<Pixmap>; 3], case: &str, failures: &mut Vec<String>) {
    let backends: [Option<Box<dyn Backend>>; 2] = [
        crate::test_device(crate::gpu::Gpu::new()).map(|b| Box::new(b) as _),
        crate::test_device(crate::ink::Ink::new()).map(|b| Box::new(b) as _),
    ];
    for backend in backends.into_iter().flatten() {
        let name = backend.name();
        let painted = swap_frames(source, Some(backend));
        for (phase, (cpu, painted)) in ["live", "0 ms", "40 ms"]
            .into_iter()
            .zip(cpu.iter().zip(&painted))
        {
            compare_interiors(cpu, painted, &format!("{name}, {case}, {phase}"), failures);
        }
    }
}

#[test]
fn kept_blended_svg_rows_match_the_cpu_painter_through_a_tab_switch() {
    let mut failures = Vec::new();
    for (attrs, zoom, _, _) in TRANSFORMS {
        for green_on_route in [false, true] {
            let source = kept_rows(attrs, 80, green_on_route);
            let case = format!("{attrs:?}, green on the route: {green_on_route}");
            let cpu = swap_frames(&source, None);
            // The list's margins keep all three rows inside the window in every pose.
            let area = 3. * f64::from(ROW_WIDTH * ROW_HEIGHT) * zoom.powi(2);
            for (phase, frame) in ["live", "0 ms"].into_iter().zip(&cpu) {
                assert_black_area(frame, area, &format!("{case}, {phase}"));
            }
            compare_swaps(&source, &cpu, &case, &mut failures);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A kept drawing holds what the window cut when it was recorded: the
/// ancestor shrinks with the swap and brings the rows' far ends into view.
#[test]
fn a_kept_blended_row_shows_what_the_window_cut_when_it_was_recorded() {
    const LEFT: u32 = 350;
    let pose = "scale=(second ? 0.8 : 1) transform-origin=\"0 0\"";
    let source = kept_rows(pose, LEFT, true);
    let cpu = swap_frames(&source, None);
    let row = f64::from(ROW_WIDTH * ROW_HEIGHT);
    let shown = f64::from(WINDOW.size.0) - f64::from(LEFT);
    assert!(shown < f64::from(ROW_WIDTH));
    assert_black_area(&cpu[0], 3. * shown * f64::from(ROW_HEIGHT), "live");
    assert_black_area(&cpu[1], 3. * row * 0.8 * 0.8, "0 ms");
    let mut failures = Vec::new();
    compare_swaps(&source, &cpu, pose, &mut failures);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn after_swap(p: &mut Presenter<()>, route: NodeKey, backend: &str, ms: f64) -> Arc<Pixmap> {
    after(p, ms);
    assert!(through::through(p));
    assert!(p.host().kernel().node_by_key(route).is_none());
    assert!(p.brush.kept(route));
    let frame = p.frame();
    assert_eq!(p.brush.backend(), backend);
    frame
}

/// The filter the tests give a surviving ancestor. Canvas's reader declines
/// a blur under half a device pixel (`canvas/filter.rs`), so with `cpu` the
/// painter runs the chain into a picture there as every other backend does.
fn opacity(cpu: bool) -> &'static str {
    match cpu {
        true => "opacity(0.9) blur(0.1px)",
        false => "opacity(0.9)",
    }
}

fn shrinking_source(effect: &str) -> String {
    SWAP.replace("height=\"100%\"", "height=(second ? 100 : 600)")
        .replace(
            "main navigationKey=",
            &format!("main testId=\"effect\" {effect} navigationKey="),
        )
}

#[test]
fn a_surviving_filter_includes_the_removed_branches_paint_bounds() {
    let mut p = phone_source(&shrinking_source("filter=\"opacity(0.9)\""));
    let before = p.frame().pixel(200, 500).unwrap();
    assert!(before.red() > 200 && before.green() < 30);
    tap(&mut p, "swap");
    after(&mut p, 0.0);
    assert!(through::through(&p));
    assert_eq!(p.frame().pixel(200, 500).unwrap(), before);
}

#[test]
fn a_surviving_plane_includes_the_removed_branches_paint_bounds() {
    let mut p = phone_source(&shrinking_source(
        "rotate=\"y 10deg\" transform-origin=\"0 0\"",
    ));
    let effect = id(&p, "effect");
    assert!(p.host().presented(effect).rotate_axis.is_3d());
    after(&mut p, 0.0);
    let before = p.frame().pixel(200, 500).unwrap();
    assert!(before.red() > 200 && before.green() < 30);
    tap(&mut p, "swap");
    after(&mut p, 0.0);
    assert!(through::through(&p));
    assert_eq!(p.frame().pixel(200, 500).unwrap(), before);
}

#[test]
fn a_surviving_filters_bounds_follow_live_descendant_placement() {
    let source = SHRINKING_PANELS.replace("EFFECT", "filter=\"opacity(0.9)\"")
        .replace("SCALER", "scale=(second ? 0.8 : 1) translate=(second ? \"30px 20px\" : \"0 0\") transform-origin=\"0 0\"");
    let mut p = phone_source(&source);
    tap(&mut p, "swap");
    after(&mut p, 0.0);
    let pixel = p.frame().pixel(200, 450).unwrap();
    assert!(through::through(&p));
    assert!(pixel.red() > 200 && pixel.green() < 30, "{pixel:?}");
}

#[test]
fn a_removed_row_keeps_its_page_placement() {
    let Some(backend) = backend(false) else {
        return;
    };
    let source = SWAP.replace(
        "main navigationKey=",
        "main overflow=\"scroll\" navigationKey=",
    );
    let mut p = phone_source(&source);
    p.brush.replace_backend(backend);
    after(&mut p, 0.0);
    assert_eq!(red(&mut p, 20, 200), 0);
    tap(&mut p, "swap");
    after(&mut p, 20.0);
    assert_eq!(red(&mut p, 20, 200), 0, "no paint left of the old route");
    assert!(red(&mut p, 200, 500) > 150);
}

#[test]
fn gpu_rows_replay_when_a_surviving_ancestor_gains_a_filter() {
    filtered_rows(false);
}

#[test]
fn canvas_rows_replay_when_a_surviving_ancestor_gains_a_filter() {
    filtered_rows(true);
}

/// A chain Canvas's reader runs keeps the outgoing rows: the stream draws
/// them inside its `FILTER`.
#[test]
fn canvas_draws_the_outgoing_rows_through_a_surviving_ancestors_filter() {
    let source = SWAP.replace("main navigationKey=", "main filter=(second ? \"opacity(0.9)\" : \"none\") navigationKey=")
        .replace("          button press=swap", "          column overflow=\"scroll\" width=200 height=400\n            column\n              for i in [1, 2, 3, 4] key=i\n                column width=180 height=80 background-color=\"#00ff00\"\n          button press=swap");
    let mut p = phone_source(&source);
    p.brush
        .replace_backend(Box::new(crate::canvas::Recorder::new()));
    after(&mut p, 0.0);
    p.host
        .dispatch_at(id(&p, "swap"), Event::Press, p.host().now());
    assert_eq!(p.after_commit(), None);
    after(&mut p, 0.0);
    assert!(through::through(&p));
    assert!(crate::canvas::filtered_row_draws() >= 4);
}

#[test]
fn gpu_rows_stay_inside_a_removed_sticky_containers_opacity() {
    for filtered in [false, true] {
        let Some(backend) = backend(false) else {
            return;
        };
        sticky_rows(backend, false, filtered);
    }
}

#[test]
fn canvas_rows_stay_inside_a_removed_sticky_containers_opacity() {
    sticky_rows(Box::new(crate::canvas::Recorder::new()), true, true);
}

fn sticky_rows(backend: Box<dyn Backend>, canvas: bool, filtered: bool) {
    let source = SWAP
        .replace("background-image=\"linear-gradient(#ff0000, #ff0000)\"", "")
        .replace("main navigationKey=", if filtered {
            if canvas {
                "main filter=(second ? \"opacity(0.9) blur(0.1px)\" : \"none\") navigationKey="
            } else {
                "main filter=(second ? \"opacity(0.9)\" : \"none\") navigationKey="
            }
        } else {
            "main navigationKey="
        })
        .replace("          button press=swap", "          column position=\"sticky\" top=0 opacity=0.5\n            column overflow=\"scroll\" width=200 height=240\n              column\n                for i in [1, 2, 3, 4] key=i\n                  column width=180 height=80 background-color=\"#ff0000\"\n          button press=swap");
    let mut p = phone_source(&source);
    p.brush.replace_backend(backend);
    after(&mut p, 0.0);
    assert!(p.brush.rows_referred().0 > 0);
    if !canvas {
        assert!(red(&mut p, 100, 150).abs_diff(128) <= 1);
    }
    p.host
        .dispatch_at(id(&p, "swap"), Event::Press, p.host().now());
    assert_eq!(p.after_commit(), None);
    after(&mut p, 0.0);
    assert!(through::through(&p));
    let frame = p.frame().clone();
    let pixels = if canvas {
        let [id, _, _] = crate::canvas::pending_pictures()
            .into_iter()
            .max_by_key(|p| p[0])
            .unwrap();
        let crate::canvas::Picture::Canvas(pixels) = crate::canvas::image(id).unwrap() else {
            panic!("the filtered outgoing drawing")
        };
        pixels
    } else {
        frame
    };
    let expected = if filtered { 115 } else { 128 };
    let ground = if filtered && !canvas { 25 } else { 0 };
    let pixel = pixels.pixel(100, 150).unwrap();
    assert!(
        pixel.red().abs_diff(expected + ground) <= 1 && pixel.green().abs_diff(ground) <= 1,
        "canvas={canvas}, filtered={filtered}: {pixel:?}"
    );
}

fn filtered_rows(canvas: bool) {
    let Some(backend) = backend(canvas) else {
        return;
    };
    let filter = format!(
        "main filter=(second ? \"{}\" : \"none\") navigationKey=",
        opacity(canvas)
    );
    let source = SWAP.replace("main navigationKey=", &filter)
        .replace("          button press=swap", "          column overflow=\"scroll\" width=200 height=400\n            column\n              for i in [1, 2, 3, 4] key=i\n                column width=180 height=80 background-color=\"#00ff00\"\n          button press=swap");
    {
        let mut p = phone_source(&source);
        p.brush.replace_backend(backend);
        after(&mut p, 0.0);
        assert!(p.brush.rows_referred().0 > 0);
        // The button is below the list; dispatch without hit targeting.
        p.host
            .dispatch_at(id(&p, "swap"), Event::Press, p.host().now());
        assert_eq!(p.after_commit(), None);
        after(&mut p, 0.0);
        assert!(through::through(&p));
        if canvas {
            let green = crate::canvas::pending_pictures()
                .into_iter()
                .any(|[id, _, _]| {
                    let picture = crate::canvas::image(id).unwrap();
                    picture
                        .as_ref()
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|px| px[1] > 200 && px[0] < 30)
                        .count()
                        > 1000
                });
            assert!(green, "the filtered outgoing rows reach Canvas");
        } else {
            let px = p.frame().pixel(100, 150).unwrap();
            assert!(
                px.green() > 200 && px.red() < 80,
                "the outgoing row: {px:?}"
            );
        }
    }
}

#[test]
fn sticky_descendants_follow_a_surviving_scrollers_live_scroll() {
    let source = SWAP
        .replace(
            "main navigationKey=",
            "main testId=\"port\" overflow=\"scroll\" -exact-safe-area-ignore=\"container\" navigationKey=",
        )
        .replace("height=\"100%\"", "height=400")
        .replace(
            "      if !second\n        column navigationKey=\"a\" testId=\"original\" position=\"absolute\" left=40 top=100 right=0 bottom=0 background-image=\"linear-gradient(#ff0000, #ff0000)\"",
            "      if !second\n        column role=\"tabpanel\" id=\"panel-a\" testId=\"branch\" height=1000 position=\"relative\"\n          column position=\"sticky\" top=100 height=100 background-color=\"#ff0000\"\n          column navigationKey=\"a\" testId=\"original\" position=\"absolute\" inset=0 -exact-safe-area-ignore=\"container\"",
        )
        .replace("          button press=swap", "            button press=swap")
        .replace("            text \"Swap\"", "              text \"Swap\"")
        .replace(
            "      if second\n        column navigationKey=\"b\"",
            "      column height=1000\n      if second\n        column role=\"tabpanel\" id=\"panel-b\" position=\"absolute\" inset=0\n          column navigationKey=\"b\"",
        )
        .replace("          text \"Second root\"", "            text \"Second root\"\n      row role=\"tablist\" position=\"absolute\" top=400 width=1 height=1 opacity=0\n        button role=\"tab\" aria-controls=\"panel-a\" aria-selected=(!second)\n          text \"A\"\n        button role=\"tab\" aria-controls=\"panel-b\" aria-selected=second\n          text \"B\"");
    for filter in ["", "filter=\"opacity(0.9)\""] {
        let source = source.replace("testId=\"branch\"", &format!("testId=\"branch\" {filter}"));
        let mut p = phone_source(&source);
        let port = id(&p, "port");
        p.scroll.insert(port, (0.0, 100.0));
        p.dirty = true;
        let before = red(&mut p, 200, 150);
        assert!(before > 200);
        p.host
            .dispatch_at(id(&p, "swap"), Event::Press, p.host().now());
        assert_eq!(p.after_commit(), None);
        after(&mut p, 0.0);
        p.scroll.insert(port, (0.0, 200.0));
        p.dirty = true;
        assert!(red(&mut p, 200, 150).abs_diff(before) <= 1, "{filter}");
        assert_eq!(red(&mut p, 200, 250), 0, "{filter}");
    }
}

#[test]
fn sticky_replay_in_a_retained_row_follows_live_scroll() {
    let source = SWAP
        .replace("height=\"100%\"", "height=400")
        .replace(
            "      if !second\n        column navigationKey=\"a\" testId=\"original\" position=\"absolute\" left=40 top=100 right=0 bottom=0 background-image=\"linear-gradient(#ff0000, #ff0000)\"",
            "      if !second\n        column role=\"tabpanel\" id=\"panel-a\" testId=\"branch\" position=\"sticky\" top=100 height=100 background-color=\"#ff0000\"\n          column navigationKey=\"a\" testId=\"original\" position=\"absolute\" inset=0 -exact-safe-area-ignore=\"container\"",
        )
        .replace("          button press=swap", "            button press=swap")
        .replace("            text \"Swap\"", "              text \"Swap\"")
        .replace(
            "      if second\n        column navigationKey=\"b\"",
            "      column height=1000\n      if second\n        column role=\"tabpanel\" id=\"panel-b\" position=\"absolute\" inset=0\n          column navigationKey=\"b\"",
        )
        .replace("          text \"Second root\"", "            text \"Second root\"\n      row role=\"tablist\" position=\"absolute\" top=400 width=1 height=1 opacity=0\n        button role=\"tab\" aria-controls=\"panel-a\" aria-selected=(!second)\n          text \"A\"\n        button role=\"tab\" aria-controls=\"panel-b\" aria-selected=second\n          text \"B\"");
    for canvas in [false, true] {
        let Some(backend) = backend(canvas) else {
            continue;
        };
        let main = format!("main testId=\"port\" overflow=\"scroll\" -exact-safe-area-ignore=\"container\" filter=(second ? \"{}\" : \"none\") navigationKey=", opacity(canvas));
        let mut p = phone_source(&source.replace("main navigationKey=", &main));
        p.brush.replace_backend(backend);
        let port = id(&p, "port");
        p.scroll.insert(port, (0.0, 100.0));
        p.dirty = true;
        p.frame();
        p.host
            .dispatch_at(id(&p, "swap"), Event::Press, p.host().now());
        assert_eq!(p.after_commit(), None);
        after(&mut p, 0.0);
        p.scroll.insert(port, (0.0, 200.0));
        p.dirty = true;
        let frame = p.frame().clone();
        let pixels = if canvas {
            let [id, _, _] = crate::canvas::pending_pictures()
                .into_iter()
                .max_by_key(|p| p[0])
                .unwrap();
            let crate::canvas::Picture::Canvas(pixels) = crate::canvas::image(id).unwrap() else {
                panic!("a filtered drawing")
            };
            pixels
        } else {
            frame
        };
        assert!(
            pixels.pixel(200, 150).unwrap().red() > 200,
            "canvas={canvas}"
        );
        let ground = if canvas { 0 } else { 25 };
        assert!(
            pixels.pixel(200, 250).unwrap().red().abs_diff(ground) <= 1,
            "canvas={canvas}"
        );
    }
}
