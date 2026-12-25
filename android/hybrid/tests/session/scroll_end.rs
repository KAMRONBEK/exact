//! `scrollend` on a scroller of the canvas, from the wire bit to the action.

use super::*;

const PAGER: &str = r#"component App:
  state at = 0
  state ends = 0
  action moved(x: number, y: number):
    at = x
  action ended:
    ends = ends + 1
  view:
    main width=390 height="100%":
      text `at ${at} ends ${ends}` testId="status"
      scroll width=390 height=300 overflow-x="auto" overflow-y="hidden" scroll-snap-type="x mandatory" scroll=moved scrollend=ended testId="pager":
        row height="100%":
          for i in [0, 1, 2, 3, 4] key=i:
            column width=390 height="100%" flex="none" scroll-snap-align="start":
              text `Page ${i + 1}`
"#;

#[test]
fn a_pager_at_rest_runs_scrollend_once_with_the_last_offset() {
    let plan = contract::compile(PAGER).unwrap();
    let mut session = Session::boot(
        &plan.encode(),
        1,
        exact_engine_api::DEFAULT_VIEWPORT,
        SafeAreaInsets::default(),
        FixedMeasure,
    )
    .unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    let status = |scene: &wire::Mirror| {
        let id = scene.by_test_id("status").unwrap();
        scene.texts_under(id).concat()
    };
    let pager = scene.by_test_id("pager").unwrap();
    let node = &scene.nodes[&pager];
    assert!(node.reports_scroll_x);
    assert!(node.autofocus, "the bit that asks a scroller for its end");
    let generation = node.generation;

    assert!(session.scroll(pager, 380., 1));
    let shown = scene.revision;
    // The report above published a revision that the canvas has not shown yet.
    assert!(session.native_event(shown, pager, generation, 255, "390.0/1560.0".into(), 2));
    while let Some(delta) = session.take_and_acknowledge_delta() {
        scene.apply(&delta);
    }
    assert_eq!(status(&scene), "at 390 ends 1");

    session.native_event(shown, pager, generation + 1, 255, "0/1560".into(), 3);
    assert!(
        session.take_delta().is_none(),
        "a replaced pager ends nothing"
    );
}
