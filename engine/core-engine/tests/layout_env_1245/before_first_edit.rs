//! A page gets its new size before every other edit of the turn (LLP 1186.006), in each of these
//! before anything has asked for the records of its first layout.
use super::*;

const NARROW: [f32; 2] = [390., 844.];
const WIDE: [f32; 2] = [800., 600.];

/// Its styles and a text follow the width of the page. An app that reads no viewport has lengths
/// that do, and its turn takes another way through the engine.
fn page(reads_viewport: bool) -> Plan {
    let source = r#"
type Size = { width: number }
component App
  resource size = exactViewport() as shape Size
  view
    main width="100%" height="100%"
      view testId="row" display="flex" width="50vw" flex-direction=(size.width > 600 ? "row" : "column") padding=(size.width > 600 ? 20 : size.width / 39)
        text "one two three four" font-size="4vw" testId="words"
        text (size.width > 600 ? "wide" : `${size.width} narrow`) testId="facts"
      scroll testId="list" height=200 width="100%"
        text "a b c d e f g h i j k l m n o p q r s t u v w x y z" font-size=20 testId="long"
        view height=600 testId="last"
"#;
    let size = "  resource size = exactViewport() as shape Size\n";
    assert!(source.contains(size));
    if reads_viewport {
        compile(source)
    } else {
        compile(&source.replace(size, "").replace("size.width", "390"))
    }
}

fn sample([width, height]: [f32; 2]) -> ViewportSample {
    sample_at(width, height)
}

fn opened(plan: &Plan, size: ViewportSample) -> (CoreEngine, Snapshot) {
    let mut engine = CoreEngine::new(plan, 1, host(size.viewport())).unwrap();
    engine.resize_with_sample(size);
    engine.open("/").unwrap();
    (engine, Snapshot::default())
}

fn shown(engine: &mut CoreEngine, scene: &Snapshot) -> (Vec<(f32, f32, f32, f32)>, String) {
    let boxes = ["row", "words", "facts", "list", "long", "last"];
    let frames = boxes.map(|id| node_frame(engine, scene, id)).to_vec();
    (frames, node_text(engine, scene, "facts"))
}

fn as_new(plan: &Plan, size: ViewportSample) -> (Vec<(f32, f32, f32, f32)>, String) {
    let (mut engine, mut scene) = opened(plan, size);
    sync_snapshot(&mut engine, &mut scene);
    shown(&mut engine, &scene)
}

/// Its host has not shown the page yet, or has.
#[test]
fn styles_that_follow_the_size_change_with_it() {
    for (reads_viewport, acknowledged) in
        [(true, false), (true, true), (false, false), (false, true)]
    {
        let plan = page(reads_viewport);
        let (mut engine, mut scene) = opened(&plan, sample(NARROW));
        if acknowledged {
            sync_snapshot(&mut engine, &mut scene);
        }
        let sizes = [(WIDE, 0.), (NARROW, 30.), (WIDE, 30.), (NARROW, 0.)];
        for (turn, (size, inset)) in sizes.into_iter().enumerate() {
            let mut size = sample(size);
            size.safe_area.top = inset;
            assert_eq!(engine.resize_with_sample(size), Verdict::Accepted);
            // A layout that goes on from no records counts none of its questions. Two do so before the
            // page is acknowledged. Only debug builds count every question.
            if cfg!(debug_assertions) {
                let whole = engine.work().unwrap().1.solver_questions == 0;
                assert_eq!(whole, !acknowledged && turn < 2, "{size:?}");
            }
            if acknowledged {
                sync_snapshot(&mut engine, &mut scene);
                assert_eq!(shown(&mut engine, &scene), as_new(&plan, size));
            }
        }
        sync_snapshot(&mut engine, &mut scene);
        assert_eq!(shown(&mut engine, &scene), as_new(&plan, sample(NARROW)));
    }
}

/// A turn that is refused once the root has its new size: by the next edit, whose width is
/// unreadable, and by the layout. The boxes, sizes and styles stay, and so does what follows.
#[test]
fn a_refused_turn_leaves_the_size_that_was() {
    for (row, refused) in [
        ("view width=`${size.width > 600 ? -5 : 50}%`", Verdict::AppRefused),
        (
            "scroll display=\"flex\" height=9 flex-direction=`column${size.width > 600 ? \"-reverse\" : \"\"}`",
            Verdict::CommitRefused,
        ),
    ] {
        let plan = compile(&format!(
            r#"
type Size = {{ width: number }}
component App
  resource size = exactViewport() as shape Size
  view
    main width="100%"
      {row} testId="row"
        text "one two three four" font-size="4vw" flex-shrink=0 testId="words"
      text (size.width > 400 ? "wide" : "narrow") testId="facts"
      view testId="list"
        text "a b c d e f g h i j k l m n o p q r s t u v w x y z" testId="long"
        view width="50vw" height=9 testId="last"
"#
        ));
        for acknowledged in [false, true] {
            let (mut engine, mut scene) = opened(&plan, sample(NARROW));
            if acknowledged {
                sync_snapshot(&mut engine, &mut scene);
            }
            for before in [NARROW, [500., 400.]] {
                assert_eq!(
                    engine.resize_with_sample(sample(WIDE)),
                    refused
                );
                assert_eq!(engine.viewport_sample().width, before[0]);
                if acknowledged {
                    assert_eq!(shown(&mut engine, &scene), as_new(&plan, sample(before)));
                }
                let next = sample([500., 400.]);
                let expected = [Verdict::Accepted, Verdict::Idle];
                let now = engine.resize_with_sample(next);
                assert_eq!(now, expected[usize::from(before[0] == 500.)], "{row}");
                sync_snapshot(&mut engine, &mut scene);
                assert_eq!(shown(&mut engine, &scene), as_new(&plan, next), "{row}");
            }
        }
    }
}

/// A host that places the view in a layout of its own asks for its size in turns that are undone,
/// as here before the page has its first size and between two others.
#[test]
fn a_measured_page_shows_what_a_page_not_measured_does() {
    let plan = page(true);
    for widths in [vec![200.], vec![0., f32::INFINITY, 500.]] {
        let (mut engine, mut scene) = opened(&plan, sample(NARROW));
        for size in [WIDE, NARROW, WIDE].map(sample) {
            for &width in &widths {
                let (mut new, _) = opened(&plan, engine.viewport_sample());
                let at = |engine: &mut CoreEngine| engine.measure_view(width, |_, _, _| Ok([0; 4]));
                assert_eq!(at(&mut engine), at(&mut new), "{width}");
            }
            assert_eq!(engine.resize_with_sample(size), Verdict::Accepted);
        }
        sync_snapshot(&mut engine, &mut scene);
        assert_eq!(shown(&mut engine, &scene), as_new(&plan, sample(WIDE)));
    }
}
