use super::measure_points;
use exact_core::layout_seam::{OwnedTextRun, TextRequest};
use exact_core::style_ir::{TextFace, TypographyRows};
use exact_core_layout::root_margins;
use exact_scene::text::{Measurement, StyledPlatform};
use exact_scene::Metrics;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn fold_round_trip_preserves_both_rows_of_segments() {
    use exact_engine_api::{SegmentRect, ViewportFold, ViewportSample};

    let fold = ViewportFold {
        cols: 2,
        rows: 2,
        segment_count: 4,
        segments: [
            SegmentRect::new(0., 0., 120.5, 80.25),
            SegmentRect::new(120.5, 0., 100., 80.25),
            SegmentRect::new(0., 80.25, 120.5, 60.),
            SegmentRect::new(120.5, 80.25, 100., 60.),
        ],
        ..ViewportFold::continuous()
    };
    let sample = ViewportSample {
        width: 220.5,
        height: 140.25,
        fold,
        ..ViewportSample::default()
    };
    let env = super::to_core_env(&sample);
    let segments = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| env.fold.segment(x, y).unwrap());
    assert_eq!(segments, fold.segments);
    assert_eq!(super::from_core_env(&env, sample.font), sample);
}

#[derive(Default)]
struct Recorded {
    runs: Vec<(String, f32, u16, f32)>,
}

struct SpyPlatform(Rc<RefCell<Recorded>>);

impl StyledPlatform for SpyPlatform {
    fn measure(&self, request: &Measurement<'_>) -> Metrics {
        let mut rec = self.0.borrow_mut();
        rec.runs.clear();
        let mut width = 0.0f32;
        let mut max_size = 0.0f32;
        for run in request.runs {
            rec.runs.push((
                run.text.to_string(),
                run.style.font_size,
                run.style.font_weight,
                run.style.letter_spacing,
            ));
            width += run.text.len() as f32 * run.style.font_size * 0.5;
            max_size = max_size.max(run.style.font_size);
        }
        Metrics {
            width,
            height: max_size * 1.2,
            baseline: max_size,
        }
    }
}

#[test]
fn measure_points_forwards_multi_run_styled_spans_to_styled_platform() {
    let log = Rc::new(RefCell::new(Recorded::default()));
    let f = measure_points::<{ exact_core_plan::CARRIED }>(Box::new(SpyPlatform(Rc::clone(&log))));

    let single = TextRequest {
        text: "Hello",
        runs: &[],
        displayed: &[],
        size: 16.0,
        weight: 400,
        direction: exact_core_plan::Direction::Ltr,
        alignment: 0,
        field: false,
        single_line_field: false,
        bare_field: false,
        markdown: false,
        transform: 0,
        white_space: 0,
        text_overflow: 0,
        face: TextFace::default(),
        typography: TypographyRows::default(),
        leading: None,
        width: f32::INFINITY,
        min_content: false,
        slider: false,
        #[cfg(exact_host_appkit)]
        control: None,
    };
    let [w_single, _, _] = f(&single);
    assert_eq!(w_single, 40.0);
    assert_eq!(log.borrow().runs, vec![("Hello".into(), 16.0, 400, 0.0)]);

    let markup = TextRequest {
        text: "**Hello**",
        markdown: true,
        ..single
    };
    f(&markup);
    assert_eq!(log.borrow().runs[0].0, "Hello");
    f(&TextRequest {
        text: "Q&amp;A",
        transform: 1,
        ..markup
    });
    assert_eq!(log.borrow().runs[0].0, "Q&A");
    // A word goes on in the next run: a sigma is final and a letter first only at its ends.
    for (text, transform, shown) in [
        ("Α**Σ**Α", 2, "ασα"),
        ("**ΑΣ**Α ΑΣ", 2, "ασα ας"),
        ("un**do** don'**t**", 3, "Undo Don't"),
    ] {
        f(&TextRequest {
            text,
            transform,
            ..markup
        });
        assert_eq!(log.borrow().runs[0].0, shown);
    }
    let plain = measure_points::<0>(Box::new(SpyPlatform(Rc::clone(&log))));
    plain(&markup);
    assert_eq!(log.borrow().runs[0].0, markup.text);

    let spans = [
        OwnedTextRun {
            text: "Bold ".into(),
            size: 24.0,
            weight: 700,
            face: TextFace::default(),
            leading: None,
            letter_spacing: 1.5,
            ..Default::default()
        },
        OwnedTextRun {
            text: "plain".into(),
            size: 12.0,
            weight: 400,
            face: TextFace::default(),
            leading: Some(18.0),
            letter_spacing: 0.0,
            ..Default::default()
        },
    ];
    let multi = TextRequest {
        runs: &spans,
        ..single
    };
    let [w_multi, h_multi, _] = f(&multi);
    assert_eq!(w_multi, 5.0 * 12.0 + 5.0 * 6.0);
    assert!((h_multi - 24.0 * 1.2).abs() < 1e-4);
    assert_eq!(
        log.borrow().runs,
        vec![
            ("Bold ".into(), 24.0, 700, 1.5),
            ("plain".into(), 12.0, 400, 0.0),
        ]
    );

    // The host lays out the texts that stand in for the runs' own.
    f(&TextRequest {
        displayed: &["Bold".into(), " plain".into()],
        ..multi
    });
    let log = log.borrow();
    let texts = log.runs.iter().map(|run| (run.0.as_str(), run.1));
    assert!(texts.eq([("Bold", 24.0), (" plain", 12.0)]));
}

#[cfg(exact_host_appkit)]
#[test]
fn page_zoom_drains_in_order_and_repeated_geometry_is_idle() {
    use crate::failure_tests::grid_engine;
    use crate::{Acknowledgement, Engine, HostCommand, Verdict, Viewport};
    let plan = contract::compile(
        r#"component App
  action zoom
    setPageZoom(1.25)
    setPageZoom(0.75)
    setPageZoom(1)
  task ready mount
    after(10, zoom)
  view
    text "Zoom"
"#,
    )
    .unwrap();
    let mut host = grid_engine(&plan, 7, 180.);
    host.open("/").unwrap();
    let h = host.take_revision().unwrap().unwrap().header;
    let ack = Acknowledgement::new(h.session, h.revision, h.generation);
    assert_eq!(host.acknowledge(ack), Verdict::Accepted);
    assert_eq!(host.clock_due(Some(10.)), Some(Verdict::Accepted));
    assert!(host.take_revision().unwrap().is_none());
    assert_eq!(
        host.take_host_commands(),
        [1.25_f64, 0.75, 1.0].map(|z| HostCommand::SetPageZoom(z.to_bits()))
    );
    let logical = Viewport {
        width: 256.,
        height: 144.,
        font: 16.,
    };
    assert_eq!(host.set_text_scale(2.5), Verdict::Accepted);
    assert_eq!(host.resize(logical), Verdict::Accepted);
    let h = host.take_revision().unwrap().unwrap().header;
    assert_eq!(
        host.acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
        Verdict::Accepted
    );
    assert_eq!(host.set_text_scale(2.5), Verdict::Idle);
    assert_eq!(host.resize_viewport::<false>(logical, None), Verdict::Idle);
    assert!(host.take_revision().unwrap().is_none());
}

/// The window moves to a finer screen before it has acknowledged its first frame. Its text is asked
/// at two widths, so the layout settles as the frame shows it only before the scale changes.
#[cfg(exact_host_appkit)]
#[test]
fn a_text_scale_settles_a_frame_not_yet_acknowledged() {
    use crate::failure_tests::{Host, Op};
    use crate::{Engine, Verdict};
    let plan = contract::compile(
        r#"component App
  view
    column flex-wrap="wrap" width=30
      view
        text "abc" font-size=15 width="20%"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    host.apply(&Op::Take);
    // A debug build compares the settled layout with the one that the host shows.
    assert_eq!(host.engine.set_text_scale(2.), Verdict::Accepted);
    let first = host.last.take().unwrap();
    assert_eq!(host.engine.acknowledge(first), Verdict::Accepted);
    // The text is half a pixel narrower than before, and no box moves.
    assert_eq!(host.apply(&Op::Present), "Ok(None) None");
}

#[test]
fn page_zoom_keeps_native_chain_edges_in_window_points() {
    use super::{NativeBand, NativeReport};
    use crate::failure_tests::grid_engine;
    use exact_engine_api::{
        Engine, InsetViewport, SafeAreaInsets, SegmentRect, Verdict, WindowFrames, WindowInsets,
    };
    let plan = contract::compile("component App\n  view\n    text \"Zoom\"\n").unwrap();
    let mut host = grid_engine(&plan, 1, 600.);
    host.open("/").unwrap();
    let inset = |top| SafeAreaInsets {
        top,
        ..Default::default()
    };
    let session = SegmentRect::new(0., 0., 800., 600.);
    let viewport = host.viewport_sample().viewport();
    let sample = |page_zoom, root| WindowInsets {
        frames: Some(WindowFrames {
            session,
            content: session,
            content_safe: inset(root),
            page_zoom,
            ..Default::default()
        }),
        content: Some(inset(32.)),
        screen: Some(inset(24.)),
        ..Default::default()
    };
    for zoom in [0.25, 0.5, 1., 1.1, 1.25, 1.5, 2., 5.] {
        for root in [48., 64.] {
            let result = host.resize_with_window_insets(viewport, inset(48.), sample(zoom, root));
            assert!(matches!(result, Verdict::Accepted | Verdict::Idle));
            let (env, chain, _) = host.window.geometry();
            let bands = chain.unwrap().bands;
            let actual: Vec<_> = bands.iter().map(|b| b.insets[0]).collect();
            assert_eq!(actual, [48., 48., root, root, 32., 24.]);
            assert_eq!(env.safe_area[0], (48. / zoom) as f32);
            assert_eq!(env.window_content.unwrap()[0], (32. / zoom) as f32);
            assert_eq!(env.screen.unwrap()[0], (24. / zoom) as f32);
        }
    }
    for top in [-161., -20., 0., 39.] {
        let mixed = SafeAreaInsets {
            bottom: 8.,
            left: -3.,
            right: 5.,
            ..inset(top)
        };
        let result = host.resize_with_window_insets(viewport, mixed, sample(2., -7.));
        assert!(
            matches!(result, Verdict::Accepted | Verdict::Idle),
            "{result:?}"
        );
        let (env, chain, _) = host.window.geometry();
        let bands = chain.unwrap().bands;
        assert_eq!(bands[0].insets, [top, 5., 8., -3.]);
        assert_eq!(bands[2].insets[0], -7.);
        assert_eq!(env.safe_area, [top.max(0.) / 2., 2.5, 4., 0.]);
        assert_eq!(env.window_content.unwrap()[0], 16.);
        assert_eq!(env.screen.unwrap()[0], 12.);
    }
    let before = host.window.geometry();
    for bad in [f32::NEG_INFINITY, f32::NAN, f32::INFINITY] {
        assert_eq!(
            host.resize_with_window_insets(viewport, inset(bad), sample(1., 81.)),
            Verdict::AppRefused
        );
        assert!(host.window.geometry() == before);
    }
    for (content, screen) in [(-1., 24.), (32., -1.)] {
        let invalid = WindowInsets {
            content: Some(inset(content)),
            screen: Some(inset(screen)),
            ..sample(1., 81.)
        };
        assert_eq!(
            host.resize_with_window_insets(viewport, inset(29.), invalid),
            Verdict::AppRefused
        );
        assert!(host.window.geometry() == before);
    }
    let signed = NativeBand {
        available: 1,
        insets: [-17., 0., 0., 0.],
        ..Default::default()
    };
    assert!(!NativeReport::chain(&[signed]).valid());
    let unavailable = NativeBand {
        available: 0,
        ..signed
    };
    assert!(!NativeReport::chain(&[unavailable]).valid_appkit());
    for invalid in [0., -1., f64::NAN, f64::INFINITY] {
        assert_eq!(
            host.resize_with_window_insets(viewport, inset(29.), sample(invalid, 81.)),
            Verdict::AppRefused
        );
        assert!(host.window.geometry() == before);
    }
}

#[test]
fn a_view_is_measured_at_other_widths_without_a_turn() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::Engine;
    let plan = contract::compile(
        r#"type Size = {
  width: number,
  height: number,
}
component App:
  resource window = exactViewport() as shape Size
  state draft = ""
  state runs = 0
  action edit(value: string):
    draft = value
  action started:
    runs = runs + 1
  task counted key=window.width:
    change(started)
  view:
    column padding=10 gap=4:
      text "A title that wraps when it is offered less than its own width" testId="title"
      row:
        text "Part of the window's width" width="40vw"
      input value=draft change=edit testId="draft" aria-label="Draft"
      text `${window.width} ${runs}` testId="seen"
"#,
    )
    .unwrap();
    let open = |width: f32| {
        let mut host = Host::new(&plan);
        for op in [Op::Resize(width), Op::Open("/"), Op::Present, Op::Clock(1.)] {
            host.apply(&op);
        }
        host.apply(&Op::Present);
        host
    };
    let root = |host: &Host| host.scene.item(1).unwrap().node;
    let mut host = open(320.);
    host.apply(&Op::Type("draft", "kept".into()));
    host.apply(&Op::Present);
    let shown = format!("{:?}", host.scene);
    let outcomes = host
        .engine
        .session
        .as_ref()
        .unwrap()
        .core()
        .outcomes()
        .len();

    let ideal = host
        .engine
        .measure_view(f32::INFINITY, root_margins)
        .unwrap();
    let least = host.engine.measure_view(0., root_margins).unwrap();
    assert!(least <= 180. && 320. < ideal, "{least} {ideal}");
    let mut heights = Vec::new();
    for width in [ideal, 180., 320.] {
        let height = host.engine.measure_view(width, root_margins).unwrap();
        assert_eq!(height, root(&open(width)).height, "{width}");
        heights.push(height);
    }
    assert!(
        heights[0] < heights[2] && heights[2] < heights[1],
        "{heights:?}"
    );
    for width in [f32::NAN, -1., f32::NEG_INFINITY] {
        assert_eq!(host.engine.measure_view(width, root_margins), None);
    }

    assert!(host.engine.take_revision().unwrap().is_none());
    assert_eq!(format!("{:?}", host.scene), shown);
    let core = host.engine.session.as_ref().unwrap().core();
    assert_eq!(core.outcomes().len(), outcomes);
    // The task runs once for each width that the host shows, and for no width it asks about.
    host.apply(&Op::Clock(1.));
    host.apply(&Op::Present);
    let seen = |host: &Host| format!("{:?}", host.scene);
    assert!(seen(&host).contains("\"320 1\""), "{}", seen(&host));
    for op in [Op::Resize(180.), Op::Present, Op::Clock(1.), Op::Present] {
        host.apply(&op);
    }
    assert!(seen(&host).contains("\"180 2\""), "{}", seen(&host));
}

#[test]
fn root_measurements_resolve_margins_and_viewport_units() {
    use crate::failure_tests::{Host, Op};
    let measure = |style: &str, placed| {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    view height=20 {style}\n"
        ))
        .unwrap();
        let mut host = Host::new(&plan);
        for op in [Op::Resize(placed), Op::Open("/"), Op::Present] {
            host.apply(&op);
        }
        [f32::INFINITY, 0., 180.].map(|width| host.engine.measure_view(width, root_margins))
    };
    let sizes = [
        measure(r#"width="50vw""#, 320.),
        measure(r#"width="50vw""#, 200.),
        measure(r#"width=60 margin="calc(10vw + 2px)""#, 320.),
        measure("width=10 margin=-30", 320.),
    ];
    assert_eq!(
        sizes,
        [
            [Some(160.), Some(160.), Some(20.)],
            [Some(100.), Some(100.), Some(20.)],
            [Some(128.), Some(128.), Some(60.)],
            [Some(0.), Some(0.), Some(0.)],
        ]
    );
}
