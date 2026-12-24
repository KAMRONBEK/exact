#[test]
fn title_bar_area_lengths_keep_their_style_unit() {
    let plan = contract::compile(
        r#"
component App
  view
    column
      view width="10px" height="env(titlebar-area-height, 0px)"
      view height="calc(env(titlebar-area-height, 0px) + 8px)"
      view width="env(titlebar-area-width, 100%)"
      view width="env(titlebar-area-width)" height="env(titlebar-area-y, 0)"
"#,
    )
    .unwrap();
    let decoded = exact_plan::Plan::decode(&plan.encode()).unwrap();
    for emitted in [
        exact_core_link::emit(&decoded),
        exact_core_link::emit_appkit(&decoded, false, false, true, false),
        exact_core_link::emit_uikit(&decoded, false, false, true, false),
    ] {
        let links = emitted.unwrap();
        assert!(links.contains("Some(&exact_core_plan::StyleUnit {"));
        assert!(links.contains("Op::TitleBar(2, None)"));
        for var in [1, 2, 3] {
            assert!(links.contains(&format!("Op::TitleBar({var}, Some(")));
        }
        assert!(links.contains("enable_insets"));
    }
}

#[test]
fn title_bar_area_reads_the_reported_area_or_the_authored_fallback() {
    use exact_core::layout_seam::{Constraints, LayoutEnv};
    use exact_core_plan::{viewport_data::Sample, StyleColumn};

    let plan = contract::compile(
        r#"
component App
  view
    view testId="root" width="100%"
      view width=900
        view testId="bar" width="env(titlebar-area-width, 50%)" height="calc(env(titlebar-area-height, 0px) + 8px)"
        view testId="offset" width="env(titlebar-area-x, 12px)" height="env(titlebar-area-y, 17px)"
        view testId="bare" width="env(titlebar-area-width)" height="env(titlebar-area-height, 0)"
        view testId="sum" width="calc(env(titlebar-area-x) + env(titlebar-area-width))" height=10
        view testId="mixed" width="calc(env(titlebar-area-x, 0px) + env(viewport-segment-width 1 0, 17px))" height=10
"#,
    )
    .unwrap();
    let space = Constraints::from_points(1024., 600.).unwrap();
    let mut session = exact_core_link::boot(plan, 1, space, StyleColumn::Web).unwrap();
    let root = session.target("root").unwrap();
    let mut update = |titlebar_area| {
        let env = LayoutEnv {
            viewport: [1024., 600.],
            titlebar_area,
            ..Default::default()
        };
        session.resize_env_sample(
            &[root],
            space,
            Default::default(),
            Sample::from_env(&env),
            Some(env),
            None,
        )?;
        let size = |name| {
            let node = session.target(name).unwrap();
            let [_, _, width, height] = session.reader().get(node).unwrap().frame();
            (width, height)
        };
        Ok::<_, exact_core_plan::ActionError>(["bar", "offset", "bare", "sum", "mixed"].map(size))
    };
    let absent = [(450., 8.), (12., 17.), (900., 0.), (900., 10.), (17., 10.)];
    assert_eq!(update(None).unwrap(), absent);
    assert_eq!(
        update(Some([78., 0., 822., 32.])).unwrap(),
        [(822., 40.), (78., 0.), (822., 32.), (900., 10.), (95., 10.)]
    );
    for invalid in [-1., f32::NAN, f32::MAX] {
        assert!(update(Some([0., 0., invalid, 0.])).is_err());
    }
    assert_eq!(
        update(Some([0., 4.5, 0., 0.])).unwrap(),
        [(0., 8.), (0., 4.5), (0., 0.), (0., 10.), (17., 10.)]
    );
    assert_eq!(update(None).unwrap(), absent);
}
