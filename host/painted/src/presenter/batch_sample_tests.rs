//! Android's batched touch: all but a batch's last point reach
//! `record_pan_sample`, which takes a point it can record without a move
//! (`canvas/input.rs`, action 5). Taken or moved, the drag ends where every
//! point as a move would leave it, at the same release velocity.
use super::stage::tests::{after, phone_source, tap};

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
