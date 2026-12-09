//! Android's batched touch: all but a batch's last point reach
//! `record_pan_sample`, which takes a point it can record without a move
//! (`canvas/input.rs`, action 5). Taken or moved, the drag ends where every
//! point as a move would leave it, at the same release velocity.
use super::stage::tests::{after, phone_source, tap};
use super::*;

const SHEET: &str = r##"routes nav
  home "/"
    info "/info"
component App
  action open(url: string)
    nav = push(nav, url)
  action back
    nav = back(nav)
  view
    main navigationKey=`${top(nav).id}` navigationBack="back" viewport-fit="cover" width="100%" height="100%"
      for e in stack(nav) key=e.id
        if e.name == "home"
          column navigationKey=`${e.id}` testId="route-home" position="absolute" inset=0 background-color="#ffffff"
            button press=open("/info") testId="open-info" height=40
              text "About"
        if e.name == "info"
          column navigationKey=`${e.id}` navigationPresentation="modal" navigationDetent="medium large" testId="route-info" position="absolute" inset=0
            text "About" testId="info-body"
"##;

/// A sheet's drag whose batch ends at the lift's point: the lift places the
/// sheet from the finger, not from where the batch before left it.
#[test]
fn a_sheet_lifted_where_its_last_sample_was_settles_from_the_finger() {
    let release = |batched: bool| {
        let mut p = phone_source(SHEET);
        tap(&mut p, "open-info");
        after(&mut p, 1000.0);
        let (_, rest) = p.top_sheet().unwrap();
        let (t, y) = (p.host().now(), rest.1 + 10.0);
        p.pointer_down(200., y, t).unwrap();
        // Past the slop, then a move the sheet follows.
        p.pointer_move(200., y - 12., t + 16.).unwrap();
        p.pointer_move(200., y - 60., t + 32.).unwrap();
        let before = p.top_sheet().unwrap().1 .1;
        if batched {
            assert!(p.record_pan_sample(200., y - 120., t + 48.));
        } else {
            p.pointer_move(200., y - 120., t + 48.).unwrap();
        }
        // ACTION_UP where the batch's last point was, 8 ms on.
        p.pointer_up(200., y - 120., t + 56.).unwrap();
        p.run_commands(|| ());
        after(&mut p, 0.0);
        let lifted = p.top_sheet().unwrap().1 .1;
        after(&mut p, 1000.0);
        (before, lifted, p.top_sheet().unwrap().1 .1)
    };
    let (before, lifted, rest) = release(false);
    assert!(lifted < before - 50., "{lifted} {before}");
    let (_, batched_lifted, batched_rest) = release(true);
    assert_eq!((batched_lifted, batched_rest), (lifted, rest));
}

fn boot(source: &str) -> Presenter<()> {
    let (mut p, error) = Presenter::boot_with_fixture_fonts(
        &crate::test_plan(source),
        (),
        (400., 500.),
        1.,
        PathBuf::new(),
        PainterChoice::Cpu,
    )
    .unwrap();
    assert!(error.is_none(), "{error:?}");
    for _ in 0..10 {
        assert!(p.pump(0.).is_none());
        let _ = p.frame();
    }
    p
}

fn id(p: &Presenter<()>, name: &str) -> ViewId {
    let k = p.host.kernel();
    k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
}

/// One batch as Android delivers it: each point before the last to
/// `record_pan_sample`, a full move when it refuses one, then the last.
fn batch(p: &mut Presenter<()>, points: &[(f32, f32, f64)]) {
    let (last, before) = points.split_last().unwrap();
    for &(x, y, at) in before {
        if !p.record_pan_sample(x, y, at) {
            p.pointer_move_at(x, y, at, at).unwrap();
        }
    }
    p.pointer_move_at(last.0, last.1, last.2, last.2).unwrap();
}

const READING: &str = include_str!("../../../apple/tests/fixtures/sheet-scroll.contract");

/// A list that shares a height's drag splits each point's travel between
/// the sheet and the list from where the last point left them: down 16 at
/// the sheet's `min-height` and the list's top moves neither, and up 16
/// then grows the sheet by 16. The batch's ends alone would grow nothing.
#[test]
fn a_list_sharing_a_height_drag_takes_a_reversal_at_its_clamp_point_by_point() {
    let mut p = boot(&READING.replace("state px = 320", "state px = 160"));
    let sheet = |p: &Presenter<()>| {
        let height = p.host.kernel().node(id(p, "sheet")).unwrap().frame.height;
        (height, p.scroll_of(id(p, "port")).1)
    };
    assert_eq!(sheet(&p), (160., 0.));
    p.pointer_down(180., 420., 0.).unwrap();
    p.pointer_move(180., 430., 10.).unwrap();
    assert!(!p.record_pan_sample(180., 446., 18.));
    p.pointer_move_at(180., 446., 18., 18.).unwrap();
    assert_eq!(sheet(&p), (160., 0.), "held at its min-height");
    p.pointer_move_at(180., 430., 26., 26.).unwrap();
    assert_eq!(sheet(&p), (176., 0.));
    // The same through `batch`.
    let mut q = boot(&READING.replace("state px = 320", "state px = 160"));
    q.pointer_down(180., 420., 0.).unwrap();
    q.pointer_move(180., 430., 10.).unwrap();
    batch(&mut q, &[(180., 446., 18.), (180., 430., 26.)]);
    assert_eq!(sheet(&q), (176., 0.));
}
