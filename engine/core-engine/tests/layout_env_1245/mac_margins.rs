use super::*;
use exact_engine_api::{InsetViewport, WindowInsets};

/// AppKit's margin follows the safe edge of the window, through the same boxes as a controller's.
#[test]
fn rows_take_what_is_left_of_the_windows_margin() {
    let plan = compile(
        r#"
style PageMargins
  padding-inline="var(--exact-container-margins-inset-start, 16px) var(--exact-container-margins-inset-end, 16px)"
component App
  view
    main width="100%" height="100%"
      column class=PageMargins
        column height=4 testId="wide"
      column padding=10 direction="rtl"
        column class=PageMargins
          column height=4 testId="backwards"
      column padding=60
        column class=PageMargins
          column height=4 testId="clear"
      column height=4 testId="moved" margin-left="max(25px, var(--exact-container-margins-inset-start, 16px))" margin-right="max(20px, var(--exact-container-margins-inset-end, 16px))"
      scroll height=40
        column padding=10
          column class=PageMargins
            column height=4 testId="scrolled"
      scroll display="flex" flex-direction="row" height=40 overflow-x="auto" overflow-y="hidden"
        column width="100%" flex-shrink=0
        column width="100%" flex-shrink=0 box-sizing="border-box" padding=10
          column class=PageMargins
            column height=4 testId="second"
      scroll display="flex" flex-direction="row" height=40 overflow-x="auto" overflow-y="hidden"
        column width=300 flex-shrink=0
        column width=300 flex-shrink=0 class=PageMargins box-sizing="border-box"
          column height=4 testId="card"
"#,
    );
    let viewport = sample_at(500., 600.).viewport();
    let mut engine = CoreEngine::new(&plan, 1, host(viewport)).unwrap();
    engine.open("/").unwrap();
    let mut scene = Snapshot::default();
    let safe = SafeAreaInsets {
        left: 12.,
        ..Default::default()
    };
    let mut resize = |engine: &mut CoreEngine, margins| {
        let window = WindowInsets {
            margins,
            ..Default::default()
        };
        engine.resize_with_window_insets(viewport, safe, window)
    };
    assert_eq!(resize(&mut engine, [20., 24.]), Verdict::Accepted);
    sync_snapshot(&mut engine, &mut scene);
    let mut sides = |name| {
        let (x, _, width, _) = node_frame(&mut engine, &scene, name);
        (x, width)
    };
    // The guide runs from 12 + 20 to 500 - 24, and each `x` is within the parent.
    assert_eq!(sides("wide"), (32., 444.));
    assert_eq!(sides("moved"), (32., 444.));
    for name in ["backwards", "scrolled", "second"] {
        assert_eq!(sides(name), (22., 444.), "{name}");
    }
    assert_eq!(sides("clear"), (0., 380.));
    assert_eq!(sides("card"), (0., 300.));
    for bad in [[-1., 20.], [20., f32::NAN]] {
        assert_eq!(resize(&mut engine, bad), Verdict::AppRefused);
    }
}
