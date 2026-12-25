//! A line with `text-fit` reaches the Android view at the size that fits its box.

mod wire;

use exact_android::{FixedMeasure, Session};
use exact_engine_api::{SafeAreaInsets, Viewport};

#[test]
fn a_view_draws_a_line_at_the_size_that_fits_its_box() {
    // The ten characters are 5.5 times their size wide.
    let plan = contract::compile(
        r#"component App:
  view:
    column align-items="start":
      text "Wednesday!" testId="fits" font-size=20 width=88 white-space="nowrap" text-fit="shrink 50%"
      text "Wednesday!" testId="limit" font-size=20 width=88 white-space="nowrap" text-fit="shrink 90%"
      text "Wednesday!" testId="plain" font-size=20 width=88 white-space="nowrap"
"#,
    )
    .unwrap();
    let viewport = Viewport {
        width: 390.,
        height: 844.,
        font: 16.,
    };
    let safe_area = SafeAreaInsets::default();
    let mut session = Session::boot(&plan.encode(), 1, viewport, safe_area, FixedMeasure).unwrap();
    let mut scene = wire::Mirror::default();
    scene.apply(&session.take_and_acknowledge_delta().unwrap());
    for (id, size) in [("fits", 16.), ("limit", 18.), ("plain", 20.)] {
        let node = &scene.nodes[&scene.by_test_id(id).unwrap()];
        assert_eq!(node.font_size, size, "{id}");
        assert_eq!(node.frame[3], size * 1.25, "{id}");
    }
}
