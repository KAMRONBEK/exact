//! The generated math table against the values the engine resolves.

#[test]
fn generated_math_table_matches_dynamic_resolve_for_regions_segments_and_arms_insets() {
    use exact_core::layout_seam::{LayoutEnv, LayoutRegions, SegmentRect, ViewportFold};
    use exact_core_layout::math::{eval_table, CalcId, CalcValue, LengthValue, MathTable};
    use exact_core_plan::{Declaration, StyleValue};

    // Plan referencing layout regions and viewport segments (without plain safe-area insets):
    // must arm `enable_insets` so live region/segment updates invalidate math nodes, and
    // static `eval_table` must match dynamic `resolve_math` across fallback, present regions,
    // fractional segments, and undefined segments (`LLP 1245.000` S1).
    let plan = contract::compile(
        "component App\n  view\n    view width=\"env(viewport-segment-width 0 0)\" left=\"env(viewport-segment-left 1 0)\" padding-top=\"min(env(-exact-layout-margins-inset-top), 4vh)\" padding-left=\"calc(env(-exact-readable-content-inset-left) + 8px)\" margin-left=\"calc(env(viewport-segment-width 1 0) - 10px)\"\n      text \"Fold\"\n",
    )
    .unwrap();
    let emitted = exact_core_link::emit(&plan).unwrap();
    assert!(
        emitted.contains("MATH_TABLE")
            && emitted.contains("exact_core_layout::math::eval_table(MATH_TABLE")
            && emitted.contains("insets: Some(exact_core::layout_seam::enable_insets)"),
        "region/segment math plan must arm insets link and static MathTable: {emitted}"
    );

    // P9: plain hello still emits neither MATH_TABLE nor enable_insets.
    let hello = contract::compile("component App\n  view\n    text \"hello\"\n").unwrap();
    let hello_emitted = exact_core_link::emit(&hello).unwrap();
    assert!(
        !hello_emitted.contains("MATH_TABLE") && !hello_emitted.contains("enable_insets"),
        "hello must not link insets or MathTable: {hello_emitted}"
    );

    let mut dynamic_ids = Vec::new();
    for b in plan.bindings.iter() {
        if b.kind != exact_plan::BindingKind::Style {
            continue;
        }
        let Some(v) = exact_core_plan::literal_value(&plan, &b) else {
            continue;
        };
        if let Some(Declaration::Set(StyleValue::Math(id))) =
            exact_core_link::parse_style(&plan, &b, &v)
        {
            if !dynamic_ids.contains(&id) {
                dynamic_ids.push(id);
            }
        }
    }
    assert_eq!(dynamic_ids.len(), 5, "expected 5 region/segment math exprs");

    let (roots, ops) =
        exact_core_link::build_math_table(&dynamic_ids).expect("lower region & segment exprs");
    let table = MathTable {
        roots: Box::leak(roots.into_boxed_slice()),
        ops: Box::leak(ops.into_boxed_slice()),
    };

    let duo_fold = ViewportFold {
        posture: 1,
        cols: 2,
        rows: 1,
        separating: true,
        hinge_x: 455.5,
        hinge_w: 40.0,
        hinge_y: 0.0,
        hinge_h: 0.0,
        segment_count: 2,
        segments: [
            SegmentRect::new(0.0, 0.0, 455.5, 669.0),
            SegmentRect::new(495.5, 0.0, 455.5, 669.0),
            SegmentRect::default(),
            SegmentRect::default(),
        ],
    };
    let present_regions = LayoutRegions::some([
        [10.0, 11.0, 12.0, 13.0],
        [20.0, 21.0, 22.0, 23.0],
        [30.0, 31.0, 32.0, 33.0],
        [40.0, 41.0, 42.0, 43.0],
        [50.0, 51.0, 52.0, 53.0],
    ]);

    let envs = [
        // 1x1 continuous, no regions -> segments undefined (None), regions fall back to safe_area.
        LayoutEnv {
            safe_area: [47.0, 0.0, 34.0, 16.0],
            viewport: [951.0, 669.0],
            regions: LayoutRegions::none(),
            fold: ViewportFold::continuous(),
            keyboard_height: 0.0,
            keyboard_gap: 0.0,
            window_content: None,
            screen: None,
            titlebar_area: None,
        },
        // 2x1 folded duo with fractional segments and explicit regions.
        LayoutEnv {
            safe_area: [47.0, 0.0, 34.0, 16.0],
            viewport: [951.0, 669.0],
            regions: present_regions,
            fold: duo_fold,
            keyboard_height: 0.0,
            keyboard_gap: 0.0,
            window_content: None,
            screen: None,
            titlebar_area: None,
        },
    ];

    for (idx, &dyn_id) in dynamic_ids.iter().enumerate() {
        let local_id = (idx + 1) as u32;
        for env in &envs {
            for signed in [false, true] {
                let mut dyn_calcs: Vec<CalcValue> = Vec::new();
                let mut static_calcs: Vec<CalcValue> = Vec::new();
                let dyn_val = exact_core_link::resolve_math(dyn_id, env, signed, &mut |c| {
                    let id = CalcId(dyn_calcs.len() as u32);
                    dyn_calcs.push(c);
                    id
                });
                let static_val = eval_table(&table, local_id, env, signed, &mut |c| {
                    let id = CalcId(static_calcs.len() as u32);
                    static_calcs.push(c);
                    id
                });
                assert_eq!(
                    static_val, dyn_val,
                    "region/segment parity mismatch for expr #{local_id} env={env:?} signed={signed}"
                );
                assert_eq!(static_calcs, dyn_calcs);
            }
        }
    }

    // Verify concrete values:
    // - On 1x1 continuous, segment (0,0) and (1,0) resolve to None (initial value).
    let mut c = Vec::new();
    let mut intern = |v: CalcValue| {
        let id = CalcId(c.len() as u32);
        c.push(v);
        id
    };
    assert_eq!(eval_table(&table, 1, &envs[0], false, &mut intern), None);
    assert_eq!(eval_table(&table, 2, &envs[0], true, &mut intern), None);
    // - On 2x1 duo, fractional 455.5 / 495.5 / 445.5 resolve exactly.
    assert_eq!(
        eval_table(&table, 1, &envs[1], false, &mut intern),
        Some(LengthValue::Px(455.5))
    );
    assert_eq!(
        eval_table(&table, 2, &envs[1], true, &mut intern),
        Some(LengthValue::Px(495.5))
    );
    assert_eq!(
        eval_table(&table, 5, &envs[1], true, &mut intern),
        Some(LengthValue::Px(445.5))
    );
    // - Regions fall back to safe_area when !present, and read their own entry when present.
    // expr 3: min(env(-exact-layout-margins-inset-top), 4vh) where 4vh = 26.76
    assert_eq!(
        eval_table(&table, 3, &envs[0], false, &mut intern),
        Some(LengthValue::Px((669.0_f64 * 4.0 / 100.0) as f32))
    );
    assert_eq!(
        eval_table(&table, 3, &envs[1], false, &mut intern),
        Some(LengthValue::Px(20.0))
    );
    // expr 4: calc(env(-exact-readable-content-inset-left) + 8px): fallback 16+8=24, present 43+8=51
    assert_eq!(
        eval_table(&table, 4, &envs[0], false, &mut intern),
        Some(LengthValue::Px(24.0))
    );
    assert_eq!(
        eval_table(&table, 4, &envs[1], false, &mut intern),
        Some(LengthValue::Px(51.0))
    );
}
